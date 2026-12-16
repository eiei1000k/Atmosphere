using System.Runtime.InteropServices;

namespace Atmosphere.Bindings;

/// <summary>Rust 再生コアの C ABI（bindings/include/adaptive_music.h と同じ宣言）。</summary>
internal static partial class NativeMethods
{
    /// <summary>libatmosphere.dylib / atmosphere.dll / libatmosphere.so</summary>
    public const string Library = "atmosphere";

    public const uint AbiVersion = 1;

    [LibraryImport(Library, EntryPoint = "atm_abi_version")]
    public static partial uint AbiVersionOfLibrary();

    [LibraryImport(Library, EntryPoint = "atm_last_error")]
    public static partial nint LastError();

    [LibraryImport(Library, EntryPoint = "atm_string_free")]
    public static partial void StringFree(nint text);

    [LibraryImport(Library, EntryPoint = "atm_project_check", StringMarshalling = StringMarshalling.Utf8)]
    public static partial nint ProjectCheck(string path);

    [LibraryImport(Library, EntryPoint = "atm_session_open", StringMarshalling = StringMarshalling.Utf8)]
    public static partial AtmStatus SessionOpen(string path, uint placeholder, out SessionHandle session);

    [LibraryImport(Library, EntryPoint = "atm_session_free")]
    public static partial void SessionFree(nint session);

    [LibraryImport(Library, EntryPoint = "atm_session_info")]
    public static partial nint SessionInfo(SessionHandle session);

    [LibraryImport(Library, EntryPoint = "atm_session_set_parameter", StringMarshalling = StringMarshalling.Utf8)]
    public static partial AtmStatus SessionSetParameter(SessionHandle session, string id, double value);

    [LibraryImport(Library, EntryPoint = "atm_session_trigger", StringMarshalling = StringMarshalling.Utf8)]
    public static partial AtmStatus SessionTrigger(SessionHandle session, string id);

    [LibraryImport(Library, EntryPoint = "atm_session_set_layer_position", StringMarshalling = StringMarshalling.Utf8)]
    public static partial AtmStatus SessionSetLayerPosition(
        SessionHandle session, string id, uint placed, double azimuth, double elevation, double distance);

    [LibraryImport(Library, EntryPoint = "atm_session_set_stinger_position", StringMarshalling = StringMarshalling.Utf8)]
    public static partial AtmStatus SessionSetStingerPosition(
        SessionHandle session, string id, uint placed, double azimuth, double elevation, double distance);

    [LibraryImport(Library, EntryPoint = "atm_session_render")]
    public static unsafe partial AtmStatus SessionRender(SessionHandle session, float* output, nuint frames);

    [LibraryImport(Library, EntryPoint = "atm_session_play")]
    public static partial AtmStatus SessionPlay(SessionHandle session);

    [LibraryImport(Library, EntryPoint = "atm_session_stop")]
    public static partial AtmStatus SessionStop(SessionHandle session);

    [LibraryImport(Library, EntryPoint = "atm_session_poll")]
    public static partial nint SessionPoll(SessionHandle session);

    /// <summary>ライブラリが返した文字列を取り出して解放する。</summary>
    public static string? TakeString(nint text)
    {
        if (text == 0)
        {
            return null;
        }
        try
        {
            return Marshal.PtrToStringUTF8(text);
        }
        finally
        {
            StringFree(text);
        }
    }

    public static string? TakeLastError() => TakeString(LastError());
}

/// <summary>セッションのネイティブハンドル。</summary>
internal sealed class SessionHandle : Microsoft.Win32.SafeHandles.SafeHandleZeroOrMinusOneIsInvalid
{
    public SessionHandle() : base(ownsHandle: true)
    {
    }

    protected override bool ReleaseHandle()
    {
        NativeMethods.SessionFree(handle);
        return true;
    }
}
