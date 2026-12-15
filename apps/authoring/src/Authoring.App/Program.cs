using Avalonia;

namespace Authoring.App;

internal static class Program
{
    /// <summary>引数に .improj のパスを渡すと、起動時に開く。</summary>
    [STAThread]
    public static void Main(string[] args) =>
        BuildAvaloniaApp().StartWithClassicDesktopLifetime(args);

    public static AppBuilder BuildAvaloniaApp() =>
        AppBuilder.Configure<App>()
            .UsePlatformDetect()
            .WithInterFont()
            .LogToTrace();
}
