using System.Windows;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;
using System.Windows.Media;
using System.Windows.Media.Imaging;
using Vecto.Core;

namespace Vecto.App;

/// <summary>
/// The first thing a new user sees, and later behind the question mark: what Vecto does, shown by Vecto itself, the
/// language, light or dark, and the way into the tour (<see cref="Tour"/>).
/// </summary>
public partial class WelcomePanel : UserControl
{
    /// <summary>The user wants the tour, or not.</summary>
    public event Action<bool>? Closed;
    public event Action<UIElement, PlacementMode>? LanguageWanted;
    /// <summary>Light, or dark.</summary>
    public event Action<bool>? LookWanted;

    public WelcomePanel()
    {
        InitializeComponent();
        Visibility = Visibility.Collapsed;
        Frame.SizeChanged += (_, _) => Frame.Clip = new RectangleGeometry(new Rect(0, 0, Frame.ActualWidth, Frame.ActualHeight + 20), 15, 15);
        Demo.Touched += Rest;
    }

    public bool IsOpen => Visibility == Visibility.Visible;

    public void Open()
    {
        Visibility = Visibility.Visible;
        Speak();
        Show();
        Dispatcher.BeginInvoke(() => Go.Focus(), System.Windows.Threading.DispatcherPriority.Input);
    }

    /// <summary>What does not change by itself with the language and the look.</summary>
    public void Speak()
    {
        TongueName.Text = Words.Current.Name;
        _speaking = true;
        (Look.IsLight ? Light : Dark).IsChecked = true;
        _speaking = false;
        Demo.InvalidateVisual();
    }

    public void Close(bool tour = false)
    {
        if (!IsOpen) return;
        Visibility = Visibility.Collapsed;
        Rest();
        Closed?.Invoke(tour);
    }

    /// <summary>A corner of the logo among the examples, so close that its pixels show: as it is, and as Vecto draws it.</summary>
    async void Show()
    {
        var picture = BitmapFrame.Create(new Uri("pack://application:,,,/Examples/logo.png"), BitmapCreateOptions.None, BitmapCacheOption.OnLoad);
        var raster = ImageInterop.ToRaster(picture);
        Demo.SetSource(picture);
        Demo.LookAt(new Point(628, 176), 8);
        try
        {
            var drawing = await Task.Run(() => Tracer.Trace(raster, new TraceOptions()).Document);
            Demo.SetPicture(VectorRendering.ToDrawing(drawing, null, Seams.Of(drawing), Demo.Zoom));
            Demo.LookAt(new Point(628, 176), 8);
            if (IsOpen) Demo.Sway(forever: true);
        }
        catch (Exception e) when (e is InvalidOperationException or InsufficientMemoryException)
        {
            // then the picture alone has to do
        }
    }

    void Rest() => Demo.Sway(forever: false, stop: true);

    void OnGo(object sender, RoutedEventArgs e) => Close(tour: true);
    void OnSkip(object sender, RoutedEventArgs e) => Close();
    void OnLanguage(object sender, RoutedEventArgs e) => LanguageWanted?.Invoke(Tongue, PlacementMode.Top);
    bool _speaking;

    void OnLook(object sender, RoutedEventArgs e)
    {
        if (!_speaking) LookWanted?.Invoke(ReferenceEquals(sender, Light));
    }
}
