using System.Globalization;
using Atmosphere.Bindings;
using Avalonia.Media;
using CommunityToolkit.Mvvm.ComponentModel;
using CommunityToolkit.Mvvm.Input;

namespace Authoring.App.ViewModels;

public enum SpatialItemKind
{
    Layer,
    Stinger,
}

/// <summary>
/// 空間配置画面の音源 1 件（レイヤーまたは Stinger）。位置を変えると再生コアへ送る。
/// 方位角は度で 0 が正面・左回りが正（+90 が真左）、仰角は度で上が正、距離はメートル。
/// </summary>
public sealed partial class SpatialItemViewModel : ObservableObject
{
    public const double MinDistance = 0.1;
    public const double MaxDistance = 100;

    // 配置したときの初期位置（ステレオ・サラウンドの定番の向きから順に）
    private static readonly double[] DefaultAzimuths = [30, -30, 0, 110, -110, 60, -60, 150, -150, 90, -90, 180];

    private static readonly Color[] Palette =
    [
        Color.Parse("#60A5FA"), Color.Parse("#F472B6"), Color.Parse("#34D399"), Color.Parse("#FBBF24"),
        Color.Parse("#A78BFA"), Color.Parse("#F87171"), Color.Parse("#22D3EE"), Color.Parse("#A3E635"),
        Color.Parse("#FB923C"), Color.Parse("#E879F9"),
    ];

    private readonly Action<SpatialItemViewModel> _changed;
    private bool _batch;

    public SpatialItemViewModel(
        SpatialItemKind kind, string id, string stem, string? group, SpatialPoint? position, int index,
        Action<SpatialItemViewModel> changed)
    {
        Kind = kind;
        Id = id;
        Stem = stem;
        Group = group;
        _changed = changed;
        Color = Palette[index % Palette.Length];
        Brush = new SolidColorBrush(Color);
        _batch = true;
        if (position is { } p)
        {
            IsPlaced = true;
            Azimuth = p.Azimuth;
            Elevation = p.Elevation;
            Distance = p.Distance;
        }
        else
        {
            Azimuth = DefaultAzimuths[index % DefaultAzimuths.Length];
            Distance = 2;
        }
        _batch = false;
    }

    public SpatialItemKind Kind { get; }
    public string Id { get; }
    public string Stem { get; }

    /// <summary>レイヤーの区間（Stinger は null）。</summary>
    public string? Group { get; }

    public Color Color { get; }
    public IBrush Brush { get; }

    public string KindText => Kind == SpatialItemKind.Layer ? $"レイヤー（区間 {Group}）" : "Stinger";

    public string DetailText => $"{KindText}・素材 {Stem}";

    [ObservableProperty]
    [NotifyPropertyChangedFor(nameof(PositionText), nameof(IsUnplaced))]
    public partial bool IsPlaced { get; set; }

    public bool IsUnplaced => !IsPlaced;

    [ObservableProperty]
    [NotifyPropertyChangedFor(nameof(PositionText), nameof(AzimuthText))]
    public partial double Azimuth { get; set; }

    [ObservableProperty]
    [NotifyPropertyChangedFor(nameof(PositionText), nameof(ElevationText))]
    public partial double Elevation { get; set; }

    [ObservableProperty]
    [NotifyPropertyChangedFor(nameof(PositionText), nameof(DistanceText))]
    public partial double Distance { get; set; }

    /// <summary>今鳴っているレイヤー。</summary>
    [ObservableProperty]
    public partial bool IsActive { get; set; }

    public SpatialPoint? Position => IsPlaced ? new SpatialPoint(Azimuth, Elevation, Distance) : null;

    public string AzimuthText => Azimuth switch
    {
        0 => "正面 0°",
        180 or -180 => "真後ろ 180°",
        > 0 => $"左 {Fmt(Azimuth)}°",
        _ => $"右 {Fmt(-Azimuth)}°",
    };

    public string ElevationText => Elevation switch
    {
        0 => "水平 0°",
        > 0 => $"上 {Fmt(Elevation)}°",
        _ => $"下 {Fmt(-Elevation)}°",
    };

    public string DistanceText => $"{Fmt(Distance)} m";

    public string PositionText => IsPlaced
        ? $"{AzimuthText}・{ElevationText}・{DistanceText}"
        : "配置なし（素材のステレオのまま）";

    /// <summary>まとめて動かす（ドラッグ中など。変更通知は 1 回にまとめる）。</summary>
    public void MoveTo(double azimuth, double distance, double? elevation = null)
    {
        _batch = true;
        Azimuth = NormalizeAzimuth(azimuth);
        Distance = Math.Clamp(distance, MinDistance, MaxDistance);
        if (elevation is { } e)
        {
            Elevation = Math.Clamp(e, -90, 90);
        }
        IsPlaced = true;
        _batch = false;
        _changed(this);
    }

    [RelayCommand]
    private void Place() => IsPlaced = true;

    [RelayCommand]
    private void Unplace() => IsPlaced = false;

    [RelayCommand]
    private void ResetElevation() => Elevation = 0;

    partial void OnIsPlacedChanged(bool value) => Notify();

    partial void OnAzimuthChanged(double value)
    {
        var normalized = NormalizeAzimuth(value);
        if (normalized != value)
        {
            Azimuth = normalized;
            return;
        }
        Notify();
    }

    partial void OnElevationChanged(double value)
    {
        var clamped = Math.Clamp(value, -90, 90);
        if (clamped != value)
        {
            Elevation = clamped;
            return;
        }
        Notify();
    }

    partial void OnDistanceChanged(double value)
    {
        var clamped = Math.Clamp(value, MinDistance, MaxDistance);
        if (clamped != value)
        {
            Distance = clamped;
            return;
        }
        Notify();
    }

    private void Notify()
    {
        if (!_batch)
        {
            _changed(this);
        }
    }

    /// <summary>-180〜180 度へ。</summary>
    public static double NormalizeAzimuth(double azimuth)
    {
        if (!double.IsFinite(azimuth))
        {
            return 0;
        }
        var r = ((azimuth + 180) % 360 + 360) % 360 - 180;
        return r == -180 && azimuth > 0 ? 180 : Math.Round(r, 2);
    }

    private static string Fmt(double v) => v.ToString("0.#", CultureInfo.InvariantCulture);
}
