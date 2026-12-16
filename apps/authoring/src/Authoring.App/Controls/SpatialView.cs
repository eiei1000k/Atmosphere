using System.Collections.Specialized;
using System.ComponentModel;
using System.Globalization;
using Authoring.App.ViewModels;
using Avalonia;
using Avalonia.Controls;
using Avalonia.Data;
using Avalonia.Input;
using Avalonia.Media;

namespace Authoring.App.Controls;

/// <summary>
/// 空間配置（上から見た図）。中央が聴取者で、画面の上が正面。音源をドラッグして方位角と距離を決める。
/// Shift を押しながらドラッグすると 15° / 0.5 m 単位に揃う。ホイールで仰角を変える（Shift で 1° 単位）。
/// 仰角は図の点の大きさと「↑15°」の表示で示す。
/// </summary>
public sealed class SpatialView : Control
{
    public static readonly StyledProperty<IEnumerable<SpatialItemViewModel>?> ItemsProperty =
        AvaloniaProperty.Register<SpatialView, IEnumerable<SpatialItemViewModel>?>(nameof(Items));

    public static readonly StyledProperty<SpatialItemViewModel?> SelectedItemProperty =
        AvaloniaProperty.Register<SpatialView, SpatialItemViewModel?>(nameof(SelectedItem), defaultBindingMode: BindingMode.TwoWay);

    public static readonly StyledProperty<double> RadiusProperty =
        AvaloniaProperty.Register<SpatialView, double>(nameof(Radius), 5);

    private const double Inset = 56;
    private const double DotRadius = 9;

    private static readonly IBrush Background = new SolidColorBrush(Color.Parse("#16181D"));
    private static readonly IBrush Field = new SolidColorBrush(Color.Parse("#1A1D23"));
    private static readonly IBrush Text = new SolidColorBrush(Color.Parse("#E6E8EE"));
    private static readonly IBrush SubText = new SolidColorBrush(Color.Parse("#9AA3B2"));
    private static readonly IBrush FaintText = new SolidColorBrush(Color.Parse("#6B7280"));
    private static readonly IBrush HeadFill = new SolidColorBrush(Color.Parse("#2563EB"));
    private static readonly IBrush LabelFill = new SolidColorBrush(Color.Parse("#E016181D"));
    private static readonly IPen RingPen = new Pen(new SolidColorBrush(Color.Parse("#2A2E37")), 1);
    private static readonly IPen UnitRingPen = new Pen(new SolidColorBrush(Color.Parse("#3A3F4B")), 1, new DashStyle([4, 4], 0));
    private static readonly IPen SpokePen = new Pen(new SolidColorBrush(Color.Parse("#22262E")), 1);
    private static readonly IPen FrontPen = new Pen(new SolidColorBrush(Color.Parse("#3B4252")), 1.5);
    private static readonly IPen HeadPen = new Pen(new SolidColorBrush(Color.Parse("#93C5FD")), 1.5);
    private static readonly IPen SelectedPen = new Pen(Brushes.White, 2.5);
    private static readonly IPen DotPen = new Pen(new SolidColorBrush(Color.Parse("#16181D")), 1.5);
    private static readonly Typeface Regular = new(FontFamily.Default);
    private static readonly Typeface Bold = new(FontFamily.Default, weight: FontWeight.SemiBold);

    private SpatialItemViewModel? _dragging;
    private INotifyCollectionChanged? _collection;
    private readonly HashSet<SpatialItemViewModel> _watched = [];

    static SpatialView()
    {
        AffectsRender<SpatialView>(ItemsProperty, SelectedItemProperty, RadiusProperty);
        ItemsProperty.Changed.AddClassHandler<SpatialView>((view, _) => view.Watch());
        ClipToBoundsProperty.OverrideDefaultValue<SpatialView>(true);
        FocusableProperty.OverrideDefaultValue<SpatialView>(true);
    }

    public IEnumerable<SpatialItemViewModel>? Items
    {
        get => GetValue(ItemsProperty);
        set => SetValue(ItemsProperty, value);
    }

    public SpatialItemViewModel? SelectedItem
    {
        get => GetValue(SelectedItemProperty);
        set => SetValue(SelectedItemProperty, value);
    }

    /// <summary>図の端までの距離（メートル）。</summary>
    public double Radius
    {
        get => GetValue(RadiusProperty);
        set => SetValue(RadiusProperty, value);
    }

    /// <summary>位置・状態が変わったら描き直す。</summary>
    private void Watch()
    {
        if (_collection is not null)
        {
            _collection.CollectionChanged -= OnCollectionChanged;
        }
        foreach (var item in _watched)
        {
            item.PropertyChanged -= OnItemChanged;
        }
        _watched.Clear();
        _collection = Items as INotifyCollectionChanged;
        if (_collection is not null)
        {
            _collection.CollectionChanged += OnCollectionChanged;
        }
        foreach (var item in Items ?? [])
        {
            if (_watched.Add(item))
            {
                item.PropertyChanged += OnItemChanged;
            }
        }
        InvalidateVisual();
    }

    private void OnCollectionChanged(object? sender, NotifyCollectionChangedEventArgs e) => Watch();

    private void OnItemChanged(object? sender, PropertyChangedEventArgs e) => InvalidateVisual();

    private Point Center => new(Bounds.Width / 2, Bounds.Height / 2);

    /// <summary>1 m あたりの画素数。</summary>
    private double Scale => Math.Max(1, (Math.Min(Bounds.Width, Bounds.Height) / 2 - Inset) / Math.Max(0.5, Radius));

    /// <summary>方位角（左回りが正）と距離から画面座標へ。上が正面。</summary>
    private Point ToScreen(double azimuth, double distance)
    {
        var a = azimuth * Math.PI / 180;
        var r = Math.Min(distance, Radius) * Scale;
        return Center + new Vector(-Math.Sin(a) * r, -Math.Cos(a) * r);
    }

    private (double Azimuth, double Distance) FromScreen(Point p)
    {
        var v = p - Center;
        var distance = Math.Sqrt(v.X * v.X + v.Y * v.Y) / Scale;
        var azimuth = Math.Atan2(-v.X, -v.Y) * 180 / Math.PI;
        return (azimuth, distance);
    }

    public override void Render(DrawingContext context)
    {
        var bounds = new Rect(Bounds.Size);
        context.FillRectangle(Background, bounds);
        var center = Center;
        var fieldRadius = Radius * Scale;
        context.DrawEllipse(Field, null, center, fieldRadius, fieldRadius);

        // 30° ごとの方向線
        for (var az = 0; az < 360; az += 30)
        {
            var edge = ToScreen(az, Radius);
            context.DrawLine(az == 0 ? FrontPen : SpokePen, center, edge);
            if (az % 90 != 0)
            {
                var label = ToScreen(az, Radius) + Direction(az) * 14;
                var deg = az <= 180 ? az : az - 360;
                DrawCentered(context, $"{deg}°", Regular, 10, FaintText, label);
            }
        }

        // 距離の輪（1 m は基準距離として点線）
        var step = RingStep(Radius);
        for (var d = step; d <= Radius + 1e-9; d += step)
        {
            context.DrawEllipse(null, RingPen, center, d * Scale, d * Scale);
            DrawCentered(context, $"{d.ToString("0.#", CultureInfo.InvariantCulture)} m", Regular, 10, FaintText,
                center + new Vector(d * Scale * 0.7071 + 14, d * Scale * 0.7071 + 6));
        }
        if (Radius >= 1)
        {
            context.DrawEllipse(null, UnitRingPen, center, Scale, Scale);
        }

        // 前後左右
        DrawCentered(context, "前", Bold, 13, SubText, ToScreen(0, Radius) + new Vector(0, -16));
        DrawCentered(context, "後", Bold, 13, SubText, ToScreen(180, Radius) + new Vector(0, 16));
        DrawCentered(context, "左", Bold, 13, SubText, ToScreen(90, Radius) + new Vector(-16, 0));
        DrawCentered(context, "右", Bold, 13, SubText, ToScreen(-90, Radius) + new Vector(16, 0));

        DrawListener(context, center);

        var items = Items?.Where(i => i.IsPlaced).ToList() ?? [];
        // 選択中を最後に描いて前面へ
        foreach (var item in items.OrderBy(i => i == SelectedItem))
        {
            DrawItem(context, item);
        }

        // 操作の案内は左上に（図の「後」と重ならないように）
        var hint = items.Count == 0
            ? "右の一覧で「配置」を押すと、音源がここに現れます"
            : "ドラッグ: 方向と距離　ホイール・PageUp/Down: 仰角\n矢印キー: 微調整　Shift: 細かく・揃える";
        context.DrawText(Format(hint, Regular, 11, items.Count == 0 ? SubText : FaintText), new Point(10, 8));
    }

    private static Vector Direction(double azimuth)
    {
        var a = azimuth * Math.PI / 180;
        return new Vector(-Math.Sin(a), -Math.Cos(a));
    }

    private static double RingStep(double radius) => radius switch
    {
        <= 2 => 0.5,
        <= 5 => 1,
        <= 10 => 2,
        <= 20 => 5,
        _ => 10,
    };

    private static void DrawListener(DrawingContext context, Point center)
    {
        // 頭（上が正面）: 鼻と耳
        const double r = 13;
        var nose = new StreamGeometry();
        using (var g = nose.Open())
        {
            g.BeginFigure(center + new Vector(-6, -r + 2), true);
            g.LineTo(center + new Vector(0, -r - 8));
            g.LineTo(center + new Vector(6, -r + 2));
            g.EndFigure(true);
        }
        context.DrawGeometry(HeadFill, HeadPen, nose);
        context.DrawEllipse(HeadFill, HeadPen, center + new Vector(-r, 0), 3.5, 6);
        context.DrawEllipse(HeadFill, HeadPen, center + new Vector(r, 0), 3.5, 6);
        context.DrawEllipse(HeadFill, HeadPen, center, r, r);
    }

    private void DrawItem(DrawingContext context, SpatialItemViewModel item)
    {
        var p = ToScreen(item.Azimuth, item.Distance);
        var center = Center;
        var outside = item.Distance > Radius;
        var color = item.Color;
        var faint = new SolidColorBrush(color, 0.35);
        context.DrawLine(new Pen(faint, 1, new DashStyle([2, 3], 0)), center, p);

        // 仰角: 上ほど大きく、下ほど小さく描く
        var size = DotRadius * (1 + item.Elevation / 180);
        if (item.IsActive)
        {
            context.DrawEllipse(new SolidColorBrush(color, 0.22), null, p, size + 9, size + 9);
        }
        var pen = item == SelectedItem ? SelectedPen : DotPen;
        if (item.Kind == SpatialItemKind.Stinger)
        {
            var diamond = new StreamGeometry();
            using (var g = diamond.Open())
            {
                g.BeginFigure(p + new Vector(0, -size - 2), true);
                g.LineTo(p + new Vector(size + 2, 0));
                g.LineTo(p + new Vector(0, size + 2));
                g.LineTo(p + new Vector(-size - 2, 0));
                g.EndFigure(true);
            }
            context.DrawGeometry(item.Brush, pen, diamond);
        }
        else
        {
            context.DrawEllipse(item.Brush, pen, p, size, size);
        }
        if (outside)
        {
            // 表示範囲より遠い: 外側へ矢印
            var dir = Direction(item.Azimuth);
            context.DrawLine(new Pen(item.Brush, 2), p + dir * (size + 2), p + dir * (size + 10));
        }

        var label = item.Elevation != 0
            ? $"{item.Id}  {(item.Elevation > 0 ? "↑" : "↓")}{Math.Abs(item.Elevation).ToString("0", CultureInfo.InvariantCulture)}°"
            : item.Id;
        var formatted = Format(label, item == SelectedItem ? Bold : Regular, 11, Text);
        var box = new Rect(p.X - formatted.Width / 2 - 5, p.Y + size + 4, formatted.Width + 10, formatted.Height + 4);
        context.DrawRectangle(LabelFill, null, box, 4, 4);
        context.DrawText(formatted, new Point(box.X + 5, box.Y + 2));
    }

    private static void DrawCentered(DrawingContext context, string text, Typeface typeface, double size, IBrush brush, Point center)
    {
        var formatted = Format(text, typeface, size, brush);
        context.DrawText(formatted, new Point(center.X - formatted.Width / 2, center.Y - formatted.Height / 2));
    }

    private static FormattedText Format(string text, Typeface typeface, double size, IBrush brush) =>
        new(text, CultureInfo.CurrentUICulture, FlowDirection.LeftToRight, typeface, size, brush);

    private SpatialItemViewModel? HitTest(Point p)
    {
        // 選択中を優先し、手前に描いたものから
        var items = Items?.Where(i => i.IsPlaced).OrderByDescending(i => i == SelectedItem).ToList() ?? [];
        foreach (var item in items)
        {
            var v = ToScreen(item.Azimuth, item.Distance) - p;
            if (v.X * v.X + v.Y * v.Y <= (DotRadius + 6) * (DotRadius + 6))
            {
                return item;
            }
        }
        return null;
    }

    protected override void OnPointerPressed(PointerPressedEventArgs e)
    {
        base.OnPointerPressed(e);
        Focus();
        var hit = HitTest(e.GetPosition(this));
        if (hit is null)
        {
            return;
        }
        SelectedItem = hit;
        _dragging = hit;
        e.Pointer.Capture(this);
        e.Handled = true;
    }

    protected override void OnPointerMoved(PointerEventArgs e)
    {
        base.OnPointerMoved(e);
        if (_dragging is null)
        {
            Cursor = HitTest(e.GetPosition(this)) is null ? Cursor.Default : new Cursor(StandardCursorType.Hand);
            return;
        }
        var (azimuth, distance) = FromScreen(e.GetPosition(this));
        if (e.KeyModifiers.HasFlag(KeyModifiers.Shift))
        {
            azimuth = Math.Round(azimuth / 15) * 15;
            distance = Math.Max(0.5, Math.Round(distance * 2) / 2);
        }
        else
        {
            azimuth = Math.Round(azimuth);
            distance = Math.Round(distance, 2);
        }
        _dragging.MoveTo(azimuth, Math.Min(distance, Radius));
        e.Handled = true;
    }

    protected override void OnPointerReleased(PointerReleasedEventArgs e)
    {
        base.OnPointerReleased(e);
        if (_dragging is not null)
        {
            _dragging = null;
            e.Pointer.Capture(null);
        }
    }

    protected override void OnPointerWheelChanged(PointerWheelEventArgs e)
    {
        base.OnPointerWheelChanged(e);
        var target = HitTest(e.GetPosition(this)) ?? SelectedItem;
        if (target is not { IsPlaced: true })
        {
            return;
        }
        var step = e.KeyModifiers.HasFlag(KeyModifiers.Shift) ? 1 : 5;
        var elevation = Math.Round(target.Elevation / step) * step + Math.Sign(e.Delta.Y) * step;
        target.MoveTo(target.Azimuth, target.Distance, elevation);
        SelectedItem = target;
        e.Handled = true;
    }

    protected override void OnKeyDown(KeyEventArgs e)
    {
        base.OnKeyDown(e);
        if (SelectedItem is not { IsPlaced: true } item)
        {
            return;
        }
        var fine = e.KeyModifiers.HasFlag(KeyModifiers.Shift);
        var angle = fine ? 1 : 5;
        var dist = fine ? 0.1 : 0.5;
        switch (e.Key)
        {
            case Key.Left:
                item.MoveTo(item.Azimuth + angle, item.Distance);
                break;
            case Key.Right:
                item.MoveTo(item.Azimuth - angle, item.Distance);
                break;
            case Key.Up:
                item.MoveTo(item.Azimuth, item.Distance + dist);
                break;
            case Key.Down:
                item.MoveTo(item.Azimuth, item.Distance - dist);
                break;
            case Key.PageUp:
                item.MoveTo(item.Azimuth, item.Distance, item.Elevation + angle);
                break;
            case Key.PageDown:
                item.MoveTo(item.Azimuth, item.Distance, item.Elevation - angle);
                break;
            default:
                return;
        }
        e.Handled = true;
    }
}
