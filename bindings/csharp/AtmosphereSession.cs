using System.Text.Json;
using System.Text.Json.Serialization.Metadata;

namespace Atmosphere.Bindings;

/// <summary>再生コアの呼び出しに失敗した。</summary>
public sealed class AtmosphereException(AtmStatus status, string message) : Exception(message)
{
    public AtmStatus Status { get; } = status;
}

/// <summary>
/// 試聴セッション。1 つの再生インスタンス（Rust の Runtime）を所有し、制御と描画を同じインスタンスで行う。
/// 1 つのセッションを複数スレッドから同時に呼ばないこと。
/// </summary>
public sealed class AtmosphereSession : IDisposable
{
    private readonly SessionHandle _handle;

    private AtmosphereSession(SessionHandle handle, SessionInfo info)
    {
        _handle = handle;
        Info = info;
    }

    public SessionInfo Info { get; }

    /// <summary>読み込んだネイティブライブラリの ABI 版がこのバインディングと一致するか確かめる。</summary>
    public static void EnsureCompatible()
    {
        var version = NativeMethods.AbiVersionOfLibrary();
        if (version != NativeMethods.AbiVersion)
        {
            throw new AtmosphereException(
                AtmStatus.InvalidArgument,
                $"再生コアの ABI 版 {version} がバインディング（{NativeMethods.AbiVersion}）と一致しません");
        }
    }

    /// <summary>.improj を検証する（素材は読まない）。</summary>
    public static CheckReport Check(string path) =>
        Deserialize(NativeMethods.ProjectCheck(path), BindingsJsonContext.Default.CheckReport);

    /// <summary>プロジェクトと素材を読み込んでセッションを作る。</summary>
    public static AtmosphereSession Open(string path, PlaceholderPolicy placeholder)
    {
        var status = NativeMethods.SessionOpen(path, (uint)placeholder, out var handle);
        if (status != AtmStatus.Ok)
        {
            handle.Dispose();
            throw Failure(status);
        }
        try
        {
            var info = Deserialize(NativeMethods.SessionInfo(handle), BindingsJsonContext.Default.SessionInfo);
            return new AtmosphereSession(handle, info);
        }
        catch
        {
            handle.Dispose();
            throw;
        }
    }

    public void SetParameter(string id, double value) => Check(NativeMethods.SessionSetParameter(_handle, id, value));

    public void Trigger(string id) => Check(NativeMethods.SessionTrigger(_handle, id));

    /// <summary>
    /// レイヤーの空間配置を変える（鳴っている最中なら短いランプで移る）。<c>null</c> で配置を外す。
    /// 方位角は度（0 が正面、左回りが正）、仰角は度（上が正）、距離はメートル。範囲外は丸められる。
    /// </summary>
    public void SetLayerPosition(string id, SpatialPoint? position) =>
        Check(NativeMethods.SessionSetLayerPosition(
            _handle, id, position is null ? 0u : 1u,
            position?.Azimuth ?? 0, position?.Elevation ?? 0, position?.Distance ?? 1));

    /// <summary>Stinger の空間配置を変える（次に鳴らすときから）。</summary>
    public void SetStingerPosition(string id, SpatialPoint? position) =>
        Check(NativeMethods.SessionSetStingerPosition(
            _handle, id, position is null ? 0u : 1u,
            position?.Azimuth ?? 0, position?.Elevation ?? 0, position?.Distance ?? 1));

    /// <summary>出力機器を使わずに描画する（ステレオ・インターリーブ。長さは偶数）。</summary>
    public unsafe void Render(Span<float> stereo)
    {
        if (stereo.Length % 2 != 0)
        {
            throw new ArgumentException("ステレオ・インターリーブのため長さは偶数にしてください", nameof(stereo));
        }
        fixed (float* output = stereo)
        {
            Check(NativeMethods.SessionRender(_handle, output, (nuint)(stereo.Length / 2)));
        }
    }

    /// <summary>出力機器を使わずに指定フレームだけ進める（音は捨てる）。</summary>
    public void Advance(long frames)
    {
        var buffer = new float[4096 * 2];
        while (frames > 0)
        {
            var n = (int)Math.Min(frames, 4096);
            Render(buffer.AsSpan(0, n * 2));
            frames -= n;
        }
    }

    /// <summary>既定の出力機器で鳴らし始める（止めた位置から続ける）。</summary>
    public void Play() => Check(NativeMethods.SessionPlay(_handle));

    /// <summary>出力を止める（再生位置は保持する）。</summary>
    public void Stop() => Check(NativeMethods.SessionStop(_handle));

    /// <summary>現在の再生状況と、前回以降に増えた遷移ログ。</summary>
    public PollReport Poll() => Deserialize(NativeMethods.SessionPoll(_handle), BindingsJsonContext.Default.PollReport);

    public void Dispose() => _handle.Dispose();

    private static void Check(AtmStatus status)
    {
        if (status != AtmStatus.Ok)
        {
            throw Failure(status);
        }
    }

    private static AtmosphereException Failure(AtmStatus status) =>
        new(status, NativeMethods.TakeLastError() ?? status.ToString());

    private static T Deserialize<T>(nint text, JsonTypeInfo<T> type)
    {
        var json = NativeMethods.TakeString(text) ?? throw Failure(AtmStatus.InvalidArgument);
        return JsonSerializer.Deserialize(json, type)
            ?? throw new AtmosphereException(AtmStatus.InvalidArgument, "再生コアの応答を解釈できません");
    }
}
