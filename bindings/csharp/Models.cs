using System.Text.Json;
using System.Text.Json.Serialization;

namespace Atmosphere.Bindings;

/// <summary>C ABI の結果（AtmStatus）。</summary>
public enum AtmStatus
{
    Ok = 0,
    InvalidArgument = 1,
    Load = 2,
    NotFound = 3,
    Output = 4,
    Busy = 5,
    Panic = 6,
}

/// <summary>
/// 聴取者から見た位置（ITU-R BS.2051 / ADM と同じ向き）。
/// 方位角は度で 0 が正面・左回りが正（+90 が真左）、仰角は度で +90 が真上、距離はメートル。
/// </summary>
public readonly record struct SpatialPoint(double Azimuth, double Elevation, double Distance);

/// <summary>素材が見つからないときの扱い。</summary>
public enum PlaceholderPolicy : uint
{
    /// <summary>見つからない素材は無音。</summary>
    Never = 0,
    /// <summary>見つからない素材だけ仮音源（拍ごとのガイド音）。</summary>
    Missing = 1,
    /// <summary>すべて仮音源。</summary>
    Always = 2,
}

public sealed record DiagnosticRecord(string Severity, string Path, string Message)
{
    public bool IsError => Severity == "error";
}

public sealed record CheckReport(bool Ok, string? Error, IReadOnlyList<DiagnosticRecord> Diagnostics);

public sealed record StemRecord(string Id, string Path, string Status, ulong? Frames, string? Reason);

public sealed record SessionInfo(
    string Name,
    uint SampleRate,
    double Bpm,
    double FramesPerBar,
    IReadOnlyList<StemRecord> Stems,
    IReadOnlyList<DiagnosticRecord> Diagnostics);

public sealed record PendingTransition(string Transition, string To, ulong At, string Position);

public sealed record ParameterValue(string Id, double Value);

/// <summary>遷移ログの 1 件（docs/formats/project.md の「遷移ログのイベント名」）。</summary>
public sealed record LogRecord(
    ulong Frame,
    double Seconds,
    string Position,
    string Event,
    string? Name,
    string? From,
    string? To,
    ulong? At,
    double? Value,
    string? Reason);

public sealed record PollReport(
    bool Playing,
    ulong Frame,
    double Seconds,
    string Position,
    string State,
    string Segment,
    double SegmentBar,
    double SegmentBars,
    PendingTransition? Pending,
    IReadOnlyList<string> ActiveLayers,
    IReadOnlyList<ParameterValue> Parameters,
    IReadOnlyList<LogRecord> Log,
    ulong DroppedLog,
    string? OutputError);

[JsonSourceGenerationOptions(JsonSerializerDefaults.Web)]
[JsonSerializable(typeof(CheckReport))]
[JsonSerializable(typeof(SessionInfo))]
[JsonSerializable(typeof(PollReport))]
internal sealed partial class BindingsJsonContext : JsonSerializerContext;
