// 使い方: dotnet run --project apps/authoring/tests/Authoring.Snapshot -- <.improj> <出力フォルダー> [--save-spatial]
// サンプルの操作（HP を下げる → 小節を進める → 撃破）を順に行い、各段階の画面を PNG に保存する。
// 最後に空間配置画面で音源を並べて撮る。--save-spatial を付けると、その配置を .improj へ保存する
// （プロジェクトを書き換えるため、写しに対して使うこと）。
// 出力機器は使わない（「1 小節進める」と同じく音を出さずに処理する）。
using Authoring.App;
using Authoring.App.ViewModels;
using Authoring.App.Views;
using Avalonia;
using Avalonia.Headless;
using Avalonia.Threading;

if (args.Length < 2)
{
    Console.Error.WriteLine("使い方: Authoring.Snapshot <project.improj> <出力フォルダー>");
    return 2;
}
var project = Path.GetFullPath(args[0]);
var outDir = Directory.CreateDirectory(args[1]).FullName;

AppBuilder.Configure<App>()
    .UseSkia()
    .UseHeadless(new AvaloniaHeadlessPlatformOptions { UseHeadlessDrawing = false })
    .WithInterFont()
    .SetupWithoutStarting();

var vm = new MainWindowViewModel();
var window = new MainWindow { DataContext = vm, Width = 1440, Height = 900 };
window.Show();

void Save(string name)
{
    Dispatcher.UIThread.RunJobs();
    var frame = window.CaptureRenderedFrame() ?? throw new InvalidOperationException("描画できません");
    var path = Path.Combine(outDir, name);
    frame.Save(path, new Avalonia.Media.Imaging.PngBitmapEncoderOptions());
    Console.WriteLine(path);
}

Save("0-empty.png");
vm.PlaceholderOption = vm.PlaceholderOptions.First(o => o.Policy == Atmosphere.Bindings.PlaceholderPolicy.Always);
vm.Open(project);
Save("1-opened.png");

// HP を 48 以下へ → 次の小節で Tension が入る
var hp = vm.Parameters.FirstOrDefault();
if (hp is not null)
{
    hp.Value = hp.Def.IsBoolean ? 1 : hp.Def.Min + (hp.Def.Max - hp.Def.Min) * 0.4;
}
vm.AdvanceBarCommand.Execute(null);
vm.AdvanceBarCommand.Execute(null);
Save("2-parameter.png");

// Trigger → 次の小節へ遷移を予約
vm.Triggers.FirstOrDefault()?.FireCommand.Execute(null);
Save("3-pending.png");
vm.AdvanceBarCommand.Execute(null);
Save("4-transitioned.png");

Console.WriteLine($"状態: {vm.CurrentState}, 位置: {vm.Position}, ログ {vm.Log.Count} 件");

// 空間配置: 曲頭へ戻して全レイヤーを鳴らし、音源を並べる
vm.RewindCommand.Execute(null);
foreach (var p in vm.Parameters)
{
    p.Value = p.Def.IsBoolean ? 1 : p.Def.Min;
}
vm.AdvanceBarCommand.Execute(null);
vm.CenterTab = 1;
double[][] spots = [[30, 0, 2], [-30, 0, 2], [0, 0, 1.2], [135, 30, 3], [-100, -15, 4]];
for (var i = 0; i < vm.SpatialItems.Count && i < spots.Length; i++)
{
    vm.SpatialItems[i].MoveTo(spots[i][0], spots[i][2], spots[i][1]);
}
vm.SelectedSpatialItem = vm.SpatialItems.Skip(3).FirstOrDefault() ?? vm.SpatialItems.FirstOrDefault();
Save("5-spatial.png");
if (args.Contains("--save-spatial"))
{
    vm.SaveSpatialCommand.Execute(null);
    Console.WriteLine($"保存: {vm.StatusMessage}");
    Save("6-spatial-saved.png");
}
vm.Dispose();
return 0;
