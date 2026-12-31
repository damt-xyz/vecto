using System.Windows;
using System.Windows.Input;
using System.Windows.Media;
using System.Windows.Media.Animation;
using System.Windows.Media.Imaging;
using static Vecto.App.Words;

namespace Vecto.App;

public enum ViewMode { Compare, SideBySide, Result, Outlines }

/// <summary>
/// The original and the drawing in one place: behind a divider that can be dragged, side by side, or one of them
/// alone. Both always share zoom and position. The picture and the drawing are kept as they are; moving and zooming
/// only change a transform, so a drawing of thousands of shapes stays smooth.
/// </summary>
public sealed class PictureView : FrameworkElement
{
    const double Grip = 14;
    const double Room = 36;

    // a pane cuts to its part of the window, the layer in it carries zoom and position
    readonly ContainerVisual _left = new(), _right = new();
    readonly DrawingVisual _original = new(), _drawing = new(), _marked = new(), _front = new();
    readonly MatrixTransform _place = new(), _placeRight = new();
    readonly VisualCollection _children;

    BitmapSource? _source;
    Drawing? _picture;
    ViewMode _mode;
    double _zoom = 1, _x, _y;
    (Point At, double Zoom)? _look;
    bool _peek, _marking, _fitted = true;
    Point? _pan;
    bool _splitting, _moved;

    public PictureView()
    {
        ClipToBounds = true;
        Focusable = true;
        FocusVisualStyle = null;
        _original.Transform = _place;
        _drawing.Transform = _placeRight;
        _marked.Transform = _placeRight;
        _left.Children.Add(_original);
        _right.Children.Add(_drawing);
        _right.Children.Add(_marked);
        _children = new VisualCollection(this) { _left, _right, _front };
    }

    /// <summary>Zoom, position or divider changed.</summary>
    public event Action? Changed;
    /// <summary>A click on the drawing, in picture coordinates.</summary>
    public event Action<Point>? Picked;

    public double Zoom => _zoom;
    /// <summary>Where the divider is, from 0 (left) to 1.</summary>
    public double Split
    {
        get => (double)GetValue(SplitProperty);
        set
        {
            BeginAnimation(SplitProperty, null);
            SetValue(SplitProperty, value);
        }
    }

    public static readonly DependencyProperty SplitProperty = DependencyProperty.Register(nameof(Split), typeof(double), typeof(PictureView),
        new PropertyMetadata(0.5, (view, _) => ((PictureView)view).Place(), (_, value) => Math.Clamp((double)value, 0, 1)));

    /// <summary>The user has pulled the divider.</summary>
    public event Action? Pulled;
    /// <summary>The place of the divider, as when the user pulls it there.</summary>
    internal void Pull(double to)
    {
        Split = to;
        Pulled?.Invoke();
    }

    internal bool HasPicture => _picture != null;

    /// <summary>The user has put a hand on it.</summary>
    public event Action? Touched;

    /// <summary>"Original" and "Drawing" in the corners.</summary>
    public bool Labels { get; set; } = true;

    /// <summary>The divider moves by itself, to show that it can be moved.</summary>
    public void Sway(bool forever, bool stop = false)
    {
        double at = Split;
        Split = at;   // ends a movement where it is
        if (stop || !SystemParameters.ClientAreaAnimation) return;
        var way = new DoubleAnimationUsingKeyFrames { FillBehavior = FillBehavior.Stop };
        if (forever) way.RepeatBehavior = RepeatBehavior.Forever;
        double wide = forever ? 0.27 : 0.08, seconds = forever ? 7 : 1.6;
        foreach (var (when, where) in new[] { (0.25, 0.5 - wide), (0.75, 0.5 + wide), (1.0, 0.5) })
            way.KeyFrames.Add(new EasingDoubleKeyFrame(where, TimeSpan.FromSeconds(when * seconds), new SineEase { EasingMode = EasingMode.EaseInOut }));
        BeginAnimation(SplitProperty, way);
    }

    /// <summary>Puts a place of the picture into the middle, this large; also when the window gets its size later.</summary>
    public void LookAt(Point at, double zoom)
    {
        _look = (at, zoom);
        _fitted = false;
        var pane = Pane;
        if (pane.Width < 1) return;
        _zoom = zoom;
        (_x, _y) = (pane.Width / 2 - at.X * zoom, pane.Height / 2 - at.Y * zoom);
        Place();
    }

    public ViewMode Mode
    {
        get => _mode;
        set
        {
            bool refit = _fitted || (_mode == ViewMode.SideBySide) != (value == ViewMode.SideBySide);
            _mode = value;
            if (refit) Fit();
            else Place();
        }
    }

    /// <summary>Shows only the original for as long as it is set.</summary>
    public bool Peek
    {
        get => _peek;
        set { if (_peek != value) { _peek = value; Place(); } }
    }

    public void SetSource(BitmapSource? source)
    {
        _source = source;
        using (var dc = _original.RenderOpen())
            if (source != null) dc.DrawImage(source, new Rect(0, 0, source.PixelWidth, source.PixelHeight));
        SetPicture(null);
        Mark(null);
        _look = null;
        Split = 0.5;
        Fit();
    }

    /// <summary>The result in picture coordinates, or its outlines.</summary>
    public void SetPicture(Drawing? picture)
    {
        _picture = picture;
        using (var dc = _drawing.RenderOpen())
            if (picture != null) dc.DrawDrawing(picture);
        Place();
    }

    /// <summary>Shows a part of the drawing alone, on a faint rest; nothing ends it.</summary>
    public void Mark(Drawing? part)
    {
        using (var dc = _marked.RenderOpen())
            if (part != null) dc.DrawDrawing(part);
        _marking = part != null;
        Place();
    }

    Size Pane => new(_mode == ViewMode.SideBySide && !Alone ? ActualWidth / 2 : ActualWidth, ActualHeight);
    bool Alone => _peek || (_marking && _mode != ViewMode.SideBySide);

    public void Fit()
    {
        _look = null;
        _fitted = true;
        if (_source is not { } s || ActualWidth < 1 || ActualHeight < 1) return;
        var pane = Pane;
        _zoom = Math.Clamp(Math.Min((pane.Width - 2 * Room) / s.PixelWidth, (pane.Height - 2 * Room - 16) / s.PixelHeight), 0.02, 8);
        _x = (pane.Width - s.PixelWidth * _zoom) / 2;
        _y = (pane.Height - s.PixelHeight * _zoom) / 2;
        Place();
    }

    /// <summary>Zooms about a point of the window, or about the middle.</summary>
    public void ZoomBy(double factor, Point? about = null)
    {
        var pane = Pane;
        var p = about ?? new Point(pane.Width / 2, pane.Height / 2);
        if (_mode == ViewMode.SideBySide && p.X > pane.Width) p.X -= pane.Width;
        double to = Math.Clamp(_zoom * factor, 0.02, 64);
        _x = p.X - (p.X - _x) * to / _zoom;
        _y = p.Y - (p.Y - _y) * to / _zoom;
        _zoom = to;
        _fitted = false;
        _look = null;
        Place();
    }

    void Place()
    {
        var pane = Pane;
        bool sides = _mode == ViewMode.SideBySide && !Alone;
        _place.Matrix = new Matrix(_zoom, 0, 0, _zoom, _x, _y);
        _placeRight.Matrix = new Matrix(_zoom, 0, 0, _zoom, sides ? _x + pane.Width : _x, _y);
        double x = Math.Round(Split * ActualWidth), w = Math.Max(0, ActualWidth), h = Math.Max(0, ActualHeight);
        bool left = _peek || (!_marking && _mode is not ViewMode.Result) || sides;
        bool right = !_peek;
        Rect all = new(0, 0, w, h);
        Rect a = sides ? new Rect(0, 0, w / 2, h) : _mode == ViewMode.Compare && !Alone ? new Rect(0, 0, x, h) : all;
        Rect b = sides ? new Rect(w / 2, 0, w / 2, h) : _mode == ViewMode.Compare && !Alone ? new Rect(x, 0, w - x, h) : all;
        _left.Clip = new RectangleGeometry(left ? a : Rect.Empty);
        _right.Clip = new RectangleGeometry(right ? b : Rect.Empty);
        _left.Opacity = _mode == ViewMode.Outlines && !_peek ? 0.13 : 1;
        _drawing.Opacity = _marking ? 0.12 : 1;
        // single pixels when they are large enough to be looked at
        RenderOptions.SetBitmapScalingMode(_original, _zoom >= 2 ? BitmapScalingMode.NearestNeighbor : BitmapScalingMode.HighQuality);
        InvalidateVisual();
        Changed?.Invoke();
    }

    Brush Paint(string key) => (Brush)FindResource(key);

    protected override void OnRender(DrawingContext dc)
    {
        dc.DrawRectangle(Paint("VCanvas"), null, new Rect(RenderSize));
        using var front = _front.RenderOpen();
        if (_source is not { } s) return;
        var pane = Pane;
        bool sides = _mode == ViewMode.SideBySide && !Alone;
        for (int k = 0; k < (sides ? 2 : 1); k++)
        {
            dc.PushClip(new RectangleGeometry(new Rect(k * pane.Width, 0, pane.Width, pane.Height)));
            var sheet = new Rect(_x + k * pane.Width, _y, s.PixelWidth * _zoom, s.PixelHeight * _zoom);
            dc.DrawRectangle(_mode == ViewMode.Outlines || _marking ? Paint("VSurface") : Paint("VChecker"), new Pen(Paint("VBorder"), 1), sheet);
            dc.Pop();
        }
        if (_picture == null && !sides) return;
        if (sides) front.DrawRectangle(Paint("VBorder"), null, new Rect(pane.Width, 0, 1, pane.Height));
        else if (_mode == ViewMode.Compare && !Alone)
        {
            double x = Math.Round(Split * ActualWidth), y = Math.Round(ActualHeight / 2);
            var shade = new SolidColorBrush(Color.FromArgb(70, 0, 0, 0));
            front.DrawRectangle(shade, null, new Rect(x - 2, 0, 4, ActualHeight));
            front.DrawRectangle(Brushes.White, null, new Rect(x - 1, 0, 2, ActualHeight));
            front.DrawEllipse(shade, null, new Point(x, y + 1), 17.5, 17.5);
            front.DrawEllipse(Brushes.White, null, new Point(x, y), 16, 16);
            var pen = new Pen(new SolidColorBrush(Color.FromRgb(0x0F, 0x1F, 0x45)), 1.7) { StartLineCap = PenLineCap.Round, EndLineCap = PenLineCap.Round, LineJoin = PenLineJoin.Round };
            front.DrawGeometry(null, pen, Geometry.Parse(FormattableString.Invariant($"M{x - 4},{y - 4} L{x - 8},{y} L{x - 4},{y + 4} M{x + 4},{y - 4} L{x + 8},{y} L{x + 4},{y + 4}")));
        }
        if ((_marking && !_peek) || !Labels) return;
        if (_peek || _mode is ViewMode.Compare or ViewMode.SideBySide) Label(front, T("view.original"), 14, false);
        if (!_peek) Label(front, T(_mode == ViewMode.Outlines ? "view.outlines" : "view.drawing"), ActualWidth - 14, true);
    }

    void Label(DrawingContext dc, string text, double x, bool right)
    {
        var t = new FormattedText(text, Language.GetSpecificCulture(), Words.Current.RightToLeft ? FlowDirection.RightToLeft : FlowDirection.LeftToRight,
            new Typeface(new FontFamily("Inter, Segoe UI Variable, Segoe UI"), FontStyles.Normal, FontWeights.Normal, FontStretches.Normal),
            12, Brushes.White, VisualTreeHelper.GetDpi(this).PixelsPerDip);
        var box = new Rect(right ? x - t.Width - 22 : x, 14, t.Width + 22, 25);
        dc.DrawRoundedRectangle(new SolidColorBrush(Color.FromArgb(0xD0, 0x0F, 0x1F, 0x45)), null, box, 12.5, 12.5);
        dc.DrawText(t, new Point(box.X + 11 + (Words.Current.RightToLeft ? t.Width : 0), box.Y + (box.Height - t.Height) / 2));
    }

    protected override int VisualChildrenCount => _children.Count;
    protected override Visual GetVisualChild(int index) => _children[index];
    protected override HitTestResult HitTestCore(PointHitTestParameters p) => new PointHitTestResult(this, p.HitPoint);

    protected override void OnRenderSizeChanged(SizeChangedInfo info)
    {
        base.OnRenderSizeChanged(info);
        if (_fitted) Fit();
        else if (_look is { } look) LookAt(look.At, look.Zoom);
        else Place();
    }

    bool OnDivider(Point p) => _mode == ViewMode.Compare && !Alone && _picture != null && Math.Abs(p.X - Split * ActualWidth) <= Grip;

    protected override void OnMouseDown(MouseButtonEventArgs e)
    {
        base.OnMouseDown(e);
        if (_source == null || e.ChangedButton is not (MouseButton.Left or MouseButton.Middle)) return;
        Focus();
        _moved = e.ChangedButton != MouseButton.Left;
        _splitting = e.ChangedButton == MouseButton.Left && OnDivider(e.GetPosition(this));
        _pan = e.GetPosition(this);
        if (_splitting) Split = Split;   // it may be moving by itself
        CaptureMouse();
        e.Handled = true;
        Touched?.Invoke();
    }

    protected override void OnMouseMove(MouseEventArgs e)
    {
        base.OnMouseMove(e);
        var p = e.GetPosition(this);
        Cursor = _splitting || (_pan == null && OnDivider(p)) ? Cursors.SizeWE : _pan != null ? Cursors.SizeAll : _source != null ? Cursors.Hand : null;
        if (_pan is not { } from) return;
        if (_splitting)
        {
            Split = p.X / Math.Max(1, ActualWidth);
            Pulled?.Invoke();
            return;
        }
        // a hand is never quite still while it clicks
        if (!_moved && (p - from).Length < 4) return;
        _moved = true;
        (_x, _y) = (_x + p.X - from.X, _y + p.Y - from.Y);
        _pan = p;
        _fitted = false;
        _look = null;
        Place();
    }

    protected override void OnMouseUp(MouseButtonEventArgs e)
    {
        base.OnMouseUp(e);
        bool click = _pan != null && !_splitting && !_moved;
        ReleaseMouseCapture();
        if (click && InDrawing(e.GetPosition(this)) is { } at) Picked?.Invoke(at);
    }

    protected override void OnLostMouseCapture(MouseEventArgs e)
    {
        base.OnLostMouseCapture(e);
        _pan = null;
        _splitting = false;
    }

    /// <summary>The place in the picture under a point of the window, if the drawing is shown there.</summary>
    internal Point? InDrawing(Point p)
    {
        if (_source == null || _picture == null || !_right.Clip.FillContains(p)) return null;
        var at = _placeRight.Inverse.Transform(p);
        return at.X >= 0 && at.Y >= 0 && at.X < _source.PixelWidth && at.Y < _source.PixelHeight ? at : null;
    }

    protected override void OnMouseWheel(MouseWheelEventArgs e)
    {
        base.OnMouseWheel(e);
        if (_source == null) return;
        ZoomBy(Math.Pow(1.0016, e.Delta), e.GetPosition(this));
        e.Handled = true;
    }

    /// <summary>Part of <c>Vecto.exe --smoke</c>: what each view shows where.</summary>
    internal static void Smoke()
    {
        // the original is red, the drawing blue
        var px = Enumerable.Repeat(new byte[] { 0, 0, 255, 255 }, 100 * 100).SelectMany(p => p).ToArray();
        var source = BitmapSource.Create(100, 100, 96, 96, PixelFormats.Bgra32, null, px, 400);
        var view = new PictureView();
        view.Resources.MergedDictionaries.Add(new ResourceDictionary { Source = new Uri("pack://application:,,,/Themes/Dark.xaml") });
        view.Measure(new Size(400, 300));
        view.Arrange(new Rect(0, 0, 400, 300));
        view.SetSource(source);
        view.SetPicture(new GeometryDrawing(Brushes.Blue, null, new RectangleGeometry(new Rect(0, 0, 100, 100))));
        string At(params (int X, int Y)[] points)
        {
            view.UpdateLayout();
            var shot = new RenderTargetBitmap(400, 300, 96, 96, PixelFormats.Pbgra32);
            shot.Render(view);
            return string.Concat(points.Select(p =>
            {
                var b = new byte[4];
                shot.CopyPixels(new Int32Rect(p.X, p.Y, 1, 1), b, 4, 0);
                return b[2] > 200 && b[0] < 60 ? 'r' : b[0] > 200 && b[2] < 60 ? 'b' : '-';
            }));
        }
        (int, int) near = (130, 80), far = (270, 80), beside = (330, 80);
        string Hits(params (int X, int Y)[] points) => string.Concat(points.Select(p => view.InDrawing(new Point(p.X, p.Y)) is { } at ? $"{at.X:0},{at.Y:0};" : "no;"));
        var seen = new List<string> { At(near, far, beside) };
        var hits = new List<string> { Hits((130, 80), (200, 150), (330, 80)) };   // beside the divider, on the middle, off the picture
        view.Split = 0.9;
        seen.Add(At(near, far, beside));
        view.Mode = ViewMode.Result;
        seen.Add(At(near, far, beside));
        view.Peek = true;
        seen.Add(At(near, far, beside));
        view.Peek = false;
        view.Mode = ViewMode.SideBySide;
        seen.Add(At((100, 150), (300, 150)));
        hits.Add(Hits((100, 150), (300, 150)));
        view.Mode = ViewMode.Compare;
        view.Split = 0.5;
        view.ZoomBy(3);
        seen.Add(At(near, far, beside));
        if (string.Join(' ', hits) != "no;50,50;no; no;50,50;") throw new InvalidOperationException("picture view, clicks: " + string.Join(' ', hits));
        if (string.Join(' ', seen) != "rb- rr- bb- rr- rb rbb") throw new InvalidOperationException("picture view: " + string.Join(' ', seen));
    }
}
