using Vecto.Cli;
using Vecto.Core;
using Xunit;

namespace Vecto.Tests;

/// <summary>
/// Real gradients (GradientFinder): smooth fades come out as one region with a linear or radial gradient, in SVG,
/// PDF and on screen alike — and pictures without a true gradient trace exactly as they did before.
/// </summary>
public class GradientTests
{
    static readonly Rgba32 White = new(255, 255, 255, 255);
    static readonly Rgba32 Blue = new(37, 99, 235, 255);
    static readonly Rgba32 Navy = new(6, 16, 48, 255);
    static readonly Rgba32 Pink = new(236, 72, 153, 255);
    static readonly Rgba32 Gold = new(250, 204, 21, 255);

    /// <summary>
    /// 176×128 px, Pillow / libjpeg-turbo, quality 80, 4:2:0: a rounded tile with a radial gradient (centre 70,46;
    /// #ffd678 → #bc225c at 92 px) and a white disc, on white.
    /// </summary>
    const string Jpeg = """
        /9j/4AAQSkZJRgABAQAAAQABAAD/2wBDAAYEBQYFBAYGBQYHBwYIChAKCgkJChQODwwQFxQYGBcUFhYaHSUfGhsjHBYWICwgIyYnKSopGR8tMC0oMCUo
        KSj/2wBDAQcHBwoIChMKChMoGhYaKCgoKCgoKCgoKCgoKCgoKCgoKCgoKCgoKCgoKCgoKCgoKCgoKCgoKCgoKCgoKCgoKCj/wAARCACAALADASIAAhEB
        AxEB/8QAHwAAAQUBAQEBAQEAAAAAAAAAAAECAwQFBgcICQoL/8QAtRAAAgEDAwIEAwUFBAQAAAF9AQIDAAQRBRIhMUEGE1FhByJxFDKBkaEII0KxwRVS
        0fAkM2JyggkKFhcYGRolJicoKSo0NTY3ODk6Q0RFRkdISUpTVFVWV1hZWmNkZWZnaGlqc3R1dnd4eXqDhIWGh4iJipKTlJWWl5iZmqKjpKWmp6ipqrKz
        tLW2t7i5usLDxMXGx8jJytLT1NXW19jZ2uHi4+Tl5ufo6erx8vP09fb3+Pn6/8QAHwEAAwEBAQEBAQEBAQAAAAAAAAECAwQFBgcICQoL/8QAtREAAgEC
        BAQDBAcFBAQAAQJ3AAECAxEEBSExBhJBUQdhcRMiMoEIFEKRobHBCSMzUvAVYnLRChYkNOEl8RcYGRomJygpKjU2Nzg5OkNERUZHSElKU1RVVldYWVpj
        ZGVmZ2hpanN0dXZ3eHl6goOEhYaHiImKkpOUlZaXmJmaoqOkpaanqKmqsrO0tba3uLm6wsPExcbHyMnK0tPU1dbX2Nna4uPk5ebn6Onq8vP09fb3+Pn6
        /9oADAMBAAIRAxEAPwD6pooooAKK53xJ4w0rQXMVxI011/zwhGWH1PQfzrl/+FogsQmkEr2JucH/ANBrOVWEdGzrpYHEVY80I6fd+Z6VRXnK/Ewt/wAw
        j/yZ/wDsKmX4jE/8wr/yY/8AsazeKpLqX/ZuJ/l/Ff5noFFcGvxCJ/5hf/kx/wDY08ePif8AmGf+TH/2NL65R/m/MX9nYj+X8V/mdzRXD/8ACen/AKBn
        /kf/AOxoPj0/9Az/AMj/AP2NL65R/m/MX9n4j+X8V/mdxRXCH4gEf8wv/wAmP/saY3xEI/5hX/kx/wDY0/rdF/a/Mf8AZ2I/l/Ff5nfUV543xJK/8wn/
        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
        """;

    // ---- drawing ---------------------------------------------------------

    static RasterImage Draw(int w, int h, Func<double, double, Rgba32> color)
    {
        const int s = 4;   // sub-samples per axis, so edges are anti-aliased
        var img = new RasterImage(w, h);
        for (int y = 0; y < h; y++)
            for (int x = 0; x < w; x++)
            {
                double r = 0, g = 0, b = 0;
                for (int k = 0; k < s * s; k++)
                {
                    var c = color(x + (k % s + 0.5) / s, y + (k / s + 0.5) / s);
                    r += c.R; g += c.G; b += c.B;
                }
                img.SetPixel(x, y, new Rgba32((byte)(r / (s * s) + 0.5), (byte)(g / (s * s) + 0.5), (byte)(b / (s * s) + 0.5), 255));
            }
        return img;
    }

    static Rgba32 Mix(Rgba32 a, Rgba32 b, double t)
    {
        t = Math.Clamp(t, 0, 1);
        return new((byte)(a.R + t * (b.R - a.R) + 0.5), (byte)(a.G + t * (b.G - a.G) + 0.5), (byte)(a.B + t * (b.B - a.B) + 0.5), 255);
    }

    static double Dist(double x, double y, double cx, double cy) => Math.Sqrt((x - cx) * (x - cx) + (y - cy) * (y - cy));

    static RasterImage Diagonal() => Draw(240, 160, (x, y) =>
        Dist(x, y, 170, 80) < 34 ? White : Mix(Blue, Navy, (x * 240 + y * 160) / (240 * 240 + 160 * 160)));

    static TraceResult Trace(RasterImage img, Action<TraceOptions>? set = null)
    {
        var options = new TraceOptions();
        set?.Invoke(options);
        return Tracer.Trace(img, options);
    }

    static List<Gradient> Gradients(TraceResult r) => r.Document.Palette.Where(p => p.Gradient != null).Select(p => p.Gradient!).ToList();

    /// <summary>Mean error of the drawing against the picture, largest channel, in levels.</summary>
    static double Error(TraceResult r, RasterImage img) => Error(Rasterizer.Render(r.Document), img);

    static double Error(RasterImage a, RasterImage b)
    {
        double sum = 0;
        for (int i = 0; i < a.Pixels.Length; i += 4)
            sum += Math.Max(Math.Abs(a.Pixels[i] - b.Pixels[i]), Math.Max(Math.Abs(a.Pixels[i + 1] - b.Pixels[i + 1]), Math.Abs(a.Pixels[i + 2] - b.Pixels[i + 2])));
        return sum / (a.Pixels.Length / 4);
    }

    static void Near(Rgba32 expected, (double R, double G, double B) actual, double tolerance) =>
        Assert.True(Math.Abs(expected.R - actual.R) <= tolerance && Math.Abs(expected.G - actual.G) <= tolerance && Math.Abs(expected.B - actual.B) <= tolerance,
            $"expected {expected}, got {actual}");

    // ---- what is found ---------------------------------------------------

    [Fact]
    public void LinearFade_BecomesOneRegionWithTheTrueGradient()
    {
        var img = Diagonal();
        var r = Trace(img);
        var g = Assert.Single(Gradients(r));
        Assert.False(g.Radial);
        Assert.Equal(2, r.Document.Regions.Count);   // the fade and the disc
        Assert.InRange(g.Stops.Count, 2, 3);
        Near(Blue, g.ColorAt(0, 0), 4);
        Near(Navy, g.ColorAt(240, 160), 4);
        Assert.InRange(Error(r, img), 0, 1.2);
        Assert.True(Error(Trace(img, o => o.Gradients = false), img) > 4, "bands are what this replaces");
    }

    [Fact]
    public void RadialFade_FindsTheCentre()
    {
        var img = Draw(200, 200, (x, y) => Dist(x, y, 100, 100) > 90 ? White : Mix(Gold, Pink, Dist(x, y, 70, 60) / 150));
        var r = Trace(img);
        var g = Assert.Single(Gradients(r));
        Assert.True(g.Radial);
        Assert.InRange(g.Start.X, 68, 72);
        Assert.InRange(g.Start.Y, 58, 62);
        Assert.InRange(Error(r, img), 0, 1.2);
    }

    [Fact]
    public void EllipticalFade_KeepsItsShape()
    {
        var img = Draw(320, 160, (x, y) => Mix(Gold, Navy, Math.Sqrt((x - 100) * (x - 100) / (280.0 * 280) + (y - 60) * (y - 60) / (140.0 * 140))));
        var r = Trace(img);
        var g = Assert.Single(Gradients(r));
        Assert.True(g.Radial);
        Assert.InRange(g.RadiusX / g.RadiusY, 1.85, 2.15);
        Assert.InRange(Error(r, img), 0, 1.5);
    }

    [Fact]
    public void SeveralStops_AreAllThere()
    {
        var img = Draw(360, 120, (x, y) => x < 120 ? Mix(Pink, Gold, x / 120) : x < 240 ? Mix(Gold, Blue, (x - 120) / 120) : Mix(Blue, White, (x - 240) / 120));
        var g = Assert.Single(Gradients(Trace(img)));
        Assert.InRange(g.Stops.Count, 4, 6);
        Near(Gold, g.ColorAt(120, 60), 12);
        Near(Blue, g.ColorAt(240, 60), 12);
    }

    [Fact]
    public void ThreeShapes_GetTheirOwnGradients()
    {
        var img = Draw(330, 120, (x, y) =>
            Dist(x, y, 60, 60) < 48 ? Mix(Pink, Gold, (y - 12) / 96)
            : Math.Abs(x - 165) < 45 && Math.Abs(y - 60) < 45 ? Mix(Blue, White, (x - 120) / 110)
            : Dist(x, y, 270, 60) < 48 ? Mix(Gold, Navy, Dist(x, y, 262, 50) / 70) : White);
        var r = Trace(img);
        Assert.Equal(3, Gradients(r).Count);
        Assert.InRange(r.Document.Regions.Count, 4, 6);
        Assert.InRange(Error(r, img), 0, 1.5);
    }

    [Fact]
    public void FlatShapeInTheFadesOwnColour_StaysFlat()
    {
        // halfway along the bar the background has exactly the bar's colour: no edge there at all
        var mid = Mix(Navy, new(191, 219, 254, 255), 0.5);
        var img = Draw(400, 240, (x, y) => x > 40 && x < 360 && y > 90 && y < 150 ? mid : Mix(Navy, new(191, 219, 254, 255), x / 400));
        var r = Trace(img);
        Assert.Single(Gradients(r));
        var shown = Rasterizer.Render(r.Document);
        foreach (int x in new[] { 60, 120, 280, 340 })
        {
            int i = (120 * 400 + x) * 4;
            Near(mid, (shown.Pixels[i], shown.Pixels[i + 1], shown.Pixels[i + 2]), 6);
        }
        Assert.InRange(Error(r, img), 0, 1.5);
    }

    [Fact]
    public void SmallText_IsTracedOnAFade()
    {
        // "H"-like marks, 10 px high with 1.5 px strokes
        static bool Letter(double x, double y)
        {
            if (y < 40 || y > 50 || x < 30 || x > 150) return false;
            double u = (x - 30) % 10;
            return u < 1.5 || (u > 5 && u < 6.5) || (u < 6.5 && Math.Abs(y - 45) < 0.8);
        }
        var img = Draw(240, 120, (x, y) => Letter(x, y) ? White : Mix(Blue, Navy, x / 240));
        var r = Trace(img);
        Assert.Single(Gradients(r));
        Assert.True(r.Diagnostics.TextRows > 0, "the text row was not found on the fade");
        Assert.InRange(Error(r, img), 0, 2);
    }

    [Fact]
    public void Jpeg_GetsACleanGradientToo()
    {
        var img = JpegDecoder.TryDecode(Convert.FromBase64String(Jpeg))!;
        var r = Trace(img);
        var g = Assert.Single(Gradients(r));
        Assert.True(g.Radial);
        Assert.InRange(g.Start.X, 66, 74);
        Assert.InRange(g.Start.Y, 42, 50);
        Assert.InRange(r.Document.Regions.Count, 3, 8);   // not a rim of slivers in a third colour
        Assert.False(r.Diagnostics.Params.Textured);
        Assert.InRange(Error(r, img), 0, 3.5);
    }

    // ---- what is left alone ----------------------------------------------

    public static TheoryData<string> NotGradients => new() { "shadow", "conic", "stripes", "pale edge", "two-way", "flat", "texture" };

    [Theory, MemberData(nameof(NotGradients))]
    public void OtherPictures_TraceExactlyAsBefore(string kind)
    {
        var noise = new Random(7);
        var img = kind switch
        {
            "shadow" => Draw(240, 180, (x, y) =>   // a white card with a soft shadow on light grey
            {
                if (Math.Abs(x - 120) < 60 && Math.Abs(y - 85) < 40) return White;
                double d = Math.Max(0, Dist(Math.Max(Math.Abs(x - 120) - 60, 0), Math.Max(Math.Abs(y - 92) - 40, 0), 0, 0));
                return Mix(new(150, 152, 158, 255), new(242, 243, 246, 255), Math.Sqrt(d / 26));
            }),
            "conic" => Draw(200, 200, (x, y) => Mix(Blue, Pink, Math.Abs(Math.Atan2(y - 100, x - 100)) / Math.PI)),
            "stripes" => Draw(240, 120, (x, y) => { byte v = (byte)(30 + 18 * (int)(x / 20)); return new(v, v, v, 255); }),
            "pale edge" => Draw(200, 120, (x, y) => x < 100 ? new(236, 238, 242, 255) : new(250, 250, 250, 255)),
            "two-way" => Draw(240, 180, (x, y) => new((byte)(30 + x * 0.8), (byte)(30 + y * 1.1), (byte)(120 + 80 * Math.Sin(x / 30) * Math.Cos(y / 25)), 255)),
            "flat" => Draw(200, 120, (x, y) => Dist(x, y, 100, 60) < 40 ? Pink : White),
            _ => Draw(160, 120, (x, y) => { byte v = (byte)(80 + noise.Next(90)); return new(v, v, v, 255); }),
        };
        var r = Trace(img);
        Assert.Empty(Gradients(r));
        Assert.Equal(SvgWriter.Write(Trace(img, o => o.Gradients = false).Document), SvgWriter.Write(r.Document));
    }

    [Fact]
    public void FlatColoursOnRequest()
    {
        var img = Diagonal();
        Assert.Empty(Gradients(Trace(img, o => { o.PaletteMode = PaletteMode.FixedCount; o.ColorCount = 6; })));
        Assert.Empty(Gradients(Trace(img, o => o.Gradients = false)));
        Assert.Empty(Gradients(Trace(img, o => o.Style = ImageStyle.Photo)));
        Assert.DoesNotContain("<defs>", SvgWriter.Write(Trace(img, o => o.Gradients = false).Document));
    }

    // ---- invariants and output -------------------------------------------

    [Fact]
    public void RegionsStillTileThePicture()
    {
        foreach (var img in new[] { Diagonal(), JpegDecoder.TryDecode(Convert.FromBase64String(Jpeg))! })
        {
            double area = 0;
            foreach (var region in Trace(img).Document.Regions)
            {
                double signed = 0;
                foreach (var loop in region.Loops)
                    foreach (var seg in loop)
                        for (int s = 0; s < 16; s++)
                        {
                            var (a, b) = (seg.Eval(s / 16.0), seg.Eval((s + 1) / 16.0));
                            signed += (a.X * b.Y - b.X * a.Y) / 2;
                        }
                area += Math.Abs(signed);
            }
            Assert.InRange(area / (img.Width * img.Height), 0.999, 1.001);
        }
    }

    [Fact]
    public void SameInput_SameBytes()
    {
        var img = JpegDecoder.TryDecode(Convert.FromBase64String(Jpeg))!;
        Assert.Equal(SvgWriter.Write(Trace(img).Document), SvgWriter.Write(Trace(img).Document));
        Assert.Equal(PdfWriter.Write(Trace(img).Document), PdfWriter.Write(Trace(img).Document));
    }

    static VectorDocument Painted(Gradient gradient) => new()
    {
        Width = 160, Height = 120,
        Palette = [new() { Color = White }, new() { Color = new(128, 128, 128, 255), Gradient = gradient }],
        Regions = [new() { PaletteIndex = 0, Loops = [Box(0, 0, 160, 120)] }, new() { PaletteIndex = 1, Loops = [Box(20, 10, 140, 110)] }],
    };

    static List<CubicBezier> Box(double x0, double y0, double x1, double y1)
    {
        Vec2 a = new(x0, y0), b = new(x1, y0), c = new(x1, y1), d = new(x0, y1);
        return [CubicBezier.Line(a, b), CubicBezier.Line(b, c), CubicBezier.Line(c, d), CubicBezier.Line(d, a)];
    }

    public static TheoryData<bool, double> Kinds => new() { { false, 0 }, { true, 80 }, { true, 45 } };

    static Gradient Sample(bool radial, double radiusY) => new()
    {
        Radial = radial, Start = new(50, 40), End = radial ? new(50, 40) : new(120, 90), RadiusX = 80, RadiusY = radiusY,
        Stops = [new(0.15, Blue), new(0.5, White), new(0.9, Pink)],
    };

    [Theory, MemberData(nameof(Kinds))]
    public void Svg_ReadsBackToTheSamePicture(bool radial, double radiusY)
    {
        var doc = Painted(Sample(radial, radiusY));
        var path = Path.Combine(Path.GetTempPath(), $"vecto-gradient-{radial}-{radiusY}.svg");
        File.WriteAllText(path, SvgWriter.Write(doc));
        Assert.Equal(Rasterizer.Render(doc).Pixels, Rasterizer.Render(SvgReader.ReadFile(path)).Pixels);
    }

    [Theory, MemberData(nameof(Kinds))]
    public void Pdf_LooksTheSameInPdfium(bool radial, double radiusY)
    {
        var doc = Painted(Sample(radial, radiusY));
        var path = Path.Combine(Path.GetTempPath(), $"vecto-gradient-{radial}-{radiusY}.pdf");
        PdfWriter.Write(doc, path);
        var page = Assert.Single(PdfInput.Load(path, 72, "1")).Image;
        Assert.Equal((160, 120), (page.Width, page.Height));
        Assert.InRange(Error(page, Rasterizer.Render(doc)), 0, 3);   // PDFium paints a gradient in 256 steps
    }
}
