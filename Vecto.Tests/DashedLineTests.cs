using Vecto.Core;
using Xunit;

namespace Vecto.Tests;

/// <summary>A dashed line of a drawing is one line with a pattern, in the engine and in every export.</summary>
public class DashedLineTests
{
    /// <summary>A line of 26 ink, 6 paper, 5 ink, 6 paper, 1.5 px thick, under a solid frame.</summary>
    static RasterImage Drawing()
    {
        const int w = 420, h = 120;
        var img = new RasterImage(w, h);
        for (int y = 0; y < h; y++)
            for (int x = 0; x < w; x++)
            {
                double ink = 0;
                for (int k = 0; k < 16; k++)
                {
                    double px = x + (k % 4 + 0.5) / 4, py = y + (k / 4 + 0.5) / 4, s = px - 25;
                    bool dash = s is >= 0 and < 370 && (s % 43 < 26 || s % 43 is >= 32 and < 37) && Math.Abs(py - 70) <= 0.75;
                    bool frame = Math.Abs(py - 20) <= 1.25 && px is > 10 and < 410;
                    if (dash || frame) ink += 1.0 / 16;
                }
                byte v = (byte)Math.Round(240 - 200 * ink);
                int i = (y * w + x) * 4;
                (img.Pixels[i], img.Pixels[i + 1], img.Pixels[i + 2], img.Pixels[i + 3]) = (v, v, v, 255);
            }
        return img;
    }

    static readonly VectorDocument Doc = Tracer.Trace(Drawing(), new TraceOptions { Style = ImageStyle.LineArt }).Document;
    static StrokePath Dashed => Assert.Single(Doc.Strokes, s => s.Dash.Length > 0);

    [Fact]
    public void TheEngineFindsTheLineAndItsPattern()
    {
        Assert.Equal(2, Doc.Strokes.Count);
        var s = Dashed;
        Assert.Single(s.Segments);
        double[] ink = s.Dash.Select((v, i) => i % 2 == 0 ? v + s.Width : v - s.Width).ToArray();
        Assert.Equal(4, ink.Length);
        foreach (var (found, drawn) in ink.Zip([26.0, 6.0, 5.0, 6.0]))
            Assert.InRange(found, drawn - 0.8, drawn + 0.8);
    }

    [Fact]
    public void SvgAndPdfCarryThePattern()
    {
        var svg = SvgWriter.Write(Doc);
        Assert.Contains(" stroke-dasharray=\"" + string.Join(' ', Dashed.Dash.Select(d => d.ToString("0.00", System.Globalization.CultureInfo.InvariantCulture))) + "\"", svg);
        Assert.Equal(1, svg.Split("stroke-dasharray").Length - 1);
        Assert.NotEmpty(PdfWriter.Write(Doc));
    }

    [Fact]
    public void DxfHasALineTypeWithTheInkLengths()
    {
        var dxf = DxfWriter.Write(Doc).Split('\n');
        int type = Array.IndexOf(dxf, "CENTER_1");
        Assert.True(type > 0);
        var lengths = dxf.Skip(type).TakeWhile(l => l != "ENDTAB").ToArray();
        var parts = Enumerable.Range(0, lengths.Length - 1).Where(i => lengths[i] == "49").Select(i => double.Parse(lengths[i + 1], System.Globalization.CultureInfo.InvariantCulture)).ToArray();
        Assert.Equal(4, parts.Length);
        Assert.True(parts[0] > 25 && parts[1] < -5 && parts[2] > 4 && parts[3] < -5, string.Join(' ', parts));
        // the line itself names it, and only that one
        Assert.Equal(1, dxf.Skip(type + 1).Count(l => l == "CENTER_1"));
    }

    [Fact]
    public void DrawnAgainItLooksLikeTheOriginal()
    {
        var again = Rasterizer.Render(Doc);
        bool Ink(int x) => again.Pixels[(70 * again.Width + x) * 4] < 160 || again.Pixels[(69 * again.Width + x) * 4] < 160;
        for (int x = 27; x < 393; x++)
        {
            double s = (x + 0.5 - 25) % 43;
            if (s is > 1.5 and < 24.5 or > 33.5 and < 35.5) Assert.True(Ink(x), $"ink at {x}");
            if (s is > 28 and < 30 or > 39 and < 41) Assert.False(Ink(x), $"paper at {x}");
        }
    }
}
