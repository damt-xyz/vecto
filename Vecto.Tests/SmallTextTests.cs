using Vecto.Cli;
using Vecto.Core;
using Xunit;

namespace Vecto.Tests;

/// <summary>
/// Small text (SmallText): letters with one-pixel strokes come out whole, in their own colour, without touching
/// anything else in the picture. Letters are drawn here as anti-aliased strokes so the tests need no fonts; one
/// real JPEG (Pillow / libjpeg-turbo, 13 px DejaVu Sans, quality 80, 4:2:0) covers compression.
/// </summary>
public class SmallTextTests
{
    static readonly Rgba32 White = new(255, 255, 255, 255);
    static readonly Rgba32 Ink = new(17, 24, 39, 255);
    static readonly Rgba32 Blue = new(29, 78, 216, 255);

    /// <summary>13 px text, "fresh beans, 1987" twice: near-black at the top, pale grey (#9ca3af) below.</summary>
    const string Jpeg = """
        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
        """;

    static RasterImage Canvas(int w, int h, Rgba32 back)
    {
        var img = new RasterImage(w, h);
        for (int y = 0; y < h; y++)
            for (int x = 0; x < w; x++) img.SetPixel(x, y, back);
        return img;
    }

    /// <summary>Paints a shape by its signed distance (negative inside) with one pixel of anti-aliasing.</summary>
    static void Paint(RasterImage img, Rgba32 c, Func<double, double, double> distance)
    {
        for (int y = 0; y < img.Height; y++)
            for (int x = 0; x < img.Width; x++)
            {
                double a = Math.Clamp(0.5 - distance(x + 0.5, y + 0.5), 0, 1);
                if (a == 0) continue;
                var p = img.GetPixel(x, y);
                byte Mix(byte from, byte to) => (byte)Math.Round(from + (to - from) * a);
                img.SetPixel(x, y, new Rgba32(Mix(p.R, c.R), Mix(p.G, c.G), Mix(p.B, c.B), 255));
            }
    }

    static void Ring(RasterImage img, Rgba32 c, double cx, double cy, double r, double stroke) =>
        Paint(img, c, (x, y) => Math.Abs(Math.Sqrt((x - cx) * (x - cx) + (y - cy) * (y - cy)) - r) - stroke / 2);

    static void Box(RasterImage img, Rgba32 c, double x0, double y0, double x1, double y1) =>
        Paint(img, c, (x, y) => Math.Max(Math.Max(x0 - x, x - x1), Math.Max(y0 - y, y - y1)));

    /// <summary>"olololo": 9 px rings and 13 px stems with 1.3 px strokes, off the pixel grid.</summary>
    static void Word(RasterImage img, Rgba32 c, double x, double y)
    {
        for (int i = 0; i < 4; i++) Ring(img, c, x + 5 + i * 15.3, y + 8.4, 4, 1.3);
        for (int i = 0; i < 3; i++) Box(img, c, x + 12 + i * 15.3, y, x + 13.3 + i * 15.3, y + 13);
    }

    static TraceResult Trace(RasterImage img, Action<TraceOptions>? set = null)
    {
        var options = new TraceOptions { Style = ImageStyle.Blended };
        set?.Invoke(options);
        return Tracer.Trace(img, options);
    }

    static double Distance(Rgba32 a, Rgba32 b) =>
        Math.Sqrt(Math.Pow(a.R - b.R, 2) + Math.Pow(a.G - b.G, 2) + Math.Pow(a.B - b.B, 2));

    /// <summary>Mean channel error of the drawing against the picture it was traced from.</summary>
    static double Error(TraceResult res, RasterImage img, int y0, int y1)
    {
        var drawn = Rasterizer.Render(res.Document, 1);
        double sum = 0;
        for (int y = y0; y < y1; y++)
            for (int x = 0; x < img.Width; x++)
            {
                var (a, b) = (drawn.GetPixel(x, y), img.GetPixel(x, y));
                sum += Math.Abs(a.R - b.R) + Math.Abs(a.G - b.G) + Math.Abs(a.B - b.B);
            }
        return sum / (3.0 * img.Width * (y1 - y0));
    }

    [Fact]
    public void ThinLettersComeOutWhole()
    {
        var img = Canvas(120, 60, White);
        Word(img, Ink, 20, 20);
        var res = Trace(img);
        Assert.Equal(1, res.Diagnostics.TextRows);

        int ink = res.Document.Palette.FindIndex(p => Distance(p.Color, Ink) < 40);
        Assert.True(ink >= 0, "the ink colour is in the palette");
        var letters = res.Document.Regions.Where(r => r.PaletteIndex == ink).ToList();
        Assert.Equal(7, letters.Count);
        Assert.Equal(4, letters.Count(r => r.Loops.Count == 2));   // the rings keep their hole
        // ring: 2π·4·1.3 ≈ 33 px², stem: 1.3 × 13 ≈ 17 px²
        Assert.All(letters, r => Assert.InRange(r.Area, r.Loops.Count == 2 ? 28 : 13, r.Loops.Count == 2 ? 40 : 22));
    }

    [Fact]
    public void JpegCaptionsStayReadable()
    {
        var img = JpegDecoder.TryDecode(Convert.FromBase64String(Jpeg))!;
        var res = Trace(img, o => o.Style = ImageStyle.Auto);
        double dark = Error(res, img, 4, 22), pale = Error(res, img, 25, 43);
        Assert.True(dark < 9, $"near-black row: mean error {dark:0.0}");
        Assert.True(pale < 5, $"pale grey row: mean error {pale:0.0}");
        Assert.Contains(res.Document.Palette, p => Distance(p.Color, new Rgba32(156, 163, 175, 255)) < 40);
    }

    [Fact]
    public void EverythingElseTracesAsIfTheTextWereNotThere()
    {
        var plain = Canvas(160, 120, White);
        Paint(plain, Blue, (x, y) => Math.Sqrt((x - 45) * (x - 45) + (y - 45) * (y - 45)) - 30.3);
        var text = new RasterImage(plain.Width, plain.Height, (byte[])plain.Pixels.Clone());
        Word(text, Ink, 50, 95);

        string Disc(RasterImage img)
        {
            var res = Trace(img);
            int blue = res.Document.Palette.FindIndex(p => Distance(p.Color, Blue) < 10);
            return string.Join("|", res.Document.Regions.Single(r => r.PaletteIndex == blue).Loops[0]);
        }
        Assert.Equal(Disc(plain), Disc(text));
    }

    [Fact]
    public void LettersAreHolesOfTheirBackground()
    {
        var img = Canvas(120, 60, White);
        Word(img, Ink, 20, 20);
        var doc = Trace(img).Document;
        Assert.Equal(120 * 60, doc.Regions.Sum(r => r.Area));
        Assert.Equal(120 * 60, doc.Palette.Sum(p => p.PixelCount));

        // planar partition: every letter outline is also, reversed, an edge of the region around it
        var ground = doc.Regions[0];
        var edges = ground.Loops.SelectMany(l => l).ToHashSet();
        var outlines = doc.Regions.Skip(1).Select(r => r.Loops)
            .Count(loops => loops.Any(l => l.All(c => edges.Contains(c.Reversed()))));
        Assert.Equal(1 + 7, ground.Loops.Count);   // the picture's border and seven letters
        Assert.Equal(7, outlines);
    }

    [Fact]
    public void SwatchesAndIconsAreNotText()
    {
        var img = Canvas(160, 60, White);
        Rgba32[] colours = [Ink, Blue, new(220, 38, 38, 255), new(22, 163, 74, 255), new(245, 158, 11, 255)];
        for (int i = 0; i < colours.Length; i++) Box(img, colours[i], 12 + i * 26, 20, 30 + i * 26, 38);
        Assert.Equal(0, Trace(img).Diagnostics.TextRows);
    }

    [Fact]
    public void WordsKeepTheirOwnColour()
    {
        var img = Canvas(180, 60, White);
        Word(img, Ink, 15, 20);
        Word(img, new Rgba32(200, 30, 30, 255), 95, 20);
        var palette = Trace(img).Document.Palette;
        Assert.Contains(palette, p => Distance(p.Color, Ink) < 40);
        Assert.Contains(palette, p => Distance(p.Color, new Rgba32(200, 30, 30, 255)) < 40);
    }

    [Theory]
    [InlineData(2)]
    [InlineData(3)]
    public void AFixedColourCountIsNeverExceeded(int colours)
    {
        var img = Canvas(160, 120, White);
        Paint(img, Blue, (x, y) => Math.Sqrt((x - 45) * (x - 45) + (y - 45) * (y - 45)) - 30.3);
        Word(img, Ink, 50, 95);
        var res = Trace(img, o => { o.PaletteMode = PaletteMode.FixedCount; o.ColorCount = colours; });
        Assert.InRange(res.Document.Palette.Count, 1, colours);
    }

    [Fact]
    public void OtherStylesAndPolygonModeAreUntouched()
    {
        var img = Canvas(120, 60, White);
        Word(img, Ink, 20, 20);
        foreach (var style in new[] { ImageStyle.Crisp, ImageStyle.Photo, ImageStyle.LineArt })
            Assert.Equal(0, Trace(img, o => o.Style = style).Diagnostics.TextRows);
        Assert.Equal(0, Trace(img, o => o.CurveFitting = false).Diagnostics.TextRows);
    }

    [Fact]
    public void SameInputSameOutput()
    {
        var img = JpegDecoder.TryDecode(Convert.FromBase64String(Jpeg))!;
        Assert.Equal(SvgWriter.Write(Trace(img).Document), SvgWriter.Write(Trace(img).Document));
    }
}
