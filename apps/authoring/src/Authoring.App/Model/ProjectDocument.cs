using System.Globalization;
using System.Text.Json;
using Atmosphere.Bindings;

namespace Authoring.App.Model;

public sealed record StemDef(string Id, string Path, string? Note);

public sealed record ParameterDef(string Id, string Type, double Min, double Max, double Default, string? Note)
{
    public bool IsBoolean => Type == "boolean";
    public bool IsInteger => Type == "integer";
}

public sealed record TriggerDef(string Id, string? Note);

public sealed record MarkerDef(string Id, int Bar, double Beat);

public sealed record SegmentDef(string Id, int LengthBars, int[]? LoopBars, IReadOnlyList<MarkerDef> Markers, string? Note)
{
    public string Summary =>
        LoopBars is { Length: 2 }
            ? $"{LengthBars} 小節（{LoopBars[0]}〜{LoopBars[1]} 小節をループ）"
            : $"{LengthBars} 小節（ループなし）";
}

public sealed record LayerDef(string Id, string Segment, string Stem, double GainDb, SpatialPoint? Position, string? Note);

public sealed record StateDef(string Id, string Segment, IReadOnlyList<string> Layers, double MinDwellBars, string? Note);

/// <summary>遷移・レイヤー規則の条件。</summary>
public sealed record ConditionDef(string? Trigger, string? Parameter, double? AtLeast, double? AtMost)
{
    public string Display =>
        Trigger is not null ? $"Trigger {Trigger}"
        : Parameter is not null && AtLeast is { } least ? $"{Parameter} ≥ {Format(least)}"
        : Parameter is not null && AtMost is { } most ? $"{Parameter} ≤ {Format(most)}"
        : "（条件なし）";

    private static string Format(double value) => value.ToString("0.###", CultureInfo.InvariantCulture);
}

public sealed record TransitionDef(
    string Id,
    string? From,
    string To,
    ConditionDef When,
    string Sync,
    int Priority,
    double Hysteresis,
    double FadeOutMs,
    double FadeInMs,
    string? Stinger,
    string? Note)
{
    /// <summary>すべての状態から遷移できる（from 省略または "*"）。</summary>
    public bool FromAny => From is null or "*";

    public string FromDisplay => FromAny ? "任意" : From!;

    public bool AppliesFrom(string state) => FromAny || From == state;
}

public sealed record LayerRuleDef(
    string Layer,
    IReadOnlyList<string> States,
    ConditionDef When,
    double Hysteresis,
    string Sync,
    double FadeInMs,
    double FadeOutMs,
    string? Note);

public sealed record StingerDef(string Id, string Stem, double GainDb, SpatialPoint? Position, string? Note);

public sealed record StingerRuleDef(string Trigger, string Stinger, IReadOnlyList<string> States, string Sync);

/// <summary>
/// 編集形式（.improj v1）の表示用モデル。検証・再生は Rust 側（music-project / music-runtime）が行い、
/// ここでは画面に出すために寛容に読む（未知のキーや型の誤りは検証結果に任せる）。
/// </summary>
public sealed class ProjectDocument
{
    public required string FilePath { get; init; }
    public required string Name { get; init; }
    public string? Note { get; init; }
    public string? Key { get; init; }
    public int SampleRate { get; init; } = 48000;
    public double Bpm { get; init; }
    public int[] TimeSignature { get; init; } = [4, 4];
    public required IReadOnlyList<StemDef> Stems { get; init; }
    public required IReadOnlyList<ParameterDef> Parameters { get; init; }
    public required IReadOnlyList<TriggerDef> Triggers { get; init; }
    public required IReadOnlyList<SegmentDef> Segments { get; init; }
    public required IReadOnlyList<LayerDef> Layers { get; init; }
    public required IReadOnlyList<StateDef> States { get; init; }
    public required string InitialState { get; init; }
    public required IReadOnlyList<TransitionDef> Transitions { get; init; }
    public required IReadOnlyList<LayerRuleDef> LayerRules { get; init; }
    public required IReadOnlyList<StingerDef> Stingers { get; init; }
    public required IReadOnlyList<StingerRuleDef> StingerRules { get; init; }

    /// <summary>状態グラフのノード位置（Graphs/*.imgraph）。無い状態は自動で並べる。</summary>
    public required IReadOnlyDictionary<string, (double X, double Y)> NodePositions { get; init; }

    public string TempoDisplay =>
        $"{Bpm.ToString("0.###", CultureInfo.InvariantCulture)} BPM・{TimeSignature[0]}/{TimeSignature[1]}";

    public static ProjectDocument Load(string path)
    {
        using var stream = File.OpenRead(path);
        using var json = JsonDocument.Parse(stream, new JsonDocumentOptions
        {
            AllowTrailingCommas = true,
            CommentHandling = JsonCommentHandling.Skip,
        });
        var root = json.RootElement;
        var tempo = Obj(root, "tempo");
        return new ProjectDocument
        {
            FilePath = Path.GetFullPath(path),
            Name = Str(root, "name") ?? Path.GetFileNameWithoutExtension(path),
            Note = Str(root, "note"),
            Key = Str(root, "key"),
            SampleRate = (int)(Num(root, "sampleRate") ?? 48000),
            Bpm = tempo is { } t ? Num(t, "bpm") ?? 120 : 120,
            TimeSignature = tempo is { } ts && Arr(ts, "timeSignature") is { } sig && sig.Count == 2
                ? [(int)sig[0].GetDouble(), (int)sig[1].GetDouble()]
                : [4, 4],
            Stems = Items(root, "stems", e => new StemDef(Str(e, "id") ?? "", Str(e, "path") ?? "", Str(e, "note"))),
            Parameters = Items(root, "parameters", ReadParameter),
            Triggers = Items(root, "triggers", e => new TriggerDef(Str(e, "id") ?? "", Str(e, "note"))),
            Segments = Items(root, "segments", e => new SegmentDef(
                Str(e, "id") ?? "",
                (int)(Num(e, "lengthBars") ?? 0),
                Arr(e, "loopBars") is { Count: 2 } loop ? [(int)loop[0].GetDouble(), (int)loop[1].GetDouble()] : null,
                Items(e, "markers", m => new MarkerDef(Str(m, "id") ?? "", (int)(Num(m, "bar") ?? 1), Num(m, "beat") ?? 1)),
                Str(e, "note"))),
            Layers = Items(root, "layers", e => new LayerDef(
                Str(e, "id") ?? "", Str(e, "segment") ?? "", Str(e, "stem") ?? "", Num(e, "gainDb") ?? 0, ReadPosition(e), Str(e, "note"))),
            States = Items(root, "states", e => new StateDef(
                Str(e, "id") ?? "", Str(e, "segment") ?? "", Strings(e, "layers"), Num(e, "minDwellBars") ?? 0, Str(e, "note"))),
            InitialState = Str(root, "initialState") ?? "",
            Transitions = Items(root, "transitions", ReadTransition),
            LayerRules = Items(root, "layerRules", e => new LayerRuleDef(
                Str(e, "layer") ?? "",
                Strings(e, "states"),
                ReadCondition(e),
                Num(e, "hysteresis") ?? 0,
                Str(e, "sync") ?? "nextBar",
                Num(e, "fadeInMs") ?? 0,
                Num(e, "fadeOutMs") ?? 0,
                Str(e, "note"))),
            Stingers = Items(root, "stingers", e => new StingerDef(
                Str(e, "id") ?? "", Str(e, "stem") ?? "", Num(e, "gainDb") ?? 0, ReadPosition(e), Str(e, "note"))),
            StingerRules = Items(root, "stingerRules", e => new StingerRuleDef(
                Str(e, "trigger") ?? "", Str(e, "stinger") ?? "", Strings(e, "states"), Str(e, "sync") ?? "nextBar")),
            NodePositions = GraphLayout.Load(path),
        };
    }

    private static ParameterDef ReadParameter(JsonElement e)
    {
        var type = Str(e, "type") ?? "float";
        var (min, max) = type switch
        {
            "boolean" => (0.0, 1.0),
            "integer" => (Num(e, "min") ?? 0, Num(e, "max") ?? 100),
            _ => (Num(e, "min") ?? 0, Num(e, "max") ?? 1),
        };
        return new ParameterDef(Str(e, "id") ?? "", type, min, max, Num(e, "default") ?? min, Str(e, "note"));
    }

    private static TransitionDef ReadTransition(JsonElement e)
    {
        var from = Str(e, "from");
        var to = Str(e, "to") ?? "";
        // 省略時の ID は Rust 側（music-project）と同じ "<from>-to-<to>"
        var id = Str(e, "id") ?? $"{(from is null or "*" ? "any" : from)}-to-{to}";
        return new TransitionDef(
            id,
            from,
            to,
            ReadCondition(e),
            Str(e, "sync") ?? "nextBar",
            (int)(Num(e, "priority") ?? 0),
            Num(e, "hysteresis") ?? 0,
            Num(e, "fadeOutMs") ?? 0,
            Num(e, "fadeInMs") ?? 0,
            Str(e, "stinger"),
            Str(e, "note"));
    }

    /// <summary>空間上の位置（省略時の仰角 0°・距離 1 m は Rust 側と同じ）。</summary>
    private static SpatialPoint? ReadPosition(JsonElement owner) =>
        Obj(owner, "position") is { } p && Num(p, "azimuth") is { } azimuth
            ? new SpatialPoint(azimuth, Num(p, "elevation") ?? 0, Num(p, "distance") ?? 1)
            : null;

    private static ConditionDef ReadCondition(JsonElement owner) =>
        Obj(owner, "when") is { } w
            ? new ConditionDef(Str(w, "trigger"), Str(w, "parameter"), Num(w, "atLeast"), Num(w, "atMost"))
            : new ConditionDef(null, null, null, null);

    internal static JsonElement? Obj(JsonElement e, string name) =>
        e.ValueKind == JsonValueKind.Object && e.TryGetProperty(name, out var v) && v.ValueKind == JsonValueKind.Object ? v : null;

    internal static string? Str(JsonElement e, string name) =>
        e.ValueKind == JsonValueKind.Object && e.TryGetProperty(name, out var v) && v.ValueKind == JsonValueKind.String ? v.GetString() : null;

    internal static double? Num(JsonElement e, string name) =>
        e.ValueKind == JsonValueKind.Object && e.TryGetProperty(name, out var v) && v.ValueKind == JsonValueKind.Number ? v.GetDouble() : null;

    private static List<JsonElement>? Arr(JsonElement e, string name) =>
        e.ValueKind == JsonValueKind.Object && e.TryGetProperty(name, out var v) && v.ValueKind == JsonValueKind.Array
            ? [.. v.EnumerateArray()]
            : null;

    private static IReadOnlyList<string> Strings(JsonElement e, string name) =>
        Arr(e, name)?.Where(x => x.ValueKind == JsonValueKind.String).Select(x => x.GetString()!).ToList() ?? [];

    private static IReadOnlyList<T> Items<T>(JsonElement e, string name, Func<JsonElement, T> read) =>
        Arr(e, name)?.Where(x => x.ValueKind == JsonValueKind.Object).Select(read).ToList() ?? [];
}

/// <summary>状態グラフ画面の表示情報（atmosphere.graph-layout）。</summary>
public static class GraphLayout
{
    /// <summary>プロジェクトと同じフォルダーの Graphs/*.imgraph から、このプロジェクトを指すものを探す。</summary>
    public static IReadOnlyDictionary<string, (double X, double Y)> Load(string projectPath)
    {
        var result = new Dictionary<string, (double, double)>();
        var projectFull = Path.GetFullPath(projectPath);
        var graphs = Path.Combine(Path.GetDirectoryName(projectFull)!, "Graphs");
        if (!Directory.Exists(graphs))
        {
            return result;
        }
        foreach (var file in Directory.EnumerateFiles(graphs, "*.imgraph").Order())
        {
            try
            {
                using var json = JsonDocument.Parse(File.ReadAllText(file));
                var root = json.RootElement;
                var project = ProjectDocument.Str(root, "project");
                if (project is null
                    || Path.GetFullPath(Path.Combine(Path.GetDirectoryName(file)!, project)) != projectFull
                    || ProjectDocument.Obj(root, "nodes") is not { } nodes)
                {
                    continue;
                }
                foreach (var node in nodes.EnumerateObject())
                {
                    if (ProjectDocument.Num(node.Value, "x") is { } x && ProjectDocument.Num(node.Value, "y") is { } y)
                    {
                        result[node.Name] = (x, y);
                    }
                }
                return result;
            }
            catch (JsonException)
            {
                // 表示情報が壊れていても、プロジェクトは自動配置で開く
            }
        }
        return result;
    }
}
