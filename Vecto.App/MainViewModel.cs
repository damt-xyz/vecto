using System.ComponentModel;
using System.IO;
using System.Runtime.CompilerServices;
using System.Security.Cryptography;
using System.Windows.Media;
using System.Windows.Media.Imaging;
using System.Windows.Threading;
using Vecto.Core;
using static Vecto.App.Words;

namespace Vecto.App;

public sealed class PaletteSwatch
{
    public required Brush Brush { get; init; }
    public required string Tooltip { get; init; }
    /// <summary>Its place in the drawing's palette.</summary>
    public required int Index { get; init; }
    /// <summary>The colour as a number; the average for a gradient.</summary>
    public required string Hex { get; init; }
    public required Rgba32 Average { get; init; }
    /// <summary>Null for a gradient.</summary>
    public required Rgba32? Color { get; init; }
}

public sealed class MainViewModel : INotifyPropertyChanged
{
    RasterImage? _raster;
    TraceResult? _result;
    CancellationTokenSource? _cts;
    readonly DispatcherTimer _debounce;
    string? _sourcePath;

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
    public bool HasResult => _document != null;

    /// <summary>Something to tell the user once: what was saved, or what went wrong.</summary>
    public event Action<string>? Said;
    public void Say(string text) => Said?.Invoke(text);

    /// <summary>The steps of the engine, and what they are called for people.</summary>
    static readonly Dictionary<string, string> Stages = new()
    {
        ["palette"] = "work.palette", ["segmentation"] = "work.shapes", ["centerline"] = "work.lines",
        ["boundaries"] = "work.outlines", ["curves"] = "work.curves", ["emit"] = "work.finish",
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

    public string SuggestedName => PictureFiles.DrawingOf(_sourcePath ?? "vecto") + ".svg";

    VectorDocument? _document;
    /// <summary>The drawing as it is exported: traced, and then changed as the user wants it.</summary>
    public VectorDocument? Document => _document;

    readonly List<ColorChange> _changes = new();
    ColorChange? _trying;

    public bool CanUndo => _changes.Count > 0 || _trying != null;

    /// <summary>Shows a change without settling for it; the next one takes its place.</summary>
    public void Try(ColorChange change)
    {
        _trying = change;
        Redraw();
    }

    /// <summary>What was tried last stays, as one step for <see cref="Undo"/>.</summary>
    public void Keep()
    {
        if (_trying is { } change) _changes.Add(change);
        _trying = null;
    }

    public void Undo()
    {
        Keep();
        if (_changes.Count == 0) return;
        _changes.RemoveAt(_changes.Count - 1);
        Redraw();
    }

    public void OriginalColors()
    {
        _changes.Clear();
        _trying = null;
        Redraw();
    }

    bool _noBackground, _insideToo;
    public bool NoBackground
    {
        get => _noBackground;
        set { _noBackground = value; Raise(); Redraw(); }
    }

    /// <summary>Areas in the colour of the background that lie inside the drawing go with it.</summary>
    public bool InsideToo
    {
        get => _insideToo;
        set { _insideToo = value; Raise(); Redraw(); }
    }

    public bool HasBackground { get; private set; }
    public bool OffersInside { get; private set; }
    public string InsideText { get; private set; } = "";

    bool _trim;
    /// <summary>What goes out is only as large as what is drawn.</summary>
    public bool Trim
    {
        get => _trim;
        set { _trim = value; Raise(); Finish(); }
    }

    public bool HasEmptyEdge { get; private set; }

    // the size as it was typed: a width or a height, or nothing for the size of the picture
    LengthUnit _unit;
    double? _length;
    bool _byHeight;
    string _widthText = "", _heightText = "";
    VectorDocument? _finished;

    /// <summary>The drawing as it goes out: with the user's changes, and as large as they want it.</summary>
    public VectorDocument? Finished => _finished;

    public (LengthUnit Unit, double? Length, bool ByHeight) Size
    {
        get => (_unit, _length, _byHeight);
        set
        {
            (_unit, _length, _byHeight) = value;
            Finish();
            Raise(nameof(UnitIndex));
        }
    }

    bool? _closed;
    /// <summary>
    /// No light lines between the shapes (<see cref="Seams"/>). Without a choice of the user's: yes for pixels, and no for a
    /// real size, because cutting machines follow every line in a file.
    /// </summary>
    public bool Closed
    {
        get => _closed ?? _unit == LengthUnit.Pixel;
        set { _closed = value; Raise(); }
    }

    public bool? ClosedChoice
    {
        get => _closed;
        set { _closed = value; Raise(nameof(Closed)); }
    }

    public string WidthText { get => _widthText; set => TypeSize(value, height: false); }
    public string HeightText { get => _heightText; set => TypeSize(value, height: true); }

    /// <summary>The other side follows while one is typed; the box that is typed in is left alone.</summary>
    void TypeSize(string text, bool height)
    {
        if (height) _heightText = text;
        else _widthText = text;
        if (Sizing.TryNumber(text, out double length)) (_length, _byHeight) = (length, height);
        else if (text.Trim() == "") _length = null;
        else return;
        Finish(typed: height ? nameof(HeightText) : nameof(WidthText));
        SizeTyped?.Invoke();
    }

    public event Action? SizeTyped;

    /// <summary>Typing is over: both boxes show what will be used.</summary>
    public void TidySize() => Finish();

    /// <summary>The same size in another unit.</summary>
    public int UnitIndex
    {
        get => (int)_unit;
        set
        {
            var unit = (LengthUnit)value;
            if (unit == _unit) return;
            if (_finished is { } d) (_length, _byHeight) = (Math.Round(Sizing.Convert(OutWidth(d), _unit, unit), unit == LengthUnit.Pixel ? 0 : 2), false);
            else _length = null;
            if ((unit == LengthUnit.Pixel) != (_unit == LengthUnit.Pixel)) _closed = null;
            _unit = unit;
            Raise(nameof(Closed));
            if (unit == LengthUnit.Pixel && _finished != null && _length == Math.Round(_finished.Width)) _length = null;
            Raise();
            Finish();
        }
    }

    static double OutWidth(VectorDocument d) => d.Width * (d.Size?.PerPixel ?? 1);

    static VectorDocument Finish(VectorDocument d, bool trim, LengthUnit unit, double? length, bool byHeight)
    {
        if (trim) d = Sizing.Trimmed(d);
        // a real unit always has a size; on the web 96 pixels are an inch
        if (length == null && unit != LengthUnit.Pixel) (length, byHeight) = (Sizing.Convert(d.Width, LengthUnit.Pixel, unit), false);
        return length is { } l ? Sizing.Sized(d, l, unit, byHeight) : d;
    }

    void Finish(string? typed = null)
    {
        _finished = _document is { } d ? Finish(d, _trim, _unit, _length, _byHeight) : null;
        var digits = _unit == LengthUnit.Pixel ? "0" : "0.##";
        if (typed != nameof(WidthText)) _widthText = _finished == null ? "" : OutWidth(_finished).ToString(digits);
        if (typed != nameof(HeightText)) _heightText = _finished == null ? "" : (_finished.Height * (_finished.Size?.PerPixel ?? 1)).ToString(digits);
        foreach (var name in new[] { nameof(WidthText), nameof(HeightText), nameof(Finished) })
            if (name != typed) Raise(name);
    }

    /// <summary>The traced drawing with everything the user has changed about it.</summary>
    void Redraw()
    {
        if (_result?.Document is not { } doc) return;
        HasBackground = Recolor.Background(doc) != null;
        // the paper of a line drawing is all one background, also between closed lines
        bool lines = doc.Strokes.Count > 0;
        int inside = lines ? 0 : Recolor.Enclosed(doc);
        OffersInside = NoBackground && inside > 0;
        InsideText = T("ground.inside", inside.ToString("N0"));
        if (NoBackground) doc = Recolor.WithoutBackground(doc, InsideToo || lines);
        doc = Recolor.Apply(doc, _trying == null ? _changes : _changes.Append(_trying));
        _document = doc;
        HasEmptyEdge = Sizing.HasEmptyEdge(doc);
        Finish();
        Swatches = doc.Palette.Select((p, i) => new PaletteSwatch
        {
            Index = i,
            Hex = Hex(p.Color),
            Average = p.Color,
            Color = p.Gradient == null ? p.Color : null,
            Brush = VectorRendering.ToSwatchBrush(p),
            Tooltip = p.Gradient is { } g ? T("colors.fade", Hex(g.Stops[0].Color), Hex(g.Stops[^1].Color)) : Hex(p.Color),
        }).ToList();
        Facts = string.Join(" · ", Count("facts.shapes", doc.Regions.Count + doc.Strokes.Count), Count("facts.points", doc.Regions.Sum(r => r.Loops.Sum(l => l.Count))),
            T("facts.seconds", (_result.Diagnostics.TotalMs / 1000.0).ToString("0.0")));
        foreach (var name in new[] { nameof(HasResult), nameof(CanUndo), nameof(HasBackground), nameof(OffersInside), nameof(InsideText), nameof(HasEmptyEdge) }) Raise(name);
    }

    string? _picture;
    bool _example;
    /// <summary>What tells this picture from others, whatever its file is called. Null for the ones that come with Vecto.</summary>
    public string? Picture =>
        _example || _raster == null ? null : _picture ??= KeyOf(_raster);

    internal static string KeyOf(RasterImage picture) => $"{picture.Width}x{picture.Height}-{Convert.ToHexString(SHA256.HashData(picture.Pixels), 0, 16)}";

    // several pictures opened together, and the colours changed in those that are not shown right now
    IReadOnlyList<string> _files = [];
    readonly Dictionary<string, List<ColorChange>> _changesOf = new(StringComparer.OrdinalIgnoreCase);

    /// <summary>The pictures that were opened together; empty when there is only one.</summary>
    public IReadOnlyList<string> Files
    {
        get => _files;
        set
        {
            _files = value.Count > 1 ? value : [];
            _changesOf.Clear();
            // a number of pixels was meant for that picture; 100 mm is what the user's work needs
            if (_unit == LengthUnit.Pixel) _length = null;
            RaisePlace();
        }
    }

    public bool HasMany => _files.Count > 0;
    public int Place => _sourcePath == null ? -1 : _files.ToList().FindIndex(f => f.Equals(_sourcePath, StringComparison.OrdinalIgnoreCase));
    public string PlaceText => T("view.place", (Place + 1).ToString("N0"), _files.Count.ToString("N0"));
    public string ExportAllText => T("export.all", _files.Count.ToString("N0"));

    void RaisePlace()
    {
        foreach (var name in new[] { nameof(HasMany), nameof(PlaceText), nameof(ExportAllText) }) Raise(name);
    }

    /// <summary>Draws any picture as this one is drawn now: same settings, and the colours changed in that picture.</summary>
    internal Func<string, RasterImage, CancellationToken, VectorDocument> Recipe()
    {
        Keep();
        Remember();
        var options = BuildOptions();
        var changes = _changesOf.ToDictionary(c => c.Key, c => c.Value.ToArray(), StringComparer.OrdinalIgnoreCase);
        bool noBackground = NoBackground, insideToo = InsideToo, trim = _trim;
        var (unit, length, byHeight) = Size;
        return (file, picture, stop) =>
        {
            var doc = Tracer.Trace(picture, options, stop).Document;
            if (noBackground) doc = Recolor.WithoutBackground(doc, insideToo || doc.Strokes.Count > 0);
            return Finish(Recolor.Apply(doc, changes.GetValueOrDefault(file, [])), trim, unit, length, byHeight);
        };
    }

    void Remember()
    {
        if (Place >= 0) _changesOf[_sourcePath!] = _changes.ToList();
    }

    public string WindowTitle => SourceBitmap == null ? "Vecto" : $"{(_sourcePath == null ? T("app.pasted") : PictureFiles.NameOf(_sourcePath))} — Vecto";

    /// <summary>Another language: everything that was put into words before is said again.</summary>
    public void Speak()
    {
        Redraw();
        ShowTip();
        RaisePlace();
        Raise(nameof(WindowTitle));
    }

    public void LoadPastedBitmap(BitmapSource bmp) => LoadBitmap(bmp, null);

    /// <summary>One of the pictures that come with Vecto.</summary>
    public void LoadExample(string name)
    {
        LoadBitmap(BitmapFrame.Create(new Uri($"pack://application:,,,/Examples/{name}.png"), BitmapCreateOptions.None, BitmapCacheOption.OnLoad), name + ".png");
        _example = true;
    }

    public void LoadFile(string path)
    {
        LoadBitmap(PictureFiles.Bitmap(path), path);
    }

    /// <summary>
    /// Rasterizes a page of a PDF (600 DPI, no image smoothing — same flags as the CLI) on a
    /// background thread and traces it like any image. Failures (unreadable, no pages, over the
    /// pixel cap) land in the status line and leave the previously loaded image untouched.
    /// </summary>
    public async Task LoadPdf(string path)
    {
        Work = T("work.pdf");
        Done = 0;
        int load = ++_loads;
        try
        {
            var page = await Task.Run(() => PdfImport.Load(path));
            // a page takes a while to render: whatever was opened in the meantime wins
            if (load != _loads) return;
            // display-only conversion: the pipeline consumes the rasterized page
            // directly, never round-tripped through WPF pixel formats
            AdoptLoaded(page, ImageInterop.ToBitmapSource(page), path);
        }
        catch (Exception ex)
        {
            if (load != _loads) return;
            Work = null;
            Say(PictureFiles.WhyNot(ex, path));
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
        Keep();
        Remember();
        _sourcePath = path;
        _raster = raster;
        _picture = null;
        _example = false;
        _changes.Clear();
        if (path != null && _changesOf.TryGetValue(path, out var before)) _changes.AddRange(before);
        ClearResult();
        SourceBitmap = display;
        Raise(nameof(WindowTitle));
        RaisePlace();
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
        _document = null;
        _trying = null;
        HasBackground = OffersInside = HasEmptyEdge = false;
        Finish();
        foreach (var name in new[] { nameof(HasResult), nameof(CanUndo), nameof(HasBackground), nameof(OffersInside), nameof(HasEmptyEdge) }) Raise(name);
        Swatches = new();
        Facts = "";
        _seen = null;
        ShowTip();
    }

    /// <summary>Back to the start page, as if nothing had been opened.</summary>
    public void Unload()
    {
        _loads++;
        _cts?.Cancel();
        _debounce.Stop();
        Files = [];
        _raster = null;
        _sourcePath = _picture = null;
        _changes.Clear();
        ClearResult();
        Work = null;
        SourceBitmap = null;
        Raise(nameof(WindowTitle));
    }

    /// <summary>The colours the user has changed so far, to come back to.</summary>
    internal IReadOnlyList<ColorChange> Changes
    {
        get
        {
            Keep();
            return _changes.ToList();
        }
        set
        {
            _trying = null;
            _changes.Clear();
            _changes.AddRange(value);
            Redraw();
        }
    }

    /// <summary>One of the pictures that come with Vecto is open.</summary>
    public bool IsExample => _example && _raster != null;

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
        Work = T(Stages["palette"]);
        Done = 0;
        var ui = SynchronizationContext.Current;
        void Report(string stage, double done) => ui?.Post(_ =>
        {
            if (cts != _cts || cts.IsCancellationRequested) return;
            if (Stages.TryGetValue(stage, out var words)) Work = T(words);
            Done = done;
        }, null);
        try
        {
            var result = await Task.Run(() => Tracer.Trace(raster, options, cts.Token, Report));
            var hint = await Task.Run(() => ImageHints.Analyze(raster));
            if (cts.IsCancellationRequested) return;
            _result = result;
            Work = null;
            Redraw();
            _seen = (hint, result.Diagnostics.GradientCount > 0, options);
            ShowTip();
        }
        catch (OperationCanceledException)
        {
        }
        catch (Exception ex)
        {
            if (cts.IsCancellationRequested) return;   // a newer trace owns the status line
            Work = null;
            Say(T(ex is InsufficientMemoryException or OutOfMemoryException ? "why.memory" : "why.trace"));
        }
    }

    static string Hex(Rgba32 c) => $"#{c.R:x2}{c.G:x2}{c.B:x2}";

    /// <summary>What was noticed about the picture the last time it was traced.</summary>
    (ImageHints.Result Hint, bool HasGradients, TraceOptions Options)? _seen;

    void ShowTip()
    {
        OffersLines = _seen is { Hint.Hint: ImageHint.LineDrawing, Options.Style: not ImageStyle.LineArt };
        Tip = _seen is not { } s ? "" : s.Hint.Hint switch
        {
            ImageHint.LineDrawing when OffersLines => T("hint.lines"),
            ImageHint.SmallPicture => T("hint.small", s.Hint.ContentWidth, s.Hint.ContentHeight),
            ImageHint.SmoothGradients when s.HasGradients => "",
            ImageHint.SmoothGradients => T(s.Options.PaletteMode != PaletteMode.Auto ? "hint.bands" : "hint.fades"),
            _ => "",
        };
    }

    /// <summary>What one colour paints.</summary>
    public Drawing? Draw(int only) => _document is { } d ? VectorRendering.ToDrawing(d, only) : null;

    /// <summary>The whole drawing for this zoom, without light lines between the shapes.</summary>
    public Drawing? Draw(double zoom)
    {
        if (_document is not { } d) return null;
        // the window draws them again at every move: a drawing of very many pieces has to stay quick
        if (_seamsOf != d) (_seamsOf, _seams) = (d, d.Regions.Sum(r => r.Loops.Sum(l => l.Count)) <= 20_000 ? Seams.Of(d) : []);
        return VectorRendering.ToDrawing(d, null, _seams, zoom);
    }

    VectorDocument? _seamsOf;
    List<Seams.Border> _seams = [];
    /// <summary>Does the drawing on the screen have lines that must keep their width when the zoom changes?</summary>
    public bool HasSeams => _seams.Count > 0;
    public Drawing? DrawOutlines(double zoom) => _document is { } d ? ((DrawingImage)VectorRendering.ToWireframeImage(d, zoom)).Drawing : null;

    public string BuildSvg() => SvgWriter.Write(_finished ?? throw new InvalidOperationException("no trace result yet"), Closed);
}
