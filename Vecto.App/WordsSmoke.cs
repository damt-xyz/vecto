using System.Globalization;
using System.IO;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;
using System.Windows.Media;
using System.Windows.Media.Imaging;
using System.Windows.Threading;

namespace Vecto.App;

/// <summary>
/// Part of <c>Vecto.exe --smoke</c>: the real window, off the screen, walked through by the tour in every language. No text may
/// be cut off, and the card of the tour may not cover what it talks about. With a folder in the environment variable
/// VECTO_PICTURES, every step is also saved there as a picture, to look at.
/// </summary>
internal static class WordsSmoke
{
    static readonly string? Pictures = Environment.GetEnvironmentVariable("VECTO_PICTURES");

    internal static void Run(string[]? only = null)
    {
        if (only == null) Matching();
        var trouble = new List<string>();
        var window = new MainWindow(new AppSettings { Temporary = true, Light = false, Language = "en" })
        {
            Left = -20000, Top = 0, Width = 1280, Height = 800, WindowStartupLocation = WindowStartupLocation.Manual, ShowInTaskbar = false, ShowActivated = false,
        };
        window.Show();
        try
        {
            foreach (var language in Words.All.Where(l => only == null || only.Contains(l.Tag)))
            {
                Words.Use(language.Tag);
                Look.Use(language.Tag is "ar" or "de" or "ja");
                Walk(window, language, trouble);
            }
        }
        finally
        {
            window.Close();
            Words.Use("en");
        }
        if (trouble.Count > 0) throw new InvalidOperationException($"words, {trouble.Count}:\n" + string.Join("\n", trouble));
    }

    static void Matching()
    {
        string For(string culture) => Words.For(CultureInfo.GetCultureInfo(culture)).Tag;
        string[] asked = ["en-GB", "de-AT", "pt-BR", "pt-PT", "zh-CN", "zh-TW", "sr-Cyrl-RS", "sr-Latn-ME", "bs-Latn-BA", "hr-HR", "ar-EG", "es-419", "fi-FI"];
        var got = string.Join(' ', asked.Select(For));
        Require(got == "en de pt pt zh en sr sr hr hr ar es en", "the language of Windows: " + got);
        Words.Use("sl");
        string Shapes(params int[] n) => string.Join(", ", n.Select(i => Words.Count("facts.shapes", i)));
        var counted = Shapes(1, 2, 3, 5, 101, 102);
        Require(counted.Split(", ").Select(s => s.Split(' ')[^1]).Distinct().Count() == 4, "four forms in Slovenian: " + counted);
        Words.Use("en");
        Require(Shapes(1, 2) == "1 shape, 2 shapes", Shapes(1, 2));
    }

    static void Walk(MainWindow window, Language language, List<string> trouble)
    {
        var vm = window.ViewModel;
        void Show(string step)
        {
            Settle(window);
            foreach (var cut in Cut(window)) trouble.Add($"{language.Tag} {step}: cut off: {cut}");
            Save(window, $"{language.Tag}-{step}");
        }

        window.Welcome.Open();
        ExportSmoke.PumpUntil(() => window.Welcome.Demo.HasPicture, "the welcome card has its drawing");
        Show("0-hello");
        window.Welcome.Close(tour: true);
        Require(window.Guide.IsOpen && !vm.HasImage, "the tour starts at the start page");
        var before = (vm.StyleIndex, vm.DetailIndex, vm.NoBackground, vm.Size);
        var names = new List<string>();
        for (int i = 1; window.Guide.Current is { } step; i++)
        {
            Settle(window);
            names.Add(step.Name);
            Show($"{i}-{step.Name}");
            var (hole, card, all) = (window.Guide.Hole, window.Guide.CardPlace, new Rect(window.Guide.RenderSize));
            if (hole.IsEmpty) trouble.Add($"{language.Tag} {step.Name}: nothing is shown");
            if (!all.Contains(card)) trouble.Add($"{language.Tag} {step.Name}: the card {card} leaves the window {all}");
            var both = Rect.Intersect(hole, card);
            if (step.Target is not PictureView && !both.IsEmpty && both.Width * both.Height > 0) trouble.Add($"{language.Tag} {step.Name}: the card {card} covers {hole}");
            if (step.Last) break;
            if (step.Name == "export") Small(window, language, trouble);
            Try(window, step.Name);
            // choosing a picture goes on by itself, everything else waits for the user
            if (step.Moves) ExportSmoke.PumpUntil(() => window.Guide.Current != step, "the tour goes on by itself");
            else
            {
                Require(window.Guide.Tick.Visibility == Visibility.Visible, "the tour has noticed: " + step.Name);
                window.Guide.Next.RaiseEvent(new RoutedEventArgs(ButtonBase.ClickEvent));
            }
        }
        Require(string.Join(' ', names) == "pick compare views kind colors ground size export done", "all steps: " + string.Join(' ', names));
        window.Guide.Close();
        Require(!window.Guide.IsOpen && before == (vm.StyleIndex, vm.DetailIndex, vm.NoBackground, vm.Size) && !vm.CanUndo, "everything is as it was before the tour");
        vm.Unload();
        Require(!vm.HasImage && window.Title == "Vecto", "back at the start page: " + window.Title);
        Show("start");
        if (Pictures != null) Portraits(window, language);
    }

    /// <summary>The smallest window there can be: nothing in the bar at the top lies over something else.</summary>
    static void Small(MainWindow window, Language language, List<string> trouble)
    {
        var (width, height) = (window.Width, window.Height);
        (window.Width, window.Height) = (window.MinWidth, window.MinHeight);
        Settle(window);
        Rect At(FrameworkElement part) => part.TransformToVisual((Visual)window.Content).TransformBounds(new Rect(part.RenderSize));
        double left = At(window.ModesPart).Left - At(window.Openers).Right, right = At(window.Others).Left - At(window.ModesPart).Right;
        if (left < 6 || right < 6) trouble.Add($"{language.Tag} smallest window: {left:0} and {right:0} left between the parts of the bar");
        var (hole, card) = (window.Guide.Hole, window.Guide.CardPlace);
        if (!new Rect(window.Guide.RenderSize).Contains(card) || Rect.Intersect(hole, card) is { IsEmpty: false, Width: > 0, Height: > 0 }) trouble.Add($"{language.Tag} smallest window: the card {card} beside {hole}");
        foreach (var cut in Cut(window)) trouble.Add($"{language.Tag} smallest window: cut off: {cut}");
        Save(window, language.Tag + "-small");
        (window.Width, window.Height) = (width, height);
        Settle(window);
    }

    /// <summary>The window as it is used, light and dark, twice as large as on the screen: for the Store and the website.</summary>
    static void Portraits(MainWindow window, Language language)
    {
        bool light = Look.IsLight;
        window.ViewModel.LoadExample("sunset");
        Settle(window);
        window.View.Split = 0.42;
        foreach (bool each in new[] { true, false })
        {
            Look.Use(each);
            window.View.InvalidateVisual();
            Settle(window);
            Save(window, $"{language.Tag}-app-{(each ? "light" : "dark")}", 2);
        }
        Look.Use(light);
        window.ViewModel.Unload();
        Settle(window);
    }

    static void Try(MainWindow window, string step)
    {
        var vm = window.ViewModel;
        switch (step)
        {
            case "pick": vm.LoadExample("logo"); break;
            case "compare": window.View.Pull(0.4); break;
            case "views": window.Press(window.Modes, 3); break;
            case "kind": vm.StyleIndex = 3; break;
            case "colors": window.TryColor(); break;
            case "ground": vm.NoBackground = true; break;
            case "size": vm.WidthText = "100"; break;
            case "export": window.Press(window.Formats, 2); break;
        }
    }

    /// <summary>Lets the window do what it still has to do: tracing, layout, short movements.</summary>
    static void Settle(MainWindow window)
    {
        ExportSmoke.PumpUntil(() => window.ViewModel.Work == null, "the drawing is there");
        window.Dispatcher.Invoke(() => { }, DispatcherPriority.ContextIdle);
        window.UpdateLayout();
    }

    /// <summary>Texts that do not fit where they are.</summary>
    static IEnumerable<string> Cut(MainWindow window)
    {
        var root = (FrameworkElement)window.Content;
        foreach (var text in Below(root).OfType<TextBlock>().Where(t => t.IsVisible && t.Text.Length > 0))
        {
            var size = new Size(text.ActualWidth, text.ActualHeight);
            if (text.TextTrimming != TextTrimming.None || size.Width == 0) continue;
            for (var up = (Visual?)text; up != null && up != root; up = (Visual?)VisualTreeHelper.GetParent(up))
            {
                if (up is ScrollContentPresenter) break;   // can be scrolled into view
                if (up is not UIElement element || LayoutInformation.GetLayoutClip((FrameworkElement)element) is not { } clip) continue;
                var place = up == text ? new Rect(text.DesiredSize.Width > size.Width ? text.DesiredSize : size) : text.TransformToAncestor(up).TransformBounds(new Rect(size));
                var frame = clip.Bounds;
                frame.Inflate(0.6, 0.6);
                if (!frame.Contains(place))
                {
                    yield return $"\"{text.Text}\" ({place.Width:0} in {clip.Bounds.Width:0})";
                    break;
                }
            }
        }
    }

    static IEnumerable<DependencyObject> Below(DependencyObject up)
    {
        for (int i = 0; i < VisualTreeHelper.GetChildrenCount(up); i++)
        {
            var child = VisualTreeHelper.GetChild(up, i);
            yield return child;
            foreach (var further in Below(child)) yield return further;
        }
    }

    static void Save(MainWindow window, string name, int scale = 1)
    {
        if (Pictures == null) return;
        // short movements have come to rest
        var until = DateTime.UtcNow.AddSeconds(0.45);
        ExportSmoke.PumpUntil(() => DateTime.UtcNow > until, "a moment has passed");
        var root = (FrameworkElement)window.Content;
        var shot = new RenderTargetBitmap((int)root.ActualWidth * scale, (int)root.ActualHeight * scale, 96 * scale, 96 * scale, PixelFormats.Pbgra32);
        shot.Render(root);
        // the picture is taken inside the window, before Windows turns it around for a language that is read from the right
        BitmapSource seen = Words.Current.RightToLeft ? new TransformedBitmap(shot, new ScaleTransform(-1, 1)) : shot;
        var png = new PngBitmapEncoder();
        png.Frames.Add(BitmapFrame.Create(seen));
        Directory.CreateDirectory(Pictures);
        using var file = File.Create(Path.Combine(Pictures, name + ".png"));
        png.Save(file);
    }

    static void Require(bool condition, string message)
    {
        if (!condition) throw new InvalidOperationException("Words smoke: " + message);
    }
}
