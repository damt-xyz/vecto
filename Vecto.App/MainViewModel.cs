using System.ComponentModel;
using System.IO;
using System.Runtime.CompilerServices;
using System.Security.Cryptography;
using System.Windows.Media;
using System.Windows.Media.Imaging;
using System.Windows.Threading;
using Vecto.Core;

namespace Vecto.App;

public sealed class PaletteSwatch
{
    public required Brush Brush { get; init; }
    public required string Tooltip { get; init; }
    /// <summary>Its place in the drawing's palette.</summary>
    public required int Index { get; init; }
    /// <summary>What a click copies.</summary>
    public required string Hex { get; init; }
}

public sealed class MainViewModel : INotifyPropertyChanged
{
    RasterImage? _raster;
    TraceResult? _result;
    CancellationTokenSource? _cts;
    readonly DispatcherTimer _debounce;
    string? _sourcePath;
    string? _name;
    string? _sourceNote;   // extra tip for the loaded source (PDF page count)

    public MainViewModel()
    {
        _debounce = new DispatcherTimer { Interval = TimeSpan.FromMilliseconds(250) };
        _debounce.Tick += (_, _) =>
        {
            _debounce.Stop();
            StartTrace();
        };
    }

    public event PropertyChangedEventHandler? PropertyChanged;
    public event Action? FitRequested;

    void Raise([CallerMemberName] string? name = null) =>
        PropertyChanged?.Invoke(this, new PropertyChangedEventArgs(name));

    BitmapSource? _sourceBitmap;
    public BitmapSource? SourceBitmap
    {
        get => _sourceBitmap;
        private set { _sourceBitmap = value; Raise(); Raise(nameof(HasImage)); }
    }

    public bool HasImage => _sourceBitmap != null;
    public bool HasResult => _result != null;

    /// <summary>Something to tell the user once: what was saved, or what went wrong.</summary>
    public event Action<string>? Said;
    public void Say(string text) => Said?.Invoke(text);

    static readonly Dictionary<string, string> Stages = new()
    {
        ["palette"] = "Finding the colors", ["segmentation"] = "Finding the shapes", ["centerline"] = "Finding the lines",
        ["boundaries"] = "Drawing the outlines", ["curves"] = "Smoothing the curves", ["emit"] = "Finishing",
    };

    string? _work;
    /// <summary>What is being done right now, or null.</summary>
    public string? Work
    {
        get => _work;
        private set { _work = value; Raise(); }
    }

    double _done;
    public double Done
    {
        get => _done;
        private set { _done = value; Raise(); }
    }

    string _facts = "";
    /// <summary>What the drawing consists of, in one line.</summary>
    public string Facts
    {
        get => _facts;
        private set { _facts = value; Raise(); }
    }

    string _tip = "";
    /// <summary>What would make this picture come out better, or nothing.</summary>
    public string Tip
    {
        get => _tip;
        private set { _tip = value; Raise(); }
    }

    bool _offersLines;
    /// <summary>The picture is a line drawing, but another kind is chosen.</summary>
    public bool OffersLines
    {
        get => _offersLines;
        private set { _offersLines = value; Raise(); }
    }

    List<PaletteSwatch> _swatches = new();
    public List<PaletteSwatch> Swatches
    {
        get => _swatches;
        private set { _swatches = value; Raise(); }
    }

    bool _autoColors = true;
    public bool AutoColors
    {
        get => _autoColors;
        set { _autoColors = value; Raise(); Raise(nameof(ManualColors)); Retrace(); }
    }
    public bool ManualColors => !_autoColors;

    double _colorCount = 12;
    public double ColorCount
    {
        get => _colorCount;
        set
        {
            var v = Math.Round(value);
            if (v == _colorCount) return;
            _colorCount = v;
            Raise();
            Raise(nameof(ColorCountText));
            Retrace();
        }
    }
    public string ColorCountText => ((int)_colorCount).ToString();

    int _styleIndex;   // matches ImageStyle enum order: Auto, Crisp, Blended, Photo, LineArt
    public int StyleIndex
    {
        get => _styleIndex;
        set { _styleIndex = value; Raise(); Retrace(); }
    }

    int _detailIndex = 1;   // matches DetailLevel enum order: Low, Medium, High
    public int DetailIndex
    {
        get => _detailIndex;
        set { _detailIndex = value; Raise(); Retrace(); }
    }

    public string SuggestedName => Path.GetFileNameWithoutExtension(_sourcePath ?? "vecto") + ".svg";

    public VectorDocument? Document => _result?.Document;

    string? _picture;
    bool _example;
    /// <summary>What tells this picture from others, whatever its file is called. Null for the ones that come with Vecto.</summary>
    public string? Picture =>
        _example || _raster == null ? null : _picture ??= $"{_raster.Width}x{_raster.Height}-{Convert.ToHexString(SHA256.HashData(_raster.Pixels), 0, 16)}";

    public string WindowTitle => _name == null ? "Vecto" : $"{_name} — Vecto";

    public void LoadPastedBitmap(BitmapSource bmp) => LoadBitmap(bmp, null);

    /// <summary>One of the pictures that come with Vecto.</summary>
    public void LoadExample(string name)
    {
        LoadBitmap(BitmapFrame.Create(new Uri($"pack://application:,,,/Examples/{name}.png"), BitmapCreateOptions.None, BitmapCacheOption.OnLoad), name + ".png");
        _example = true;
    }

    public void LoadFile(string path)
    {
        var bmp = new BitmapImage();
        bmp.BeginInit();
        bmp.CacheOption = BitmapCacheOption.OnLoad;
        bmp.UriSource = new Uri(Path.GetFullPath(path));
        bmp.EndInit();
        bmp.Freeze();
        LoadBitmap(bmp, path);
    }

    /// <summary>
    /// Rasterizes a PDF's first page (600 DPI, no image smoothing — same flags as the CLI) on a
    /// background thread and traces it like any image. Failures (unreadable, no pages, over the
    /// pixel cap) land in the status line and leave the previously loaded image untouched.
    /// </summary>
    public async Task LoadPdf(string path)
    {
        Work = "Opening the PDF";
        Done = 0;
        int load = ++_loads;
        try
        {
            var page = await Task.Run(() => PdfImport.LoadFirstPage(path));
            // a page takes a while to render: whatever was opened in the meantime wins
            if (load != _loads) return;
            // display-only conversion: the pipeline consumes the rasterized page
            // directly, never round-tripped through WPF pixel formats
            AdoptLoaded(page.Image, ImageInterop.ToBitmapSource(page.Image), path);
            _sourceNote = page.PageCount > 1 ? $"This is page 1 of {page.PageCount}. The command line can take other pages." : null;
        }
        catch (Exception ex)
        {
            if (load != _loads) return;
            Work = null;
            Say("Could not open the PDF: " + ex.Message);
        }
    }

    /// <summary>Counts what the user opened, to tell a late arrival from the latest.</summary>
    int _loads;

    public void LoadBitmap(BitmapSource bmp, string? path = null)
    {
        // convert first: if this throws, the previous image, file name and trace result stay untouched
        var raster = ImageInterop.ToRaster(bmp);
        if (bmp.CanFreeze) bmp.Freeze();
        AdoptLoaded(raster, bmp, path);
    }

    /// <summary>Shared adopt path; the pipeline always consumes the raster directly.</summary>
    void AdoptLoaded(RasterImage raster, BitmapSource display, string? path)
    {
        _loads++;
        _sourcePath = path;
        _name = path == null ? "Pasted picture" : Path.GetFileName(path);
        _sourceNote = null;
        _raster = raster;
        _picture = null;
        _example = false;
        ClearResult();
        SourceBitmap = display;
        Raise(nameof(WindowTitle));
        FitRequested?.Invoke();
        Retrace(immediate: true);
    }

    /// <summary>
    /// A drawing belongs to the image it was traced from. Dropping it as soon as another image is
    /// adopted keeps it from being exported under the new name, also when the new trace fails.
    /// </summary>
    void ClearResult()
    {
        _result = null;
        Raise(nameof(HasResult));
        Swatches = new();
        Facts = "";
        Tip = "";
        OffersLines = false;
    }

    public void Retrace(bool immediate = false)
    {
        if (_raster == null) return;
        _debounce.Stop();
        if (immediate) StartTrace();
        else _debounce.Start();
    }

    TraceOptions BuildOptions() => new()
    {
        PaletteMode = _autoColors ? PaletteMode.Auto : PaletteMode.FixedCount,
        ColorCount = (int)_colorCount,
        Style = (ImageStyle)_styleIndex,
        Detail = (DetailLevel)_detailIndex,
    };

    async void StartTrace()
    {
        if (_raster == null) return;
        _cts?.Cancel();
        var cts = new CancellationTokenSource();
        _cts = cts;
        var raster = _raster;
        var options = BuildOptions();
        Work = Stages["palette"];
        Done = 0;
        var ui = SynchronizationContext.Current;
        void Report(string stage, double done) => ui?.Post(_ =>
        {
            if (cts != _cts || cts.IsCancellationRequested) return;
            Work = Stages.GetValueOrDefault(stage, Work ?? "");
            Done = done;
        }, null);
        try
        {
            var result = await Task.Run(() => Tracer.Trace(raster, options, cts.Token, Report));
            var hint = await Task.Run(() => ImageHints.Analyze(raster));
            if (cts.IsCancellationRequested) return;
            _result = result;
            Work = null;
            Raise(nameof(HasResult));
            Swatches = result.Document.Palette.Select((p, i) => new PaletteSwatch
            {
                Index = i,
                Hex = Hex(p.Color),
                Brush = VectorRendering.ToSwatchBrush(p),
                Tooltip = (p.Gradient is { } g ? $"Gradient {Hex(g.Stops[0].Color)} → {Hex(g.Stops[^1].Color)}" : Hex(p.Color)) + $" — {p.PixelCount:N0} px",
            }).ToList();
            var d = result.Diagnostics;
            static string Count(int n, string one, string many) => $"{n:N0} {(n == 1 ? one : many)}";
            Facts = $"{Count(d.RegionCount + d.StrokeCount, "shape", "shapes")}, {Count(d.NodeCount, "point", "points")}, {d.TotalMs / 1000.0:0.0} s";
            OffersLines = hint.Hint == ImageHint.LineDrawing && options.Style != ImageStyle.LineArt;
            Tip = string.Join("\n", new[] { HintText(hint, d.GradientCount > 0, options), _sourceNote }.Where(t => !string.IsNullOrEmpty(t)));
        }
        catch (OperationCanceledException)
        {
        }
        catch (Exception ex)
        {
            if (cts.IsCancellationRequested) return;   // a newer trace owns the status line
            Work = null;
            Say(ex.Message);
        }
    }

    static string Hex(Rgba32 c) => $"#{c.R:x2}{c.G:x2}{c.B:x2}";

    static string HintText(ImageHints.Result h, bool hasGradients, TraceOptions o) => h.Hint switch
    {
        ImageHint.LineDrawing when o.Style != ImageStyle.LineArt => "This looks like a line drawing. As one, every line becomes a real line that you can select and measure.",
        ImageHint.SmallPicture => $"This picture is small ({h.ContentWidth} × {h.ContentHeight}). A bigger version gives a cleaner result.",
        ImageHint.SmoothGradients when hasGradients => "",
        ImageHint.SmoothGradients when o.PaletteMode != PaletteMode.Auto => "With a fixed number of colors, smooth fades come out as bands. Automatic turns them into gradients.",
        ImageHint.SmoothGradients => "The color fades here are too irregular for a gradient and come out as bands of color.",
        _ => "",
    };

    public Drawing? Draw(int? only = null) => _result is { } r ? VectorRendering.ToDrawing(r.Document, only) : null;
    public Drawing? DrawOutlines(double zoom) => _result is { } r ? ((DrawingImage)VectorRendering.ToWireframeImage(r.Document, zoom)).Drawing : null;

    public string BuildSvg() =>
        SvgWriter.Write((_result ?? throw new InvalidOperationException("no trace result yet")).Document);
}
