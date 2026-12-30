using System.Windows;
using System.Windows.Controls;
using System.Windows.Media;
using System.Windows.Media.Animation;
using static Vecto.App.Words;

namespace Vecto.App;

/// <summary>
/// A walk through the real window, not pictures of it. Every step points at a part of the window and asks for one thing to
/// try there; everything else is shaded and out of reach for the moment. What the steps are is up to the window
/// (<c>MainWindow.Tour.cs</c>).
/// </summary>
public partial class Tour : UserControl
{
    /// <param name="Name">Its texts are <c>tour.name</c>, <c>tour.name.body</c> and <c>tour.name.do</c>.</param>
    /// <param name="Target">The part of the window that gets the ring.</param>
    internal sealed record Step(string Name, FrameworkElement Target)
    {
        /// <summary>Another part that stays bright and usable: the picture, to see what a setting does.</summary>
        public FrameworkElement? Also { get; init; }
        /// <summary>Steps without a sense for this picture are left out.</summary>
        public Func<bool> When { get; init; } = () => true;
        public Action Enter { get; init; } = () => { };
        /// <summary>"Next" without having tried it: the tour does it for the user.</summary>
        public Action Skip { get; init; } = () => { };
        /// <summary>Another panel is open beside the target: the card makes room for it.</summary>
        public Func<bool> Aside { get; init; } = () => false;
        /// <summary>Goes on by itself as soon as it is done.</summary>
        public bool Moves { get; init; }
        public bool Last { get; init; }
    }

    IReadOnlyList<Step> _steps = [];
    int _at = -1;
    bool _done, _entering;

    /// <summary>The tour is over; the argument says whether it went to its end.</summary>
    internal event Action<bool>? Ended;

    public Tour()
    {
        InitializeComponent();
        Visibility = Visibility.Collapsed;
        LayoutUpdated += (_, _) => Follow();
    }

    public bool IsOpen => Visibility == Visibility.Visible;
    internal Step? Current => _at >= 0 && _at < _steps.Count ? _steps[_at] : null;

    internal void Open(IReadOnlyList<Step> steps)
    {
        _steps = steps;
        _at = -1;
        _seen = [];
        Visibility = Visibility.Visible;
        Go(1);
    }

    void Go(int by)
    {
        int to = _at + by;
        while (to >= 0 && to < _steps.Count && !_steps[to].When()) to += by;
        if (to < 0) return;
        if (to >= _steps.Count)
        {
            Close(true);
            return;
        }
        _at = to;
        _done = false;
        _entering = true;
        try
        {
            _steps[to].Enter();
        }
        finally
        {
            _entering = false;
        }
        Speak();
        _jump = false;
        // the step before may have added a button above it, which has no place yet
        Window.GetWindow(this)?.UpdateLayout();
        var target = _steps[to].Target;
        target.BringIntoView(new Rect(0, -12, target.ActualWidth, target.ActualHeight + 24));
        Follow();
        if (Motion) Card.BeginAnimation(OpacityProperty, new DoubleAnimation(0, 1, TimeSpan.FromSeconds(0.25)));
        Dispatcher.BeginInvoke(() => Next.Focus(), System.Windows.Threading.DispatcherPriority.Input);
    }

    /// <summary>The texts of this step, also after the language was changed.</summary>
    public void Speak()
    {
        if (Current is not { } step) return;
        Heading.Text = T("tour." + step.Name);
        Body.Text = T($"tour.{step.Name}.body");
        Todo.Visibility = step.Last ? Visibility.Collapsed : Visibility.Visible;
        if (!step.Last) TodoText.Text = T($"tour.{step.Name}.do");
        var shown = _steps.Where(s => !s.Last && (s.When() || s == step)).ToList();
        int number = step.Last ? shown.Count : shown.IndexOf(step) + 1;
        Place.Text = step.Last ? "" : T("tour.step", number, shown.Count);
        Progress.ScaleX = (step.Last ? shown.Count : number - (_done ? 0 : 1)) / (double)shown.Count;
        Back.Visibility = number > 1 && !step.Last ? Visibility.Visible : Visibility.Collapsed;
        End.SetResourceReference(ContentProperty, step.Last ? "T.tour.stay" : "T.tour.end");
        Next.Content = T(step.Last ? "tour.start" : "tour.next");
        bool ready = _done || step.Last;
        Next.SetResourceReference(StyleProperty, ready ? "AccentButton" : typeof(Button));
        Tick.Visibility = _done ? Visibility.Visible : Visibility.Hidden;
        if (_done) Circle.SetResourceReference(System.Windows.Shapes.Shape.FillProperty, "VAccent");
        else Circle.Fill = Brushes.Transparent;
    }

    /// <summary>The user has done something; when it is what this step asks for, it gets its tick.</summary>
    internal void Did(string name)
    {
        if (!IsOpen || _entering || _done || Current is not { } step || step.Name != name) return;
        _done = true;
        if (step.Moves) Go(1);
        else Speak();
    }

    public void Close(bool finished = false)
    {
        if (!IsOpen) return;
        Visibility = Visibility.Collapsed;
        _at = -1;
        Ended?.Invoke(finished);
    }

    void OnNext(object sender, RoutedEventArgs e)
    {
        if (Current is not { } step) return;
        if (!_done) step.Skip();
        // such a step goes on by itself when what was skipped has happened
        if (!step.Moves || _done) Go(1);
    }

    void OnBack(object sender, RoutedEventArgs e) => Go(-1);
    void OnEnd(object sender, RoutedEventArgs e) => Close();

    /// <summary>A click beside it: the ring shows where to look.</summary>
    void OnShade(object sender, System.Windows.Input.MouseButtonEventArgs e)
    {
        if (Motion) Ring.BeginAnimation(OpacityProperty, new DoubleAnimation(0.2, 1, TimeSpan.FromSeconds(0.45)) { EasingFunction = new CubicEase() });
        e.Handled = true;
    }

    static bool Motion => SystemParameters.ClientAreaAnimation;

    // where everything is; the window can change its size, and the list of settings can scroll

    Rect[] _seen = [];
    bool _jump;
    readonly RectangleGeometry _hole = new(Rect.Empty, 14, 14);

    internal Rect Hole { get; private set; }
    internal Rect CardPlace => new(Canvas.GetLeft(Card), Canvas.GetTop(Card), Card.ActualWidth, Card.ActualHeight);

    /// <summary>The visible part of an element, in the coordinates of the tour.</summary>
    Rect Where(FrameworkElement part, double room)
    {
        if (!part.IsVisible || part.ActualWidth == 0) return Rect.Empty;
        var place = part.TransformToVisual(Whole).TransformBounds(new Rect(part.RenderSize));
        place.Inflate(room, room);
        for (DependencyObject? up = VisualTreeHelper.GetParent(part); up != null && up != Whole; up = VisualTreeHelper.GetParent(up))
            if (up is ScrollContentPresenter frame)
            {
                var seen = frame.TransformToVisual(Whole).TransformBounds(new Rect(frame.RenderSize));
                seen.Inflate(room, 0);
                place.Intersect(seen);
            }
        place.Intersect(new Rect(3, 3, Math.Max(0, Whole.ActualWidth - 6), Math.Max(0, Whole.ActualHeight - 6)));
        return place;
    }

    internal void Follow()
    {
        if (!IsOpen || Current is not { } step || Whole.ActualWidth == 0) return;
        var hole = Where(step.Target, step.Target is PictureView ? 0 : 10);
        var also = step.Also == null ? Rect.Empty : Where(step.Also, 0);
        bool aside = step.Aside();
        Rect[] now = [hole, also, new Rect(Whole.RenderSize), new Rect(Card.RenderSize), aside ? new Rect(1, 1, 1, 1) : Rect.Empty];
        if (now.SequenceEqual(_seen)) return;
        bool glide = Motion && !_jump && _seen.Length > 0 && !_hole.Rect.IsEmpty && !hole.IsEmpty && now[2] == _seen[2];
        bool moved = _seen.Length == 0 || now[0] != _seen[0];
        _seen = now;
        Hole = hole;
        if (moved)
        {
            _hole.BeginAnimation(RectangleGeometry.RectProperty, null);
            var from = _hole.Rect;
            _hole.Rect = hole;
            // for the first moments of a step; afterwards it stays with the part it belongs to
            if (glide) _hole.BeginAnimation(RectangleGeometry.RectProperty, new RectAnimation(from, hole, TimeSpan.FromSeconds(0.3)) { EasingFunction = new CubicEase(), FillBehavior = FillBehavior.Stop });
            _jump = true;
        }
        var shade = new GeometryGroup { FillRule = FillRule.EvenOdd };
        shade.Children.Add(new RectangleGeometry(new Rect(Whole.RenderSize)));
        if (!also.IsEmpty) shade.Children.Add(new RectangleGeometry(also));
        shade.Children.Add(_hole);
        Shade.Data = shade;
        Ring.Visibility = hole.IsEmpty ? Visibility.Collapsed : Visibility.Visible;
        if (!hole.IsEmpty)
        {
            (Ring.Width, Ring.Height) = (hole.Width, hole.Height);
            Canvas.SetLeft(Ring, hole.X);
            Canvas.SetTop(Ring, hole.Y);
        }
        PutCard(aside ? also : hole, aside || step.Target is PictureView);
    }

    /// <summary>Beside the part it talks about, wherever there is room; over a picture that fills the window it is at the lower edge.</summary>
    void PutCard(Rect at, bool over)
    {
        const double gap = 16;
        double width = Whole.ActualWidth, height = Whole.ActualHeight, w = Card.ActualWidth, h = Card.ActualHeight;
        if (at.IsEmpty) at = new Rect(width / 2, height / 2, 0, 0);
        double x, y;
        if (over) (x, y) = (at.X + 24, at.Bottom - h - 24);
        else if (at.X - gap - w >= 8 && at.Right > width * 0.85) (x, y) = (at.X - gap - w, at.Y + (at.Height - h) / 2);
        else if (at.Bottom + gap + h <= height - 8) (x, y) = (at.X + (at.Width - w) / 2, at.Bottom + gap);
        else if (at.Y - gap - h >= 8) (x, y) = (at.X + (at.Width - w) / 2, at.Y - gap - h);
        else (x, y) = (at.Right + gap, at.Y + (at.Height - h) / 2);
        Canvas.SetLeft(Card, Math.Clamp(x, 8, Math.Max(8, width - w - 8)));
        Canvas.SetTop(Card, Math.Clamp(y, 8, Math.Max(8, height - h - 8)));
    }
}
