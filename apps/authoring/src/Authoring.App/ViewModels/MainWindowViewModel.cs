using System.Collections.ObjectModel;
using System.Globalization;
using System.Text.Json;
using Atmosphere.Bindings;
using Authoring.App.Model;
using Avalonia.Threading;
using CommunityToolkit.Mvvm.ComponentModel;
using CommunityToolkit.Mvvm.Input;

namespace Authoring.App.ViewModels;

/// <summary>
/// 最初の画面: .improj を開き、状態・遷移を確認しながら、パラメーターと Trigger を送って試聴する。
/// 再生・遷移の判断はすべて Rust の再生コア（Unity と同じもの）が行い、ここは表示と入力だけを担当する。
/// </summary>
public sealed partial class MainWindowViewModel : ObservableObject, IDisposable
{
    private const int MaxLogItems = 5000;

    private readonly DispatcherTimer _timer;
    private AtmosphereSession? _session;

    public MainWindowViewModel()
    {
        _timer = new DispatcherTimer(TimeSpan.FromMilliseconds(40), DispatcherPriority.Background, (_, _) => Poll());
        PlaceholderOption = PlaceholderOptions[0];
    }

    public IReadOnlyList<PlaceholderOption> PlaceholderOptions { get; } =
    [
        new(PlaceholderPolicy.Missing, "無い素材だけ仮音源"),
        new(PlaceholderPolicy.Always, "すべて仮音源"),
        new(PlaceholderPolicy.Never, "仮音源を使わない"),
    ];

    [ObservableProperty]
    public partial PlaceholderOption PlaceholderOption { get; set; }

    [ObservableProperty]
    [NotifyPropertyChangedFor(nameof(HasProject), nameof(WindowTitle), nameof(ProjectSummary))]
    public partial ProjectDocument? Document { get; private set; }

    public bool HasProject => Document is not null;

    public string WindowTitle => Document is { } d ? $"{(IsSpatialDirty ? "● " : "")}{d.Name} — Atmosphere" : "Atmosphere";

    public string ProjectSummary => Document is { } d
        ? $"{d.TempoDisplay}・{d.SampleRate / 1000.0:0.#} kHz・状態 {d.States.Count}・遷移 {d.Transitions.Count}"
        : "";

    [ObservableProperty]
    [NotifyPropertyChangedFor(nameof(CanPlay))]
    [NotifyCanExecuteChangedFor(nameof(PlayCommand), nameof(StopCommand), nameof(AdvanceBarCommand), nameof(RewindCommand))]
    public partial bool HasSession { get; private set; }

    [ObservableProperty]
    [NotifyPropertyChangedFor(nameof(CanPlay))]
    [NotifyCanExecuteChangedFor(nameof(PlayCommand), nameof(StopCommand), nameof(AdvanceBarCommand))]
    public partial bool IsPlaying { get; private set; }

    public bool CanPlay => HasSession && !IsPlaying;

    [ObservableProperty]
    public partial string Position { get; private set; } = "1:1.000";

    [ObservableProperty]
    public partial string Clock { get; private set; } = "0:00.000";

    [ObservableProperty]
    public partial string? CurrentState { get; private set; }

    [ObservableProperty]
    public partial string? CurrentSegment { get; private set; }

    [ObservableProperty]
    public partial double SegmentProgress { get; private set; }

    [ObservableProperty]
    public partial string SegmentProgressText { get; private set; } = "";

    [ObservableProperty]
    public partial string? PendingTransitionId { get; private set; }

    [ObservableProperty]
    public partial string PendingText { get; private set; } = "なし";

    [ObservableProperty]
    public partial string ActiveLayersText { get; private set; } = "";

    [ObservableProperty]
    [NotifyPropertyChangedFor(nameof(SelectedStateDetail))]
    public partial string? SelectedState { get; set; }

    [ObservableProperty]
    public partial string StatusMessage { get; private set; } = "プロジェクト（.improj）を開いてください";

    [ObservableProperty]
    public partial bool StatusIsError { get; private set; }

    [ObservableProperty]
    public partial string DiagnosticsSummary { get; private set; } = "";

    public ObservableCollection<ParameterViewModel> Parameters { get; } = [];
    public ObservableCollection<TriggerViewModel> Triggers { get; } = [];
    public ObservableCollection<StateItemViewModel> States { get; } = [];
    public ObservableCollection<TransitionItemViewModel> Transitions { get; } = [];
    public ObservableCollection<SegmentDef> Segments { get; } = [];
    public ObservableCollection<StemItemViewModel> Stems { get; } = [];
    public ObservableCollection<DiagnosticItemViewModel> Diagnostics { get; } = [];
    public ObservableCollection<LogItemViewModel> Log { get; } = [];
    public ObservableCollection<SpatialItemViewModel> SpatialItems { get; } = [];

    /// <summary>中央のタブ（0: 状態グラフ、1: 空間配置）。</summary>
    [ObservableProperty]
    public partial int CenterTab { get; set; }

    [ObservableProperty]
    [NotifyPropertyChangedFor(nameof(HasSelectedSpatialItem))]
    public partial SpatialItemViewModel? SelectedSpatialItem { get; set; }

    public bool HasSelectedSpatialItem => SelectedSpatialItem is not null;

    /// <summary>空間配置に保存していない変更がある。</summary>
    [ObservableProperty]
    [NotifyPropertyChangedFor(nameof(WindowTitle), nameof(SpatialSaveText), nameof(SpatialTabHeader))]
    [NotifyCanExecuteChangedFor(nameof(SaveSpatialCommand), nameof(RevertSpatialCommand))]
    public partial bool IsSpatialDirty { get; private set; }

    public string SpatialTabHeader => IsSpatialDirty ? "空間配置 ●" : "空間配置";

    public string SpatialSaveText => IsSpatialDirty ? "未保存の変更があります" : "保存済み";

    /// <summary>空間配置の表示範囲（半径、メートル）。</summary>
    [ObservableProperty]
    public partial double SpatialViewRadius { get; set; } = 5;

    public IReadOnlyList<double> SpatialViewRadii { get; } = [2, 5, 10, 20, 50];

    /// <summary>グラフで選んだ状態の説明。</summary>
    public string SelectedStateDetail
    {
        get
        {
            if (Document is not { } doc || doc.States.FirstOrDefault(s => s.Id == SelectedState) is not { } state)
            {
                return "グラフの状態をクリックすると詳細を表示します";
            }
            var lines = new List<string>
            {
                $"区間: {state.Segment}",
                $"レイヤー: {(state.Layers.Count > 0 ? string.Join(", ", state.Layers) : "なし")}",
            };
            if (state.MinDwellBars > 0)
            {
                lines.Add($"最低滞在: {state.MinDwellBars:0.###} 小節");
            }
            var outgoing = doc.Transitions.Where(t => t.AppliesFrom(state.Id)).ToList();
            lines.Add(outgoing.Count > 0
                ? "出ていく遷移: " + string.Join("、", outgoing.Select(t => $"{t.Id}（{t.When.Display}）"))
                : "出ていく遷移: なし");
            var rules = doc.LayerRules.Where(r => r.States.Count == 0 || r.States.Contains(state.Id)).ToList();
            if (rules.Count > 0)
            {
                lines.Add("レイヤー規則: " + string.Join("、", rules.Select(r => $"{r.Layer}（{r.When.Display}）")));
            }
            if (state.Note is { } note)
            {
                lines.Add(note);
            }
            return string.Join("\n", lines);
        }
    }

    /// <summary>.improj を開く（検証 → 表示用に読込 → 試聴セッション作成）。</summary>
    public void Open(string path)
    {
        CloseSession();
        Log.Clear();
        Diagnostics.Clear();
        Stems.Clear();
        try
        {
            AtmosphereSession.EnsureCompatible();
        }
        catch (Exception e) when (e is DllNotFoundException or EntryPointNotFoundException or AtmosphereException)
        {
            SetStatus($"再生コア（Rust）を読み込めません: {e.Message}", error: true);
            return;
        }

        CheckReport report;
        try
        {
            report = AtmosphereSession.Check(path);
            Document = ProjectDocument.Load(path);
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException or JsonException or AtmosphereException)
        {
            Document = null;
            SetStatus($"開けません: {e.Message}", error: true);
            return;
        }

        foreach (var d in report.Diagnostics)
        {
            Diagnostics.Add(new DiagnosticItemViewModel(d));
        }
        BuildLists(Document);
        UpdateDiagnosticsSummary(report);

        if (report.Error is { } error)
        {
            SetStatus(error, error: true);
            return;
        }
        if (!report.Ok)
        {
            SetStatus("検証エラーがあるため試聴できません。「検証結果」を確認してください", error: true);
            return;
        }
        StartSession(path);
    }

    private void BuildLists(ProjectDocument doc)
    {
        Parameters.Clear();
        Triggers.Clear();
        States.Clear();
        Transitions.Clear();
        Segments.Clear();
        foreach (var p in doc.Parameters)
        {
            Parameters.Add(new ParameterViewModel(p, SendParameter));
        }
        foreach (var t in doc.Triggers)
        {
            Triggers.Add(new TriggerViewModel(t, SendTrigger));
        }
        foreach (var s in doc.States)
        {
            States.Add(new StateItemViewModel(s, s.Id == doc.InitialState));
        }
        foreach (var t in doc.Transitions)
        {
            Transitions.Add(new TransitionItemViewModel(t));
        }
        foreach (var s in doc.Segments)
        {
            Segments.Add(s);
        }
        SelectedState = doc.InitialState;
        ApplyState(doc.InitialState, null);
        BuildSpatialItems(doc);
    }

    private void BuildSpatialItems(ProjectDocument doc)
    {
        var selected = SelectedSpatialItem is { } s ? (s.Kind, s.Id) : default;
        SpatialItems.Clear();
        var index = 0;
        foreach (var layer in doc.Layers)
        {
            SpatialItems.Add(new SpatialItemViewModel(
                SpatialItemKind.Layer, layer.Id, layer.Stem, layer.Segment, layer.Position, index++, OnSpatialChanged));
        }
        foreach (var stinger in doc.Stingers)
        {
            SpatialItems.Add(new SpatialItemViewModel(
                SpatialItemKind.Stinger, stinger.Id, stinger.Stem, null, stinger.Position, index++, OnSpatialChanged));
        }
        SelectedSpatialItem = SpatialItems.FirstOrDefault(i => (i.Kind, i.Id) == selected) ?? SpatialItems.FirstOrDefault();
        IsSpatialDirty = false;
        // 範囲に全部が収まるように
        var farthest = SpatialItems.Where(i => i.IsPlaced).Select(i => i.Distance).DefaultIfEmpty(0).Max();
        SpatialViewRadius = SpatialViewRadii.FirstOrDefault(r => r >= farthest * 1.1, SpatialViewRadii[^1]);
        if (SpatialViewRadius < 5)
        {
            SpatialViewRadius = 5;
        }
    }

    private void OnSpatialChanged(SpatialItemViewModel item)
    {
        IsSpatialDirty = true;
        SendPosition(item);
    }

    private void SendPosition(SpatialItemViewModel item)
    {
        if (_session is null)
        {
            return;
        }
        try
        {
            if (item.Kind == SpatialItemKind.Layer)
            {
                _session.SetLayerPosition(item.Id, item.Position);
            }
            else
            {
                _session.SetStingerPosition(item.Id, item.Position);
            }
        }
        catch (AtmosphereException e)
        {
            SetStatus(e.Message, error: true);
        }
        catch (EntryPointNotFoundException)
        {
            SetStatus("再生コアが古いため空間配置を試聴に反映できません。再ビルドしてください", error: true);
        }
    }

    /// <summary>空間配置を .improj へ書き込む。</summary>
    [RelayCommand(CanExecute = nameof(IsSpatialDirty))]
    private void SaveSpatial()
    {
        if (Document is not { } doc)
        {
            return;
        }
        try
        {
            SpatialLayoutWriter.Save(
                doc.FilePath,
                SpatialItems.Where(i => i.Kind == SpatialItemKind.Layer).ToDictionary(i => i.Id, i => i.Position),
                SpatialItems.Where(i => i.Kind == SpatialItemKind.Stinger).ToDictionary(i => i.Id, i => i.Position));
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException or JsonException or InvalidOperationException)
        {
            SetStatus($"保存できません: {e.Message}", error: true);
            return;
        }
        // 表示用のモデルも読み直す（試聴は続けたまま）
        try
        {
            Document = ProjectDocument.Load(doc.FilePath);
        }
        catch (Exception e) when (e is IOException or JsonException)
        {
            SetStatus($"保存しましたが読み直せません: {e.Message}", error: true);
            return;
        }
        IsSpatialDirty = false;
        SetStatus($"空間配置を保存しました（{Path.GetFileName(doc.FilePath)}）");
    }

    /// <summary>保存してある配置へ戻す。</summary>
    [RelayCommand(CanExecute = nameof(IsSpatialDirty))]
    private void RevertSpatial()
    {
        if (Document is not { } doc)
        {
            return;
        }
        BuildSpatialItems(doc);
        foreach (var item in SpatialItems)
        {
            SendPosition(item);
        }
        SetStatus("空間配置を保存済みの状態へ戻しました");
    }

    private void StartSession(string path)
    {
        try
        {
            _session = AtmosphereSession.Open(path, PlaceholderOption.Policy);
        }
        catch (AtmosphereException e)
        {
            SetStatus($"試聴の準備に失敗しました: {e.Message}", error: true);
            return;
        }
        Stems.Clear();
        foreach (var stem in _session.Info.Stems)
        {
            Stems.Add(new StemItemViewModel(stem));
        }
        HasSession = true;
        if (IsSpatialDirty)
        {
            // 曲頭へ戻したときなど、まだ保存していない配置を新しいセッションへ渡す
            foreach (var item in SpatialItems)
            {
                SendPosition(item);
            }
        }
        _timer.Start();
        Poll();
        var placeholders = _session.Info.Stems.Count(s => s.Status == "placeholder");
        SetStatus(placeholders > 0
            ? $"開きました。素材 {_session.Info.Stems.Count} 件のうち {placeholders} 件は仮音源（拍ごとのガイド音）で鳴ります"
            : "開きました");
    }

    private void CloseSession()
    {
        _timer.Stop();
        _session?.Dispose();
        _session = null;
        HasSession = false;
        IsPlaying = false;
    }

    /// <summary>ファイルを読み直し、曲頭から始め直す。</summary>
    [RelayCommand]
    private void Reload()
    {
        if (Document is { } doc)
        {
            Open(doc.FilePath);
        }
    }

    [RelayCommand(CanExecute = nameof(HasSession))]
    private void Rewind()
    {
        if (Document is not { } doc)
        {
            return;
        }
        CloseSession();
        Log.Clear();
        foreach (var p in Parameters)
        {
            p.Sync(p.Def.Default);
        }
        StartSession(doc.FilePath);
        SetStatus("曲頭へ戻しました（パラメーターは既定値）");
    }

    [RelayCommand(CanExecute = nameof(CanPlay))]
    private void Play()
    {
        Try(() =>
        {
            _session!.Play();
            IsPlaying = true;
            SetStatus("再生中");
        });
    }

    private bool CanStop() => HasSession && IsPlaying;

    [RelayCommand(CanExecute = nameof(CanStop))]
    private void Stop()
    {
        Try(() =>
        {
            _session!.Stop();
            IsPlaying = false;
            SetStatus("停止しました（再生位置は保持）");
        });
        Poll();
    }

    /// <summary>出力機器を使わずに 1 小節進める（音は出さない）。遷移の確認や、出力機器が無い環境向け。</summary>
    [RelayCommand(CanExecute = nameof(CanPlay))]
    private void AdvanceBar()
    {
        Try(() => _session!.Advance((long)Math.Round(_session.Info.FramesPerBar)));
        Poll();
    }

    [RelayCommand]
    private void ClearLog() => Log.Clear();

    partial void OnPlaceholderOptionChanged(PlaceholderOption value)
    {
        if (HasSession && Document is { } doc)
        {
            Open(doc.FilePath);
        }
    }

    private void SendParameter(string id, double value)
    {
        Try(() => _session?.SetParameter(id, value));
        Poll();
    }

    private void SendTrigger(string id)
    {
        Try(() => _session?.Trigger(id));
        Poll();
    }

    private void Try(Action action)
    {
        try
        {
            action();
        }
        catch (AtmosphereException e)
        {
            SetStatus(e.Message, error: true);
        }
    }

    private void Poll()
    {
        if (_session is null)
        {
            return;
        }
        PollReport report;
        try
        {
            report = _session.Poll();
        }
        catch (AtmosphereException e)
        {
            SetStatus(e.Message, error: true);
            return;
        }

        Position = report.Position;
        var time = TimeSpan.FromSeconds(report.Seconds);
        Clock = $"{(int)time.TotalMinutes}:{time.Seconds:00}.{time.Milliseconds:000}";
        CurrentSegment = report.Segment;
        SegmentProgress = report.SegmentBars > 0 ? report.SegmentBar / report.SegmentBars : 0;
        SegmentProgressText = $"{Math.Floor(report.SegmentBar) + 1:0} / {report.SegmentBars:0.##} 小節";
        ActiveLayersText = report.ActiveLayers.Count > 0 ? string.Join(", ", report.ActiveLayers) : "なし";
        foreach (var item in SpatialItems)
        {
            item.IsActive = item.Kind == SpatialItemKind.Layer && report.ActiveLayers.Contains(item.Id);
        }
        PendingText = report.Pending is { } p ? $"{p.Transition} → {p.To}（{p.Position}）" : "なし";
        ApplyState(report.State, report.Pending?.Transition);
        IsPlaying = report.Playing;

        foreach (var value in report.Parameters)
        {
            Parameters.FirstOrDefault(x => x.Id == value.Id)?.Sync(value.Value);
        }
        foreach (var record in report.Log)
        {
            Log.Add(new LogItemViewModel(record));
        }
        while (Log.Count > MaxLogItems)
        {
            Log.RemoveAt(0);
        }
        if (report.DroppedLog > 0)
        {
            SetStatus($"遷移ログが {report.DroppedLog} 件あふれました", error: true);
        }
        if (report.OutputError is { } outputError)
        {
            SetStatus($"出力機器のエラー: {outputError}", error: true);
        }
    }

    private void ApplyState(string? state, string? pendingTransition)
    {
        CurrentState = state;
        PendingTransitionId = pendingTransition;
        foreach (var s in States)
        {
            s.IsCurrent = s.Id == state;
        }
        foreach (var t in Transitions)
        {
            t.IsAvailable = state is not null && t.Def.AppliesFrom(state) && t.Def.To != state;
            t.IsPending = t.Id == pendingTransition;
        }
    }

    private void UpdateDiagnosticsSummary(CheckReport report)
    {
        var errors = report.Diagnostics.Count(d => d.IsError);
        var warnings = report.Diagnostics.Count - errors;
        DiagnosticsSummary = (errors, warnings) switch
        {
            (0, 0) => "問題なし",
            _ => string.Format(CultureInfo.InvariantCulture, "エラー {0}・警告 {1}", errors, warnings),
        };
    }

    private void SetStatus(string message, bool error = false)
    {
        StatusMessage = message;
        StatusIsError = error;
    }

    public void Dispose() => CloseSession();
}
