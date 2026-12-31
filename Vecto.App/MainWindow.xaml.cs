using System.IO;
using System.Runtime.InteropServices;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Media.Animation;
using System.Windows.Media.Imaging;
using System.Windows.Shapes;
using System.Windows.Threading;
using Microsoft.Win32;
using Vecto.Core;
using static Vecto.App.Words;
using Path = System.IO.Path;

namespace Vecto.App;

public partial class MainWindow : Window
{
    public MainViewModel ViewModel { get; } = new();
    readonly AppSettings _settings;
    // a quick trace needs no progress bar, and a colour the mouse only crosses no marking
    readonly DispatcherTimer _slow = new() { Interval = TimeSpan.FromMilliseconds(250) };
    readonly DispatcherTimer _pointed = new() { Interval = TimeSpan.FromMilliseconds(90) };
    readonly DispatcherTimer _outlines = new() { Interval = TimeSpan.FromMilliseconds(60) };
    int _swatch;

    public MainWindow() : this(AppSettings.Load())
    {
    }

    internal MainWindow(AppSettings settings)
    {
        _settings = settings;
        Look.Use(_settings.Light);
        Words.Use(_settings.Language);
        InitializeComponent();
        Words.Dress(this);
        DataContext = ViewModel;
        Width = _settings.WindowWidth;
        Height = _settings.WindowHeight;
        if (_settings.WindowMaximized) WindowState = WindowState.Maximized;
        ViewModel.AutoColors = _settings.AutoColors;
        ViewModel.ColorCount = _settings.ColorCount;
        ViewModel.StyleIndex = _settings.StyleIndex;
        ViewModel.DetailIndex = _settings.DetailIndex;
        ViewModel.NoBackground = _settings.NoBackground;
        ViewModel.Trim = _settings.Trim;
        ViewModel.Size = (_settings.Unit, _settings.Length, _settings.ByHeight);
        ViewModel.ClosedChoice = _settings.Closed;
        ViewModel.Said += Say;
        Offers.Said += Say;
        ViewModel.PropertyChanged += (_, e) =>
        {
            if (e.PropertyName == nameof(MainViewModel.SourceBitmap)) View.SetSource(ViewModel.SourceBitmap);
            else if (e.PropertyName == nameof(MainViewModel.HasResult))
            {
                ShowDrawing();
                ShowLeft();
            }
            else if (e.PropertyName == nameof(MainViewModel.Work)) ShowWork();
            else if (e.PropertyName == nameof(MainViewModel.Finished)) ShowPixels();
        };
        View.Changed += () =>
        {
            Percent.Content = $"{View.Zoom * 100:0}%";
            // lines and points of the outlines have a size on the screen, not in the picture, and so do the lines under the shapes
            bool stale = View.Mode == ViewMode.Outlines ? _drawnFor != View.Zoom : ViewModel.HasSeams && _drawnFor / View.Zoom is < 0.7 or > 1.4;
            if (ViewModel.HasResult && stale) _outlines.Start();
        };
        _slow.Tick += (_, _) => { _slow.Stop(); Busy.Visibility = Visibility.Visible; };
        _outlines.Tick += (_, _) => { _outlines.Stop(); ShowDrawing(); };
        _pointed.Tick += (_, _) => { _pointed.Stop(); View.Mark(ViewModel.Draw(_swatch)); };
        View.Picked += OnPicked;
        Many.UnlimitedWanted += () => Offers.Open(_limit!);
        Colors.Tried += ViewModel.Try;
        Colors.Closed += (_, _) => ViewModel.Keep();
        Colors.CopyWanted += number =>
        {
            if (Copy(number)) Say(T("color.copied", number));
        };
        Welcome.Closed += tour =>
        {
            _settings.ShowWelcome = false;
            if (tour) StartTour();
        };
        Welcome.LanguageWanted += Tongues.Open;
        Welcome.LookWanted += UseLook;
        Tongues.Chosen += tag => Words.Use(_settings.Language = tag);
        Words.Changed += Speak;
        Closed += (_, _) => Words.Changed -= Speak;
        PrepareTour();
        Speak();
        Closing += (_, _) =>
        {
            _settings.AutoColors = ViewModel.AutoColors;
            _settings.ColorCount = (int)ViewModel.ColorCount;
            _settings.StyleIndex = ViewModel.StyleIndex;
            _settings.DetailIndex = ViewModel.DetailIndex;
            _settings.NoBackground = ViewModel.NoBackground;
            _settings.Trim = ViewModel.Trim;
            _settings.Closed = ViewModel.ClosedChoice;
            (_settings.Unit, _settings.Length, _settings.ByHeight) = ViewModel.Size;
            _settings.WindowMaximized = WindowState == WindowState.Maximized;
            if (WindowState == WindowState.Normal)
            {
                _settings.WindowWidth = ActualWidth;
                _settings.WindowHeight = ActualHeight;
            }
            _settings.Save();
        };
    }

    protected override void OnSourceInitialized(EventArgs e)
    {
        base.OnSourceInitialized(e);
        Look.Frame(this);
        // here and not earlier: a shop needs the window its own ones belong to
        if (_settings.Temporary || Shop.Open(this) is not { } shop) return;
        _limit = new DailyLimit(shop, Path.Combine(AppSettings.Folder, "today.json"));
        _limit.Changed += () => Dispatcher.BeginInvoke(ShowLeft);
        Activated += (_, _) => ShowLeft();   // the day may have changed
        _ = _limit.Ask();
    }

    DailyLimit? _limit;

    void ShowLeft()
    {
        if (_limit is not { Applies: true })
        {
            Today.Visibility = Visibility.Collapsed;
            Offers.Close();
            return;
        }
        Today.Visibility = Visibility.Visible;
        LeftToday.Text = _limit.Left > 0 ? T("limit.left", _limit.Left, DailyLimit.Free) : T(_limit.Allows(ViewModel.Picture) ? "limit.still" : "limit.none");
        LeftToday.ToolTip = T("limit.tip", DailyLimit.Free);
    }

    /// <summary>The texts that are put together here; the others change by themselves with the language.</summary>
    void Speak()
    {
        Export.Content = T("export.do", Format);
        ViewModel.Speak();
        ShowLeft();
        ShowPixels();
        View.InvalidateVisual();
        Welcome.Speak();
        Guide.Speak();
    }

    void OnLanguage(object sender, RoutedEventArgs e) => Tongues.Open(Tongue, System.Windows.Controls.Primitives.PlacementMode.Bottom);

    /// <summary>May this picture leave Vecto? If not, says what would help.</summary>
    bool MayExport(string? picture)
    {
        if (_limit == null || _limit.Allows(picture)) return true;
        Offers.Open(_limit);
        return false;
    }

    void OnUnlimited(object sender, RoutedEventArgs e) => Offers.Open(_limit!);

    double _drawnFor;

    void ShowDrawing()
    {
        _drawnFor = View.Zoom;
        View.SetPicture(View.Mode == ViewMode.Outlines ? ViewModel.DrawOutlines(View.Zoom) : ViewModel.Draw(View.Zoom));
    }

    void ShowWork()
    {
        if (ViewModel.Work == null)
        {
            _slow.Stop();
            Busy.Visibility = Visibility.Collapsed;
        }
        else if (Busy.Visibility != Visibility.Visible && !_slow.IsEnabled) _slow.Start();
    }

    /// <summary>A short message over the lower edge; long ones stay longer.</summary>
    void Say(string text)
    {
        ToastText.Text = text;
        double seconds = Math.Clamp(1.6 + text.Length * 0.045, 2.5, 9);
        var show = new DoubleAnimationUsingKeyFrames();
        show.KeyFrames.Add(new LinearDoubleKeyFrame(1, TimeSpan.FromSeconds(0.12)));
        show.KeyFrames.Add(new LinearDoubleKeyFrame(1, TimeSpan.FromSeconds(seconds)));
        show.KeyFrames.Add(new LinearDoubleKeyFrame(0, TimeSpan.FromSeconds(seconds + 0.3)));
        Toast.BeginAnimation(OpacityProperty, show);
    }

    void OnTheme(object sender, RoutedEventArgs e) => UseLook(!Look.IsLight);

    void UseLook(bool light)
    {
        _settings.Light = light;
        Look.Use(light);
        View.InvalidateVisual();
        Welcome.Speak();
    }

    void OnMode(object sender, RoutedEventArgs e)
    {
        if (!IsInitialized) return;
        var mode = (ViewMode)Modes.Children.IndexOf((UIElement)sender);
        bool other = (mode == ViewMode.Outlines) != (View.Mode == ViewMode.Outlines);
        View.Mode = mode;
        if (other) ShowDrawing();
    }

    string Format => (string)Formats.Children.OfType<RadioButton>().First(b => b.IsChecked == true).Content;

    void OnFormat(object sender, RoutedEventArgs e)
    {
        if (Export == null) return;
        Export.Content = T("export.do", Format);
        NoLines.Visibility = Format is "SVG" or "PDF" or "EPS" ? Visibility.Visible : Visibility.Collapsed;
        ShowPixels();
    }

    /// <summary>A PNG with a real size: how many pixels that makes.</summary>
    void ShowPixels()
    {
        bool shown = Format == "PNG" && ViewModel.Finished?.Size is { Unit: not LengthUnit.Pixel };
        Pixels.Visibility = shown ? Visibility.Visible : Visibility.Collapsed;
        if (!shown) return;
        var (width, height, dpi) = Sizing.Picture(ViewModel.Finished!);
        Pixels.Text = T("size.dots", width.ToString("N0"), height.ToString("N0"), dpi.ToString("0"));
    }

    void OnSizeFocus(object sender, KeyboardFocusChangedEventArgs e) => ((TextBox)sender).SelectAll();

    /// <summary>The first click into a box selects its number, so that typing replaces it.</summary>
    void OnSizeClick(object sender, MouseButtonEventArgs e)
    {
        var box = (TextBox)sender;
        if (box.IsKeyboardFocusWithin) return;
        box.Focus();
        e.Handled = true;
    }

    void OnSizeDone(object sender, KeyboardFocusChangedEventArgs e) => ViewModel.TidySize();

    void OnExample(object sender, RoutedEventArgs e)
    {
        ViewModel.Files = [];
        ViewModel.LoadExample(Path.GetFileNameWithoutExtension((string)((Button)sender).Tag));
    }

    void OnUseLines(object sender, RoutedEventArgs e) => ViewModel.StyleIndex = (int)ImageStyle.LineArt;

    void OnSwatch(object sender, RoutedEventArgs e)
    {
        var button = (Button)sender;
        Colors.PlacementTarget = button;
        Colors.Placement = System.Windows.Controls.Primitives.PlacementMode.Left;
        Colors.HorizontalOffset = -6;
        Colors.Open(((PaletteSwatch)button.DataContext).Average, null, ViewModel.Swatches);
        _pointed.Stop();
        View.Mark(null);
    }

    void OnPicked(Point at)
    {
        if (ViewModel.Document is not { } doc) return;
        var here = new Vec2(at.X, at.Y);
        var (region, stroke) = Recolor.Find(doc, here);
        if ((region?.PaletteIndex ?? stroke?.PaletteIndex) is not { } index) return;   // nothing there: transparent
        Colors.PlacementTarget = View;
        Colors.Placement = System.Windows.Controls.Primitives.PlacementMode.MousePoint;
        Colors.HorizontalOffset = 10;
        Colors.Open(doc.Palette[index].Color, here, ViewModel.Swatches);
    }

    void OnUndo(object sender, RoutedEventArgs e) => ViewModel.Undo();
    void OnOriginalColors(object sender, RoutedEventArgs e) => ViewModel.OriginalColors();

    void OnSwatchEnter(object sender, MouseEventArgs e)
    {
        _swatch = ((PaletteSwatch)((Button)sender).DataContext).Index;
        _pointed.Stop();
        _pointed.Start();
    }

    void OnSwatchLeave(object sender, MouseEventArgs e)
    {
        _pointed.Stop();
        View.Mark(null);
    }

    /// <summary>To the front, out of the taskbar if need be, as large as it was before.</summary>
    public void ComeForward()
    {
        if (WindowState == WindowState.Minimized) SystemCommands.RestoreWindow(this);
        Activate();
    }

    /// <summary>On the very first start; not over a picture the user has just opened.</summary>
    public void GreetIfNew()
    {
        if (_settings.ShowWelcome == true) Welcome.Open();
    }

    void OnHelp(object sender, RoutedEventArgs e) => Welcome.Open();

    /// <summary>What was dropped or chosen together: one picture, or several to go through.</summary>
    void Open(string[] paths)
    {
        var files = PictureFiles.Among(paths);
        if (files.Count == 0 && paths.Length > 0 && Directory.Exists(paths[0])) Say(T("why.empty"));
        else if (paths.Length > 0)
        {
            ViewModel.Files = files;   // one alone is not kept there
            if (files.Count > 1) Show(files[0]);
            else Load(files.Count == 1 ? files[0] : paths[0]);
        }
    }

    /// <summary>Another one of several pictures.</summary>
    void Step(int by)
    {
        if (!ViewModel.HasMany || Many.IsOpen) return;
        int count = ViewModel.Files.Count, from = _at;
        Show(ViewModel.Files[(from + by + count) % count]);
    }

    int _at;

    void Show(string file)
    {
        _at = ViewModel.Files.ToList().IndexOf(file);
        Load(file);
    }

    void OnPrevious(object sender, RoutedEventArgs e) => Step(-1);
    void OnNext(object sender, RoutedEventArgs e) => Step(1);

    async void OnExportAll(object sender, RoutedEventArgs e)
    {
        if (_limit is { Applies: true, Left: 0 })
        {
            Offers.Open(_limit);
            return;
        }
        ViewModel.TidySize();
        var dlg = new OpenFolderDialog { Title = T("many.where") };
        if (dlg.ShowDialog(this) == true) await Many.Run(ViewModel.Files, dlg.FolderName, Format, ViewModel.Recipe(), ViewModel.Closed, _limit);
    }

    /// <summary>A picture that Windows handed over.</summary>
    public void TryLoad(string path) => Open([path]);

    void Load(string path)
    {
        Welcome.Close();
        Offers.Close();
        if (PdfImport.IsPdf(path))
        {
            _ = ViewModel.LoadPdf(path);   // reports its own failures
            return;
        }
        Take(() => ViewModel.LoadFile(path), path);
    }

    /// <summary>Opens a picture, or says why not; the one before it stays.</summary>
    void Take(Action open, string? name)
    {
        try
        {
            open();
        }
        catch (Exception ex)
        {
            Say(PictureFiles.WhyNot(ex, name));
        }
    }

    void OnOpen(object sender, RoutedEventArgs e)
    {
        var dlg = new OpenFileDialog { Filter = $"{T("app.pictures")}|{PictureFiles.Pattern}|{T("app.files")}|*.*", Multiselect = true };
        if (dlg.ShowDialog(this) == true) Open(dlg.FileNames);
    }

    void OnPaste(object sender, RoutedEventArgs e)
    {
        Welcome.Close();
        BitmapSource? bmp = null;
        try
        {
            var data = Clipboard.GetDataObject();
            // files copied in a folder
            if (data?.GetData(DataFormats.FileDrop) is string[] { Length: > 0 } files)
            {
                Open(files);
                return;
            }
            bmp = data == null ? null : PictureFiles.Copied(data);
            if (bmp == null && !Clipboard.ContainsImage())
            {
                Say(T("why.nopicture"));
                return;
            }
            if (bmp == null && Clipboard.GetImage() is { } img) bmp = BitmapFrame.Create(img);
        }
        catch (Exception ex) when (ex is COMException or ExternalException)
        {
            Say(T("why.busy"));
            return;
        }
        if (bmp == null)
        {
            Say(T("why.clipboard"));
            return;
        }
        ViewModel.Files = [];
        Take(() => ViewModel.LoadPastedBitmap(bmp), null);
    }

    bool _saving;

    async void OnExport(object sender, RoutedEventArgs e)
    {
        // taken before the dialog: a load can finish while it is open
        ViewModel.TidySize();
        if (_saving || ViewModel.Finished is not { } doc) return;
        bool closed = ViewModel.Closed;
        var picture = ViewModel.Picture;
        if (!MayExport(picture)) return;
        string format = Format, extension = "." + format.ToLowerInvariant();
        var dlg = new SaveFileDialog { Filter = $"{format}|*{extension}", FileName = Path.ChangeExtension(ViewModel.SuggestedName, extension) };
        if (dlg.ShowDialog(this) != true) return;
        _saving = true;
        Export.Content = T("export.saving");   // a large PNG takes a moment
        try
        {
            await Task.Run(() => PictureFiles.Save(doc, format, dlg.FileName, closed));
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException)
        {
            Say(T("export.failed"));
            return;
        }
        finally
        {
            _saving = false;
            Export.Content = T("export.do", Format);
        }
        _limit?.Count(picture);
        var (width, height, _) = Sizing.Picture(doc);
        var name = Path.GetFileName(dlg.FileName);
        Say(format == "PNG" ? T("export.saved.png", name, width.ToString("N0"), height.ToString("N0")) : T("export.saved", name));
    }

    bool Copy(string text) => Copy(new DataObject(DataFormats.UnicodeText, text));

    bool Copy(DataObject data)
    {
        try
        {
            Clipboard.SetDataObject(data, copy: true);
            return true;
        }
        catch (Exception ex) when (ex is COMException or ExternalException)
        {
            Say(T("why.busy"));
            return false;
        }
    }

    void OnCopySvg(object sender, RoutedEventArgs e)
    {
        if (!ViewModel.HasResult || !MayExport(ViewModel.Picture) || !Copy(AsGraphic(ViewModel.BuildSvg()))) return;
        _limit?.Count(ViewModel.Picture);
        Say(T("export.copied"));
    }

    /// <summary>
    /// The drawing as other programs take it. Design programs read the SVG as text; Word, PowerPoint and Excel would show that
    /// text, and paste a graphic only from the format named after it.
    /// </summary>
    internal static DataObject AsGraphic(string svg)
    {
        var data = new DataObject(DataFormats.UnicodeText, svg);
        data.SetData("image/svg+xml", new MemoryStream(System.Text.Encoding.UTF8.GetBytes(svg)), autoConvert: false);
        return data;
    }

    // the export button can also be dragged: into a folder, a mail or another program

    Point? _pressed;

    void OnExportDown(object sender, MouseButtonEventArgs e) => _pressed = e.GetPosition(this);

    void OnExportMove(object sender, MouseEventArgs e)
    {
        if (e.LeftButton != MouseButtonState.Pressed || _pressed is not { } from) return;
        var way = e.GetPosition(this) - from;
        if (Math.Abs(way.X) < 2 * SystemParameters.MinimumHorizontalDragDistance && Math.Abs(way.Y) < 2 * SystemParameters.MinimumVerticalDragDistance) return;
        _pressed = null;
        ViewModel.TidySize();
        if (_saving || ViewModel.Finished is not { } doc) return;
        Export.ReleaseMouseCapture();   // the button must not take this for a click
        var picture = ViewModel.Picture;
        if (!MayExport(picture)) return;
        try
        {
            var data = new DataObject();
            data.SetFileDropList([PictureFiles.ForDragging(doc, Format, ViewModel.SuggestedName, ViewModel.Closed)]);
            if (DragDrop.DoDragDrop(Export, data, DragDropEffects.Copy) != DragDropEffects.None) _limit?.Count(picture);
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException or COMException)
        {
            Say(T("export.failed"));
        }
    }

    void OnZoomIn(object sender, RoutedEventArgs e) => View.ZoomBy(1.5);
    void OnZoomOut(object sender, RoutedEventArgs e) => View.ZoomBy(1 / 1.5);
    void OnZoomFit(object sender, RoutedEventArgs e) => View.Fit();

    void OnDragOver(object sender, DragEventArgs e)
    {
        bool file = e.Data.GetDataPresent(DataFormats.FileDrop) || PromisedFile.In(e.Data);
        e.Effects = file ? DragDropEffects.Copy : DragDropEffects.None;
        e.Handled = true;
        Invite(file);
    }

    void OnDragLeave(object sender, DragEventArgs e) => Invite(false);

    void Invite(bool yes)
    {
        DropArea.SetResourceReference(Shape.StrokeProperty, yes ? "VAccent" : "VBorder");
        DropArea.SetResourceReference(Shape.FillProperty, yes ? "VAccentSoft" : "VSurface");
    }

    void OnDrop(object sender, DragEventArgs e)
    {
        Invite(false);
        if (Many.IsOpen) return;
        if (e.Data.GetData(DataFormats.FileDrop) is string[] files) Open(files);
        else if (PromisedFile.Take(e.Data) is { } promised)
        {
            Welcome.Close();
            Offers.Close();
            Take(() =>
            {
                var picture = PictureFiles.Bitmap(promised.Content);
                ViewModel.Files = [];
                ViewModel.LoadBitmap(picture, promised.Name);
            }, promised.Name);
        }
        else Say(T("why.browser"));
    }

    void OnKeyDown(object sender, KeyEventArgs e)
    {
        if (Offers.IsOpen)
        {
            if (e.Key == Key.Escape) Offers.Close();
            return;
        }
        if (e.Key == Key.F1 || (e.Key == Key.Escape && Welcome.IsOpen))
        {
            if (e.Key == Key.F1 && !Guide.IsOpen) Welcome.Open();
            else Welcome.Close();
            e.Handled = true;
            return;
        }
        if (Guide.IsOpen && e.Key == Key.Escape && !Colors.IsOpen)
        {
            Guide.Close();
            e.Handled = true;
            return;
        }
        if (Many.IsOpen)
        {
            if (e.Key == Key.Escape) Many.OnEnd(null, null);
            return;
        }
        if (Colors.IsOpen) return;
        if (Keyboard.FocusedElement is TextBox)
        {
            // digits, Ctrl + V and Ctrl + Z belong to the box
            if (e.Key == Key.Enter) ViewModel.TidySize();
            if (Keyboard.Modifiers != ModifierKeys.Control || e.Key is not (Key.S or Key.O)) return;
        }
        if (Keyboard.Modifiers == ModifierKeys.None && ViewModel.HasImage && !Welcome.IsOpen) e.Handled = OnPlainKey(e.Key);
        if (Keyboard.Modifiers != ModifierKeys.Control) return;
        switch (e.Key)
        {
            case Key.O:
                OnOpen(sender, e);
                e.Handled = true;
                break;
            case Key.V:
                OnPaste(sender, e);
                e.Handled = true;
                break;
            case Key.Z:
                ViewModel.Undo();
                e.Handled = true;
                break;
            case Key.S:
                OnExport(sender, e);
                e.Handled = true;
                break;
        }
    }

    bool OnPlainKey(Key key)
    {
        switch (key)
        {
            case >= Key.D1 and <= Key.D4: Press(key - Key.D1); return true;
            case >= Key.NumPad1 and <= Key.NumPad4: Press(key - Key.NumPad1); return true;
            case Key.D0 or Key.NumPad0: View.Fit(); return true;
            case Key.PageUp or Key.PageDown when ViewModel.HasMany: Step(key == Key.PageUp ? -1 : 1); return true;
            case Key.Add or Key.OemPlus: View.ZoomBy(1.5); return true;
            case Key.Subtract or Key.OemMinus: View.ZoomBy(1 / 1.5); return true;
            case Key.Left or Key.Right when View.IsKeyboardFocused && View.Mode == ViewMode.Compare:
                View.Split += key == Key.Left ? -0.02 : 0.02;
                Guide.Did("compare");
                return true;
            // on a button the space bar presses it
            case Key.Space when Keyboard.FocusedElement is not Control { Focusable: true } or Window:
                View.Peek = true;
                return true;
            default: return false;
        }

        void Press(int mode) => this.Press(Modes, mode);
    }

    void OnKeyUp(object sender, KeyEventArgs e)
    {
        if (e.Key == Key.Space) View.Peek = false;
    }
}
