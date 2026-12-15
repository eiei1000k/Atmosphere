using System.Globalization;
using Atmosphere.Bindings;
using Authoring.App.Model;
using CommunityToolkit.Mvvm.ComponentModel;
using CommunityToolkit.Mvvm.Input;

namespace Authoring.App.ViewModels;

/// <summary>操作パネルのパラメーター 1 件。値を動かすと再生コアへ送る。</summary>
public sealed partial class ParameterViewModel(ParameterDef def, Action<string, double> send) : ObservableObject
{
    public ParameterDef Def { get; } = def;
    public string Id => Def.Id;
    public string? Note => Def.Note;
    public double Min => Def.Min;
    public double Max => Def.Max;
    public bool IsBoolean => Def.IsBoolean;
    public bool IsSlider => !Def.IsBoolean;
    public double SmallChange => Def.IsInteger ? 1 : (Def.Max - Def.Min) / 100;
    public string RangeText => Def.IsBoolean ? "boolean" : $"{Def.Type}  {Fmt(Def.Min)}〜{Fmt(Def.Max)}";

    [ObservableProperty]
    [NotifyPropertyChangedFor(nameof(ValueText), nameof(BoolValue))]
    public partial double Value { get; set; } = def.Default;

    public string ValueText => Def.IsBoolean ? (Value >= 0.5 ? "true" : "false") : Fmt(Value);

    public bool BoolValue
    {
        get => Value >= 0.5;
        set => Value = value ? 1 : 0;
    }

    /// <summary>再生コア側の値で表示だけ更新する（送り返さない）。</summary>
    public void Sync(double value)
    {
        _syncing = true;
        Value = value;
        _syncing = false;
    }

    private bool _syncing;

    partial void OnValueChanged(double value)
    {
        if (Def.IsInteger && Math.Abs(value - Math.Round(value)) > 1e-9)
        {
            Value = Math.Round(value);
            return;
        }
        if (!_syncing)
        {
            send(Def.Id, value);
        }
    }

    private static string Fmt(double v) => v.ToString("0.###", CultureInfo.InvariantCulture);
}

/// <summary>操作パネルの Trigger 1 件。</summary>
public sealed partial class TriggerViewModel(TriggerDef def, Action<string> send) : ObservableObject
{
    public string Id => def.Id;
    public string? Note => def.Note;

    [RelayCommand]
    private void Fire() => send(def.Id);
}

public sealed partial class StateItemViewModel(StateDef def, bool isInitial) : ObservableObject
{
    public StateDef Def { get; } = def;
    public string Id => Def.Id;
    public string Segment => Def.Segment;
    public string LayersText => Def.Layers.Count > 0 ? string.Join(", ", Def.Layers) : "（レイヤーなし）";
    public string? Note => Def.Note;
    public bool IsInitial { get; } = isInitial;
    public string Badge => IsInitial ? "開始" : "";

    [ObservableProperty]
    public partial bool IsCurrent { get; set; }
}

public sealed partial class TransitionItemViewModel(TransitionDef def) : ObservableObject
{
    public TransitionDef Def { get; } = def;
    public string Id => Def.Id;
    public string Route => $"{Def.FromDisplay} → {Def.To}";
    public string Condition => Def.When.Display;
    public string Sync => Def.Sync;
    public string Details
    {
        get
        {
            var parts = new List<string> { $"優先度 {Def.Priority}" };
            if (Def.FadeOutMs > 0 || Def.FadeInMs > 0)
            {
                parts.Add($"フェード {Def.FadeOutMs:0}/{Def.FadeInMs:0} ms");
            }
            if (Def.Hysteresis > 0)
            {
                parts.Add($"ヒステリシス {Def.Hysteresis:0.###}");
            }
            if (Def.Stinger is { } s)
            {
                parts.Add($"Stinger {s}");
            }
            return string.Join("・", parts);
        }
    }
    public string? Note => Def.Note;

    /// <summary>現在の状態から使える遷移。</summary>
    [ObservableProperty]
    public partial bool IsAvailable { get; set; }

    [ObservableProperty]
    public partial bool IsPending { get; set; }
}

public sealed class LogItemViewModel(LogRecord record)
{
    public string Position => record.Position;
    public string Frame => record.Frame.ToString("N0", CultureInfo.InvariantCulture);
    public string Event => record.Event;
    public string Name => record.Name ?? "";

    public string Detail
    {
        get
        {
            var parts = new List<string>();
            if (record.From is { } from)
            {
                parts.Add($"from {from}");
            }
            if (record.To is { } to)
            {
                parts.Add($"to {to}");
            }
            if (record.Value is { } value)
            {
                parts.Add($"= {value.ToString("0.###", CultureInfo.InvariantCulture)}");
            }
            if (record.At is { } at)
            {
                parts.Add($"at {at.ToString("N0", CultureInfo.InvariantCulture)}");
            }
            if (record.Reason is { } reason)
            {
                parts.Add($"理由 {reason}");
            }
            return string.Join("  ", parts);
        }
    }

    // 色分け用の分類
    public bool IsInput => record.Event is "parameterChanged" or "triggerReceived";
    public bool IsScheduled => record.Event is "transitionScheduled" or "layerScheduled" or "stingerScheduled";
    public bool IsChange => record.Event is "stateChanged" or "segmentStarted";
    public bool IsRejected => record.Event is "transitionIgnored" or "transitionCancelled" or "transitionDeferred"
        or "transitionReplaced" or "layerCancelled" or "stingerDropped";
}

public sealed class DiagnosticItemViewModel(DiagnosticRecord record)
{
    public string Severity => record.IsError ? "エラー" : "警告";
    public bool IsError => record.IsError;
    public string Path => record.Path;
    public string Message => record.Message;
}

public sealed class StemItemViewModel(StemRecord record)
{
    public string Id => record.Id;
    public string Path => record.Path;
    public string Status => record.Status switch
    {
        "loaded" => record.Frames is { } f ? $"読込済み（{f:N0} フレーム）" : "読込済み",
        "placeholder" => "仮音源",
        "silent" => $"無音（{record.Reason}）",
        _ => record.Status,
    };
    public bool IsLoaded => record.Status == "loaded";
}

public sealed record PlaceholderOption(PlaceholderPolicy Policy, string Label)
{
    public override string ToString() => Label;
}
