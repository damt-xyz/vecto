using System.Globalization;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;
using System.Windows.Input;
using System.Windows.Media;
using Vecto.Core;

namespace Vecto.App;

/// <summary>
/// Another colour, or none, for a colour of the drawing or for one area. The drawing follows at once; everything that is
/// tried while the panel is open is one step for Undo.
/// </summary>
public partial class ColorPanel : Popup
{
    Rgba32 _from;
    Vec2? _at;
    double _hue, _strong, _bright;   // each from 0 to 1
    bool _filling;

    /// <summary>What is chosen right now.</summary>
    public event Action<ColorChange>? Tried;
    /// <summary>The user wants the number of the colour.</summary>
    public event Action<string>? CopyWanted;

    public ColorPanel() => InitializeComponent();

    /// <param name="at">The area that was clicked, or null when it is about the colour as such.</param>
    /// <param name="others">The colours the drawing has.</param>
    public void Open(Rgba32 from, Vec2? at, IEnumerable<PaletteSwatch> others)
    {
        (_from, _at) = (from, at);
        _filling = true;
        Where.Visibility = at == null ? Visibility.Collapsed : Visibility.Visible;
        (at == null ? Everywhere : Here).IsChecked = true;
        Others.Children.Clear();
        foreach (var other in others.Where(o => o.Color is { } c && c != from))
        {
            var button = new Button { Style = (Style)FindResource("Swatch"), Background = other.Brush, ToolTip = other.Hex, Margin = new Thickness(0, 0, 5, 5) };
            AutomationProperties.SetName(button, other.Hex);
            button.Click += (_, _) => Choose(other.Color!.Value);
            Others.Children.Add(button);
        }
        Show(from);
        _filling = false;
        IsOpen = true;
        Dispatcher.BeginInvoke(() => { Number.Focus(); Number.SelectAll(); }, System.Windows.Threading.DispatcherPriority.Input);
    }

    internal void Try(Rgba32 from, Rgba32 to)
    {
        (_from, _at) = (from, null);
        Choose(to);
        _chosen = false;
    }

    ColorChange Change(Rgba32? to) => new(_from, to, Here.IsChecked == true ? _at : null);
    Rgba32? _to;
    bool _chosen;

    void Choose(Rgba32? to)
    {
        (_to, _chosen) = (to, true);
        if (to is { } color) Show(color);
        Tried?.Invoke(Change(to));
    }

    /// <summary>Marks a colour in the square, on the rainbow and as a number.</summary>
    void Show(Rgba32 c)
    {
        double r = c.R / 255.0, g = c.G / 255.0, b = c.B / 255.0, high = Math.Max(r, Math.Max(g, b)), span = high - Math.Min(r, Math.Min(g, b));
        // grey has no place on the rainbow: stay where we are
        if (span > 0)
            _hue = ((high == r ? (g - b) / span + 6 : high == g ? (b - r) / span + 2 : (r - g) / span + 4) % 6) / 6;
        (_strong, _bright) = (high > 0 ? span / high : 0, high);
        Place();
        Write(Hex(c));
    }

    /// <summary>Into the number field, without taking it for something typed.</summary>
    void Write(string text)
    {
        bool before = _filling;
        _filling = true;
        Number.Text = text;
        _filling = before;
    }

    void Place()
    {
        Tint.Background = new SolidColorBrush(Of(FromHsv(_hue, 1, 1)));
        Canvas.SetLeft(SquareMark, _strong * SquareWidth);
        Canvas.SetTop(SquareMark, (1 - _bright) * Square.Height);
        Canvas.SetLeft(RainbowMark, _hue * SquareWidth);
        SquareMark.Fill = new SolidColorBrush(Of(FromHsv(_hue, _strong, _bright)));
        RainbowMark.Fill = Tint.Background;
    }

    const double SquareWidth = 276 - 2 * 16 - 2;

    static string Hex(Rgba32 c) => $"#{c.R:x2}{c.G:x2}{c.B:x2}";
    static Color Of(Rgba32 c) => Color.FromRgb(c.R, c.G, c.B);

    internal static Rgba32 FromHsv(double h, double s, double v)
    {
        byte Part(int n)
        {
            double k = (n + h * 6) % 6;
            return (byte)Math.Round(255 * (v - v * s * Math.Max(0, Math.Min(Math.Min(k, 4 - k), 1))));
        }
        return new(Part(5), Part(3), Part(1), 255);
    }

    /// <summary>"#rrggbb", "rrggbb" or "#rgb"; null for anything else, for example while it is being typed.</summary>
    internal static Rgba32? Read(string text)
    {
        text = text.Trim().TrimStart('#');
        if (text.Length == 3) text = string.Concat(text.Select(c => new string(c, 2)));
        return text.Length == 6 && int.TryParse(text, NumberStyles.AllowHexSpecifier, CultureInfo.InvariantCulture, out int n)
            ? new Rgba32((byte)(n >> 16), (byte)(n >> 8), (byte)n, 255) : null;
    }

    void Mix()
    {
        var to = FromHsv(_hue, _strong, _bright);
        Place();
        Write(Hex(to));
        (_to, _chosen) = (to, true);
        Tried?.Invoke(Change(to));
    }

    void OnSquareDown(object sender, MouseButtonEventArgs e)
    {
        Mouse.Capture(Square, CaptureMode.Element);
        OnSquareMove(sender, e);
    }

    void OnSquareMove(object sender, MouseEventArgs e)
    {
        if (!Square.IsMouseCaptured) return;
        var p = e.GetPosition(Square);
        (_strong, _bright) = (Math.Clamp(p.X / SquareWidth, 0, 1), 1 - Math.Clamp(p.Y / Square.Height, 0, 1));
        Mix();
    }

    void OnRainbowDown(object sender, MouseButtonEventArgs e)
    {
        Mouse.Capture(Rainbow, CaptureMode.Element);
        OnRainbowMove(sender, e);
    }

    void OnRainbowMove(object sender, MouseEventArgs e)
    {
        if (!Rainbow.IsMouseCaptured) return;
        // the last step before red again: at 1 it would jump back to the left
        _hue = Math.Clamp(e.GetPosition(Rainbow).X / SquareWidth, 0, 0.999);
        // white, grey and black have no hue to change
        if (_strong < 0.02 || _bright < 0.02) (_strong, _bright) = (1, 1);
        Mix();
    }

    void OnUp(object sender, MouseButtonEventArgs e) => ((UIElement)sender).ReleaseMouseCapture();

    void OnNumber(object sender, TextChangedEventArgs e)
    {
        if (_filling || Read(Number.Text) is not { } to) return;
        int caret = Number.CaretIndex;
        string typed = Number.Text;
        Show(to);
        Write(typed);
        Number.CaretIndex = caret;
        (_to, _chosen) = (to, true);
        Tried?.Invoke(Change(to));
    }

    void OnWhere(object sender, RoutedEventArgs e)
    {
        // chosen a colour first and the reach afterwards
        if (!_filling && _chosen) Tried?.Invoke(Change(_to));
    }

    void OnRemove(object sender, RoutedEventArgs e)
    {
        Choose(null);
        IsOpen = false;
    }

    void OnCopy(object sender, RoutedEventArgs e) => CopyWanted?.Invoke(Number.Text);

    void OnKey(object sender, KeyEventArgs e)
    {
        if (e.Key is not (Key.Escape or Key.Enter) || (e.Key == Key.Enter && Keyboard.FocusedElement is ButtonBase)) return;
        IsOpen = false;
        e.Handled = true;
    }

    /// <summary>Part of <c>Vecto.exe --smoke</c>: numbers in, numbers out.</summary>
    internal static void Smoke()
    {
        var panel = new ColorPanel();
        var tried = new List<ColorChange>();
        panel.Tried += tried.Add;
        foreach (var c in new Rgba32[] { new(255, 0, 0, 255), new(12, 140, 233, 255), new(3, 200, 90, 255), new(250, 250, 249, 255), new(0, 0, 0, 255), new(255, 255, 255, 255), new(90, 90, 90, 255), new(200, 0, 130, 255) })
        {
            panel.Show(c);
            if (FromHsv(panel._hue, panel._strong, panel._bright) != c || Read(panel.Number.Text) != c) throw new InvalidOperationException("color panel: " + Hex(c));
        }
        if (tried.Count > 0) throw new InvalidOperationException("color panel: showing is not choosing");
        panel.Number.Text = "#1a2";
        panel.Number.Text = "#1a2b";
        panel.Number.Text = "1A2B3C";
        panel.Number.Text = "grey";
        if (string.Join(' ', tried.Select(t => Hex(t.To!.Value))) != "#11aa22 #1a2b3c") throw new InvalidOperationException("color panel: typed " + string.Join(' ', tried));
    }

    protected override void OnClosed(EventArgs e)
    {
        base.OnClosed(e);
        _chosen = false;
    }
}
