using System.Collections.Specialized;
using Authoring.App.ViewModels;
using Avalonia.Controls;
using Avalonia.Input;
using Avalonia.Interactivity;
using Avalonia.Platform.Storage;
using Avalonia.Threading;

namespace Authoring.App.Views;

public sealed partial class MainWindow : Window
{
    private static readonly FilePickerFileType ProjectFile = new("Atmosphere プロジェクト")
    {
        Patterns = ["*.improj"],
    };

    private MainWindowViewModel? _subscribed;

    public MainWindow()
    {
        InitializeComponent();
        DataContextChanged += (_, _) => Subscribe();
    }

    private MainWindowViewModel? ViewModel => DataContext as MainWindowViewModel;

    private void Subscribe()
    {
        if (_subscribed is not null)
        {
            _subscribed.Log.CollectionChanged -= OnLogChanged;
        }
        _subscribed = ViewModel;
        if (_subscribed is not null)
        {
            _subscribed.Log.CollectionChanged += OnLogChanged;
        }
    }

    /// <summary>新しい記録が来たら末尾を表示する。</summary>
    private void OnLogChanged(object? sender, NotifyCollectionChangedEventArgs e)
    {
        if (e.Action == NotifyCollectionChangedAction.Add && ViewModel is { Log.Count: > 0 } vm)
        {
            // 追加した行の配置が終わってから末尾へ移る
            Dispatcher.UIThread.Post(() => LogList.ScrollIntoView(vm.Log.Count - 1), DispatcherPriority.Background);
        }
    }

    protected override void OnKeyDown(KeyEventArgs e)
    {
        base.OnKeyDown(e);
        // Ctrl+O（macOS は ⌘O）
        if (e.Key == Key.O && e.KeyModifiers is KeyModifiers.Control or KeyModifiers.Meta)
        {
            e.Handled = true;
            OnOpenClick(this, new RoutedEventArgs());
        }
    }

    private async void OnOpenClick(object? sender, RoutedEventArgs e)
    {
        var files = await StorageProvider.OpenFilePickerAsync(new FilePickerOpenOptions
        {
            Title = "プロジェクトを開く",
            AllowMultiple = false,
            FileTypeFilter = [ProjectFile, FilePickerFileTypes.All],
        });
        if (files is [var file, ..] && file.TryGetLocalPath() is { } path)
        {
            ViewModel?.Open(path);
        }
    }
}
