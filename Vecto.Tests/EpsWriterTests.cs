using Vecto.Cli;
using Vecto.Core;
using Xunit;

namespace Vecto.Tests;

/// <summary>EPS is the drawing of the PDF with a PostScript frame around it.</summary>
public class EpsWriterTests
{
    static VectorDocument Trace(RasterImage picture) => Tracer.Trace(picture, new TraceOptions()).Document;

    [Fact]
    public void Frame_SaysHowLargeItIsAndEndsProperly()
    {
        var doc = Trace(SampleGen.Blended());
        var eps = EpsWriter.Write(doc);
        Assert.StartsWith("%!PS-Adobe-3.0 EPSF-3.0\n%%BoundingBox: 0 0 " + FormattableString.Invariant($"{doc.Width} {doc.Height}\n"), eps);
        Assert.EndsWith("grestore\nend\nshowpage\n%%EOF\n", eps);
        Assert.Contains("%%LanguageLevel: 2\n", eps);
        Assert.Contains(PdfWriter.Content(doc, closed: false), eps);
        Assert.Contains(PdfWriter.Content(doc, closed: true), EpsWriter.Write(doc, closed: true));
        Assert.All(eps, c => Assert.True(c is '\n' or >= ' ' and <= '~', "plain ASCII with one kind of line end"));
    }

    [Fact]
    public void RealSize_IsInPoints()
    {
        var eps = EpsWriter.Write(Sizing.Sized(Trace(SampleGen.Blended()), 25.4, LengthUnit.Millimeter));
        Assert.Contains("%%BoundingBox: 0 0 72 ", eps);
        Assert.Contains("%%HiResBoundingBox: 0 0 72 ", eps);
    }

    [Fact]
    public void Fade_IsAPatternOfLevel3_AndNoLineIsTooLong()
    {
        var picture = new RasterImage(160, 60);
        for (int y = 0; y < 60; y++)
            for (int x = 0; x < 160; x++)
                picture.SetPixel(x, y, new Rgba32((byte)(x + 40), 60, (byte)(220 - x), 255));
        var doc = Trace(picture);
        Assert.Contains(doc.Palette, p => p.Gradient != null);
        var eps = EpsWriter.Write(doc);
        Assert.Contains("%%LanguageLevel: 3\n", eps);
        Assert.Contains("makepattern def\n", eps);
        Assert.True(eps.IndexOf("/P1\n", StringComparison.Ordinal) < eps.IndexOf("/P1 scn", StringComparison.Ordinal), "a pattern is defined before it is used");
        Assert.All(eps.Split('\n'), line => Assert.True(line.Length <= 255, line));
    }
}
