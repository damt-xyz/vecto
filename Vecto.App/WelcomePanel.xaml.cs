using System.Windows;
using System.Windows.Controls;
using System.Windows.Media;
using System.Windows.Media.Imaging;
using System.Windows.Shapes;

namespace Vecto.App;

/// <summary>Three short pages for the very first start, and later behind Help.</summary>
public partial class WelcomePanel : UserControl
{
    int _page;

    /// <summary>The user has read or skipped it; the argument says whether it may come back at the next start.</summary>
    public event Action<bool>? Closed;

    public WelcomePanel()
    {
        InitializeComponent();
        Pixels.Source = PixelDisc(11);
        Visibility = Visibility.Collapsed;
    }

    public bool IsOpen => Visibility == Visibility.Visible;

    /// <param name="again">Called by the user: then it has been seen, and the question is not asked again.</param>
    public void Open(bool again)
    {
        Never.Visibility = again ? Visibility.Collapsed : Visibility.Visible;
        Visibility = Visibility.Visible;
        Show(0);
    }

    public void Close()
    {
        if (!IsOpen) return;
        Visibility = Visibility.Collapsed;
        Closed?.Invoke(Never.Visibility == Visibility.Visible && Never.IsChecked != true);
    }

    internal void Show(int page)
    {
        _page = page;
        for (int i = 0; i < Pages.Children.Count; i++)
            Pages.Children[i].Visibility = i == page ? Visibility.Visible : Visibility.Hidden;
        for (int i = 0; i < Dots.Children.Count; i++)
            ((Shape)Dots.Children[i]).SetResourceReference(Shape.FillProperty, i == page ? "VAccent" : "VSurfacePress");
        bool last = page == Pages.Children.Count - 1;
        Next.Content = last ? "Start" : "Next";
        Back.Visibility = page == 0 ? Visibility.Collapsed : Visibility.Visible;
        Skip.Visibility = last ? Visibility.Collapsed : Visibility.Visible;
        Dispatcher.BeginInvoke(() => Next.Focus(), System.Windows.Threading.DispatcherPriority.Input);
    }

    void OnNext(object sender, RoutedEventArgs e)
    {
        if (_page == Pages.Children.Count - 1) Close();
        else Show(_page + 1);
    }

    void OnBack(object sender, RoutedEventArgs e) => Show(_page - 1);
    void OnSkip(object sender, RoutedEventArgs e) => Close();

    /// <summary>Part of <c>Vecto.exe --smoke</c>: through all pages and out, with the user's choice kept.</summary>
    internal static void Smoke()
    {
        var panel = new WelcomePanel();
        var kept = new List<bool>();
        panel.Closed += kept.Add;
        panel.Open(again: false);
        for (int i = 0; i < panel.Pages.Children.Count; i++) panel.OnNext(panel, new RoutedEventArgs());
        panel.Open(again: false);
        panel.Never.IsChecked = false;
        panel.OnSkip(panel, new RoutedEventArgs());
        panel.Open(again: true);   // from Help: nothing to ask
        panel.Close();
        panel.Close();
        if (panel.IsOpen || !kept.SequenceEqual([false, true, false])) throw new InvalidOperationException("welcome: " + string.Join(",", kept));
    }

    /// <summary>A disc of n by n visible pixels with softened edges, as a small picture has it.</summary>
    static BitmapSource PixelDisc(int n)
    {
        var px = new byte[n * n * 4];
        for (int i = 0; i < n * n; i++)
        {
            int hit = 0;
            for (int k = 0; k < 64; k++)
            {
                double x = i % n + (k % 8 + .5) / 8 - n / 2.0, y = i / n + (k / 8 + .5) / 8 - n / 2.0;
                if (x * x + y * y < n * n / 4.0) hit++;
            }
            (px[i * 4], px[i * 4 + 1], px[i * 4 + 2], px[i * 4 + 3]) = (0xE9, 0x8C, 0x0C, (byte)(hit * 255 / 64));
        }
        var bitmap = BitmapSource.Create(n, n, 96, 96, PixelFormats.Bgra32, null, px, n * 4);
        bitmap.Freeze();
        return bitmap;
    }
}
