using System.Globalization;
using Vecto.Cli;
using Vecto.Core;
using Xunit;

namespace Vecto.Tests;

/// <summary>A drawing as large as the user wants it, and only as large as what is drawn.</summary>
public class SizingTests
{
    /// <summary>A disc of radius 30 around (60, 50) on a page of 200 × 100, with a line below it.</summary>
    static VectorDocument Disc(bool line = false)
    {
        const double k = 30 * 0.5522847498307936;
        Vec2 e = new(90, 50), s = new(60, 80), w = new(30, 50), n = new(60, 20);
        return new VectorDocument
        {
            Width = 200, Height = 100,
            Palette = [new() { Color = new(200, 30, 30, 255) }, new() { Color = new(0, 0, 0, 255) }],
            Regions =
            [
                new()
                {
                    PaletteIndex = 0, Area = 2827,
                    Loops =
                    [[
                        new(e, new(90, 50 + k), new(60 + k, 80), s), new(s, new(60 - k, 80), new(30, 50 + k), w),
                        new(w, new(30, 50 - k), new(60 - k, 20), n), new(n, new(60 + k, 20), new(90, 50 - k), e),
                    ]],
                },
            ],
            Strokes = line ? [new() { PaletteIndex = 1, Width = 4, Dash = [10, 5], Segments = [CubicBezier.Line(new(20, 90), new(150, 90))] }] : [],
        };
    }

    [Theory]
    [InlineData("100mm", 100, LengthUnit.Millimeter)]
    [InlineData(" 10,5 cm ", 10.5, LengthUnit.Centimeter)]
    [InlineData("4in", 4, LengthUnit.Inch)]
    [InlineData("4.25\"", 4.25, LengthUnit.Inch)]
    [InlineData("800PX", 800, LengthUnit.Pixel)]
    [InlineData("800", 800, LengthUnit.Pixel)]
    public void A_size_is_read_as_people_write_it(string text, double length, LengthUnit unit)
    {
        Assert.True(Sizing.TryParse(text, out double l, out var u));
        Assert.Equal((length, unit), (l, u));
    }

    [Theory]
    [InlineData("")]
    [InlineData("mm")]
    [InlineData("-5mm")]
    [InlineData("0")]
    [InlineData("1e9")]
    [InlineData("1.000,5")]
    [InlineData("ten")]
    [InlineData("5 m")]
    public void Anything_else_is_no_size(string text) => Assert.False(Sizing.TryParse(text, out _, out _));

    [Fact]
    public void Every_format_gets_the_same_size()
    {
        foreach (var doc in new[] { Sizing.Sized(Disc(), 100, LengthUnit.Millimeter), Sizing.Sized(Disc(), 50, LengthUnit.Millimeter, height: true) })
        {
            Assert.Contains("<svg width=\"100mm\" height=\"50mm\" viewBox=\"0 0 200 100\"", SvgWriter.Write(doc));
            Assert.Contains("/MediaBox [0 0 283.464567 141.732283]", Latin(PdfWriter.Write(doc)));
            var dxf = DxfWriter.Write(doc);
            Assert.Contains("$INSUNITS\n70\n4\n", dxf);
            Assert.Contains("$EXTMAX\n10\n100.0\n20\n50.0\n", dxf);
            Assert.Equal((1181, 591, 300), Sizing.Picture(doc));
        }
        var inches = Sizing.Sized(Disc(), 4, LengthUnit.Inch);
        Assert.Contains("width=\"4in\" height=\"2in\"", SvgWriter.Write(inches));
        Assert.Contains("/MediaBox [0 0 288 144]", Latin(PdfWriter.Write(inches)));
        Assert.Contains("$INSUNITS\n70\n1\n", DxfWriter.Write(inches));
        // CAD programs know millimeters, not centimeters
        var centimeters = DxfWriter.Write(Sizing.Sized(Disc(), 10, LengthUnit.Centimeter));
        Assert.Contains("$EXTMAX\n10\n100.0\n20\n50.0\n", centimeters);
    }

    [Fact]
    public void Without_a_size_a_pixel_stays_a_pixel()
    {
        Assert.Contains("<svg width=\"200\" height=\"100\" viewBox=\"0 0 200 100\"", SvgWriter.Write(Disc()));
        Assert.Contains("/MediaBox [0 0 200 100]", Latin(PdfWriter.Write(Disc())));
        Assert.Contains("$INSUNITS\n70\n0\n", DxfWriter.Write(Disc()));
        Assert.Equal((200, 100, 96), Sizing.Picture(Disc()));
    }

    [Fact]
    public void Lines_and_dashes_grow_with_the_drawing()
    {
        var dxf = DxfWriter.Write(Sizing.Sized(Disc(line: true), 400, LengthUnit.Millimeter)).Split('\n');
        int line = Array.IndexOf(dxf, "POLYLINE", Array.IndexOf(dxf, "ENTITIES"));
        while (!(dxf[line] == "128" && dxf[line + 1] == "40")) line++;
        Assert.Equal("8.0", dxf[line + 2]);                     // 4 pixels wide, twice as large
        int type = Array.IndexOf(dxf, "DASHED_1");
        Assert.Contains("28.0", dxf[type..(type + 16)]);        // 10 + 4 pixels of ink
    }

    [Fact]
    public void The_empty_edge_goes_and_the_shape_has_the_typed_width()
    {
        Assert.True(Sizing.HasEmptyEdge(Disc()));
        var trimmed = Sizing.Trimmed(Disc());
        Assert.Equal(60, trimmed.Width, 6);
        Assert.Equal(60, trimmed.Height, 6);
        Assert.False(Sizing.HasEmptyEdge(trimmed));
        Assert.Contains("width=\"100mm\" height=\"100mm\"", SvgWriter.Write(Sizing.Sized(trimmed, 100, LengthUnit.Millimeter)));

        // a pen reaches half its width around its line
        var both = Sizing.Trimmed(Disc(line: true));
        Assert.Equal((134, 72), (Math.Round(both.Width, 6), Math.Round(both.Height, 6)));
        Assert.Same(trimmed, Sizing.Trimmed(trimmed) is { Width: var w } && Math.Abs(w - 60) < 1e-9 ? trimmed : null);
        var empty = new VectorDocument { Width = 10, Height = 10, Palette = [], Regions = [] };
        Assert.False(Sizing.HasEmptyEdge(empty));
        Assert.Same(empty, Sizing.Trimmed(empty));
    }

    [Fact]
    public void A_gradient_moves_with_its_shape()
    {
        var disc = Disc();
        disc.Palette[0] = new() { Color = new(128, 0, 0, 255), Gradient = new() { Start = new(30, 50), End = new(90, 50), Stops = [new(0, new(0, 0, 0, 255)), new(1, new(255, 0, 0, 255))] } };
        var before = Rasterizer.Render(disc, 2);
        var after = Rasterizer.Render(Sizing.Trimmed(disc), 2);
        for (int y = 0; y < after.Height; y++)
            for (int x = 0; x < after.Width; x++)
                Assert.Equal(before.GetPixel(x + 60, y + 40), after.GetPixel(x, y));
    }

    [Fact]
    public void Too_large_becomes_the_largest()
    {
        var huge = Sizing.Sized(Disc(), 1e9, LengthUnit.Millimeter);
        Assert.Contains("width=\"5000mm\"", SvgWriter.Write(huge));
        var (width, height, dpi) = Sizing.Picture(huge);
        Assert.True((long)width * height <= 100_100_000 && width <= 20_000 && dpi < 300, $"{width}x{height} at {dpi}");
        Assert.InRange(width / dpi, 5000 / 25.4 - 0.01, 5000 / 25.4 + 0.01);
        Assert.Contains("width=\"0.1mm\"", SvgWriter.Write(Sizing.Sized(Disc(), 1e-9, LengthUnit.Millimeter)));
    }

    [Fact]
    public void A_sized_PDF_shows_the_same_picture()
    {
        var disc = Disc(line: true);
        disc.Palette[0] = new() { Color = new(128, 0, 0, 255), Gradient = new() { Radial = true, Start = new(60, 50), RadiusX = 30, RadiusY = 20, Stops = [new(0, new(0, 0, 200, 255)), new(1, new(255, 200, 0, 255))] } };
        var file = Path.Combine(Path.GetTempPath(), $"vecto-sized-{Guid.NewGuid():N}.pdf");
        try
        {
            // 50 mm at 203.2 dots per inch are 400 pixels
            PdfWriter.Write(Sizing.Sized(disc, 100, LengthUnit.Millimeter), file);
            var page = PdfInput.Load(file, 508, "1")[0].Image;
            Assert.InRange(page.Width, 2000, 2001);
            var expected = Rasterizer.Render(disc, page.Width, page.Height, background: new Rgba32(255, 255, 255, 255));
            double off = 0;
            for (int i = 0; i < page.Pixels.Length; i++) off += Math.Abs(page.Pixels[i] - expected.Pixels[i]);
            Assert.True(off / page.Pixels.Length < 0.6, $"on average {off / page.Pixels.Length:0.00} of 255 off");
        }
        finally
        {
            File.Delete(file);
        }
    }

    [Fact]
    public void Sizes_are_written_with_points_in_every_country()
    {
        var before = CultureInfo.CurrentCulture;
        try
        {
            CultureInfo.CurrentCulture = CultureInfo.GetCultureInfo("de-DE");
            var doc = Sizing.Sized(Disc(), 33.3, LengthUnit.Millimeter);
            Assert.Contains("width=\"33.3mm\" height=\"16.65mm\"", SvgWriter.Write(doc));
            Assert.Contains("/MediaBox [0 0 94.393701 47.19685]", Latin(PdfWriter.Write(doc)));
        }
        finally
        {
            CultureInfo.CurrentCulture = before;
        }
    }

    [Fact]
    public void A_large_picture_is_as_smooth_as_a_small_one()
    {
        // 6000 × 3000 used to be drawn without softened edges
        var large = Rasterizer.Render(Disc(), 30);
        Assert.Equal((6000, 3000), (large.Width, large.Height));
        int soft = 0;
        for (int i = 3; i < large.Pixels.Length; i += 4)
            if (large.Pixels[i] is > 0 and < 255) soft++;
        Assert.InRange(soft, 5000, 12000);   // about one per pixel of the circle's 5,655, and a little more where it is steep
        Assert.Equal(new Rgba32(200, 30, 30, 255), large.GetPixel(1800, 1500));
        Assert.Equal(0, large.GetPixel(100, 100).A);
    }

    static string Latin(byte[] pdf) => System.Text.Encoding.Latin1.GetString(pdf);
}
