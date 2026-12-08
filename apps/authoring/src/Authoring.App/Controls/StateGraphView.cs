using System.Globalization;
using Authoring.App.Model;
using Avalonia;
using Avalonia.Controls;
using Avalonia.Data;
using Avalonia.Input;
using Avalonia.Media;

namespace Authoring.App.Controls;

/// <summary>
/// 状態グラフ。状態をノード、遷移を矢印で描き、現在の状態・予約中の遷移を強調する。
/// ノードはドラッグで動かせる（位置の保存は未実装。初期位置は Graphs/*.imgraph）。
/// </summary>
public sealed class StateGraphView : Control
{
    public static readonly StyledProperty<ProjectDocument?> DocumentProperty =
        AvaloniaProperty.Register<StateGraphView, ProjectDocument?>(nameof(Document));

    public static readonly StyledProperty<string?> CurrentStateProperty =
        AvaloniaProperty.Register<StateGraphView, string?>(nameof(CurrentState));

    public static readonly StyledProperty<string?> PendingTransitionProperty =
        AvaloniaProperty.Register<StateGraphView, string?>(nameof(PendingTransition));

    public static readonly StyledProperty<string?> SelectedStateProperty =
        AvaloniaProperty.Register<StateGraphView, string?>(nameof(SelectedState), defaultBindingMode: BindingMode.TwoWay);

    private const double NodeWidth = 168;
    private const double NodeHeight = 60;
    private const string AnyNode = "*";

    private static readonly IBrush Background = new SolidColorBrush(Color.Parse("#16181D"));
    private static readonly IBrush GridDot = new SolidColorBrush(Color.Parse("#2A2E37"));
    private static readonly IBrush NodeFill = new SolidColorBrush(Color.Parse("#262A33"));
    private static readonly IBrush AnyFill = new SolidColorBrush(Color.Parse("#1E2128"));
    private static readonly IBrush CurrentFill = new SolidColorBrush(Color.Parse("#2563EB"));
    private static readonly IBrush Text = new SolidColorBrush(Color.Parse("#E6E8EE"));
    private static readonly IBrush SubText = new SolidColorBrush(Color.Parse("#9AA3B2"));
    private static readonly IBrush EdgeBrush = new SolidColorBrush(Color.Parse("#6B7280"));
    private static readonly IBrush PendingBrush = new SolidColorBrush(Color.Parse("#F59E0B"));
    private static readonly IBrush LabelFill = new SolidColorBrush(Color.Parse("#E016181D"));
    private static readonly IPen NodeBorder = new Pen(new SolidColorBrush(Color.Parse("#3A3F4B")), 1);
    private static readonly IPen SelectedBorder = new Pen(new SolidColorBrush(Color.Parse("#93C5FD")), 2);
    private static readonly IPen PendingBorder = new Pen(PendingBrush, 2, new DashStyle([4, 3], 0));
    private static readonly IPen EdgePen = new Pen(EdgeBrush, 1.5);
    private static readonly IPen PendingEdgePen = new Pen(PendingBrush, 2.5);
    private static readonly Typeface Regular = new(FontFamily.Default);
    private static readonly Typeface Bold = new(FontFamily.Default, weight: FontWeight.SemiBold);

    private readonly Dictionary<string, Point> _moved = [];
    private string? _dragging;
    private Point _dragOffset;
    private Matrix _toScreen = Matrix.Identity;

    static StateGraphView()
    {
        AffectsRender<StateGraphView>(DocumentProperty, CurrentStateProperty, PendingTransitionProperty, SelectedStateProperty);
        DocumentProperty.Changed.AddClassHandler<StateGraphView>((view, _) => view._moved.Clear());
        ClipToBoundsProperty.OverrideDefaultValue<StateGraphView>(true);
        FocusableProperty.OverrideDefaultValue<StateGraphView>(true);
    }

    public ProjectDocument? Document
    {
        get => GetValue(DocumentProperty);
        set => SetValue(DocumentProperty, value);
    }

    public string? CurrentState
    {
        get => GetValue(CurrentStateProperty);
        set => SetValue(CurrentStateProperty, value);
    }

    /// <summary>予約中の遷移の ID。</summary>
    public string? PendingTransition
    {
        get => GetValue(PendingTransitionProperty);
        set => SetValue(PendingTransitionProperty, value);
    }

    public string? SelectedState
    {
        get => GetValue(SelectedStateProperty);
        set => SetValue(SelectedStateProperty, value);
    }

    /// <summary>グラフ座標でのノード中心。</summary>
    private Dictionary<string, Point> Layout(ProjectDocument doc)
    {
        var result = new Dictionary<string, Point>();
        var placed = doc.NodePositions;
        double nextX = placed.Count > 0 ? placed.Values.Max(p => p.X) + 260 : 0;
        double row = 0;
        int column = 0;
        foreach (var state in doc.States)
        {
            if (_moved.TryGetValue(state.Id, out var moved))
            {
                result[state.Id] = moved;
            }
            else if (placed.TryGetValue(state.Id, out var p))
            {
                result[state.Id] = new Point(p.X, p.Y);
            }
            else
            {
                // 位置が無い状態は 4 列で並べる
                result[state.Id] = new Point(nextX + column * 260, row * 150);
                if (++column == 4)
                {
                    column = 0;
                    row++;
                }
            }
        }
        if (doc.Transitions.Any(t => t.FromAny))
        {
            if (_moved.TryGetValue(AnyNode, out var moved))
            {
                result[AnyNode] = moved;
            }
            else if (result.Count > 0)
            {
                var minX = result.Values.Min(p => p.X);
                var minY = result.Values.Min(p => p.Y);
                result[AnyNode] = new Point(minX, minY - 150);
            }
            else
            {
                result[AnyNode] = default;
            }
        }
        return result;
    }

    public override void Render(DrawingContext context)
    {
        var bounds = new Rect(Bounds.Size);
        context.FillRectangle(Background, bounds);
        for (double x = 12; x < bounds.Width; x += 24)
        {
            for (double y = 12; y < bounds.Height; y += 24)
            {
                context.FillRectangle(GridDot, new Rect(x, y, 1.5, 1.5));
            }
        }

        var doc = Document;
        if (doc is null || doc.States.Count == 0)
        {
            return;
        }
        var layout = Layout(doc);

        // 全体が収まるように縮尺と位置を決める
        var minX = layout.Values.Min(p => p.X) - NodeWidth / 2 - 40;
        var maxX = layout.Values.Max(p => p.X) + NodeWidth / 2 + 40;
        var minY = layout.Values.Min(p => p.Y) - NodeHeight / 2 - 50;
        var maxY = layout.Values.Max(p => p.Y) + NodeHeight / 2 + 50;
        // ドラッグ中は縮尺を固定する（動かしたノードに合わせて画面が揺れないように）
        if (_dragging is null)
        {
            var scale = Math.Min(1.4, Math.Min(bounds.Width / (maxX - minX), bounds.Height / (maxY - minY)));
            var offsetX = (bounds.Width - (maxX - minX) * scale) / 2 - minX * scale;
            var offsetY = (bounds.Height - (maxY - minY) * scale) / 2 - minY * scale;
            _toScreen = Matrix.CreateScale(scale, scale) * Matrix.CreateTranslation(offsetX, offsetY);
        }

        using (context.PushTransform(_toScreen))
        {
            var pairs = doc.Transitions
                .Select(t => (t.FromAny ? AnyNode : t.From!, t.To))
                .ToHashSet();
            foreach (var transition in doc.Transitions)
            {
                var from = transition.FromAny ? AnyNode : transition.From!;
                if (!layout.TryGetValue(from, out var a) || !layout.TryGetValue(transition.To, out var b))
                {
                    continue;
                }
                var pending = transition.Id == PendingTransition;
                DrawEdge(context, a, b, pairs.Contains((transition.To, from)), transition, pending);
            }

            if (layout.TryGetValue(AnyNode, out var any))
            {
                var rect = NodeRect(any);
                context.DrawRectangle(AnyFill, new Pen(EdgeBrush, 1, new DashStyle([3, 3], 0)), rect, 10, 10);
                DrawCentered(context, "任意の状態", Bold, 13, Text, new Point(any.X, any.Y - 8));
                DrawCentered(context, "from: \"*\"", Regular, 11, SubText, new Point(any.X, any.Y + 11));
            }

            var pendingTarget = doc.Transitions.FirstOrDefault(t => t.Id == PendingTransition)?.To;
            foreach (var state in doc.States)
            {
                var center = layout[state.Id];
                var rect = NodeRect(center);
                var isCurrent = state.Id == CurrentState;
                var border = state.Id == SelectedState ? SelectedBorder : NodeBorder;
                context.DrawRectangle(isCurrent ? CurrentFill : NodeFill, border, rect, 10, 10);
                if (state.Id == pendingTarget)
                {
                    context.DrawRectangle(null, PendingBorder, rect.Inflate(5), 13, 13);
                }
                if (state.Id == doc.InitialState)
                {
                    // 開始状態: 左から入る短い矢印
                    var tip = new Point(rect.Left, center.Y);
                    var tail = new Point(rect.Left - 34, center.Y);
                    context.DrawEllipse(SubText, null, tail, 4, 4);
                    DrawArrow(context, tail, tip, EdgePen, EdgeBrush);
                }
                DrawCentered(context, state.Id, Bold, 14, Text, new Point(center.X, center.Y - 9));
                var sub = state.Layers.Count > 0
                    ? $"{state.Segment} · {state.Layers.Count} レイヤー"
                    : state.Segment;
                DrawCentered(context, sub, Regular, 11, isCurrent ? Text : SubText, new Point(center.X, center.Y + 11));
            }
        }
    }

    private static Rect NodeRect(Point center) =>
        new(center.X - NodeWidth / 2, center.Y - NodeHeight / 2, NodeWidth, NodeHeight);

    private static void DrawEdge(DrawingContext context, Point a, Point b, bool hasReverse, TransitionDef transition, bool pending)
    {
        var pen = pending ? PendingEdgePen : EdgePen;
        var brush = pending ? PendingBrush : EdgeBrush;
        if (a == b)
        {
            // 自己遷移: ノードの上に小さな輪
            var top = new Point(a.X, a.Y - NodeHeight / 2);
            var geometry = new StreamGeometry();
            using (var g = geometry.Open())
            {
                g.BeginFigure(top + new Vector(-18, 0), false);
                g.CubicBezierTo(top + new Vector(-30, -46), top + new Vector(30, -46), top + new Vector(18, 0));
            }
            context.DrawGeometry(null, pen, geometry);
            DrawLabel(context, transition, top + new Vector(0, -48), pending);
            return;
        }
        var dir = b - a;
        var length = Math.Sqrt(dir.X * dir.X + dir.Y * dir.Y);
        var unit = dir / length;
        var normal = new Vector(-unit.Y, unit.X);
        // 往復の遷移は左右にずらして重ならないようにする
        var shift = hasReverse ? normal * 12 : default;
        var start = ClipToNode(a + shift, unit);
        var end = ClipToNode(b + shift, -unit);
        DrawArrow(context, start, end, pen, brush);
        var mid = new Point((start.X + end.X) / 2, (start.Y + end.Y) / 2) + (hasReverse ? normal * 16 : default);
        DrawLabel(context, transition, mid, pending);
    }

    /// <summary>ノード中心から方向 <paramref name="unit"/> へ進み、ノードの枠と交わる位置。</summary>
    private static Point ClipToNode(Point center, Vector unit)
    {
        var tx = Math.Abs(unit.X) < 1e-9 ? double.PositiveInfinity : (NodeWidth / 2 + 4) / Math.Abs(unit.X);
        var ty = Math.Abs(unit.Y) < 1e-9 ? double.PositiveInfinity : (NodeHeight / 2 + 4) / Math.Abs(unit.Y);
        return center + unit * Math.Min(tx, ty);
    }

    private static void DrawArrow(DrawingContext context, Point from, Point to, IPen pen, IBrush head)
    {
        var dir = to - from;
        var length = Math.Sqrt(dir.X * dir.X + dir.Y * dir.Y);
        if (length < 1)
        {
            return;
        }
        var unit = dir / length;
        var normal = new Vector(-unit.Y, unit.X);
        var baseCenter = to - unit * 10;
        context.DrawLine(pen, from, baseCenter);
        var geometry = new StreamGeometry();
        using (var g = geometry.Open())
        {
            g.BeginFigure(to, true);
            g.LineTo(baseCenter + normal * 5);
            g.LineTo(baseCenter - normal * 5);
            g.EndFigure(true);
        }
        context.DrawGeometry(head, null, geometry);
    }

    private static void DrawLabel(DrawingContext context, TransitionDef transition, Point at, bool pending)
    {
        var text = $"{transition.When.Display} · {transition.Sync}";
        var formatted = Format(text, Regular, 11, pending ? PendingBrush : Text);
        var box = new Rect(at.X - formatted.Width / 2 - 6, at.Y - formatted.Height / 2 - 3, formatted.Width + 12, formatted.Height + 6);
        context.DrawRectangle(LabelFill, pending ? new Pen(PendingBrush, 1) : NodeBorder, box, 4, 4);
        context.DrawText(formatted, new Point(box.X + 6, box.Y + 3));
    }

    private static void DrawCentered(DrawingContext context, string text, Typeface typeface, double size, IBrush brush, Point center)
    {
        var formatted = Format(text, typeface, size, brush);
        formatted.MaxTextWidth = NodeWidth - 12;
        formatted.Trimming = TextTrimming.CharacterEllipsis;
        formatted.MaxLineCount = 1;
        context.DrawText(formatted, new Point(center.X - formatted.Width / 2, center.Y - formatted.Height / 2));
    }

    private static FormattedText Format(string text, Typeface typeface, double size, IBrush brush) =>
        new(text, CultureInfo.CurrentUICulture, FlowDirection.LeftToRight, typeface, size, brush);

    private string? HitTest(Point screen)
    {
        if (Document is not { } doc || !_toScreen.TryInvert(out var toGraph))
        {
            return null;
        }
        var p = screen.Transform(toGraph);
        foreach (var (id, center) in Layout(doc).Reverse())
        {
            if (NodeRect(center).Contains(p))
            {
                return id;
            }
        }
        return null;
    }

    protected override void OnPointerPressed(PointerPressedEventArgs e)
    {
        base.OnPointerPressed(e);
        var position = e.GetPosition(this);
        var hit = HitTest(position);
        if (hit is null || Document is not { } doc || !_toScreen.TryInvert(out var toGraph))
        {
            return;
        }
        if (hit != AnyNode)
        {
            SelectedState = hit;
        }
        _dragging = hit;
        _dragOffset = Layout(doc)[hit] - position.Transform(toGraph);
        e.Pointer.Capture(this);
        e.Handled = true;
    }

    protected override void OnPointerMoved(PointerEventArgs e)
    {
        base.OnPointerMoved(e);
        if (_dragging is null || !_toScreen.TryInvert(out var toGraph))
        {
            return;
        }
        _moved[_dragging] = e.GetPosition(this).Transform(toGraph) + _dragOffset;
        InvalidateVisual();
    }

    protected override void OnPointerReleased(PointerReleasedEventArgs e)
    {
        base.OnPointerReleased(e);
        if (_dragging is not null)
        {
            _dragging = null;
            e.Pointer.Capture(null);
            InvalidateVisual();
        }
    }
}
