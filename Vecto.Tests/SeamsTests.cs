using System.Xml.Linq;
using Vecto.Cli;
using Vecto.Core;
using Xunit;

namespace Vecto.Tests;

/// <summary>The thin lines under shared borders, against the light lines that programs show between shapes.</summary>
public class SeamsTests
{
    static VectorDocument Doc(params (Rgba32 Color, List<List<CubicBezier>> Loops)[] shapes) => new()
    {
        Width = 40, Height = 20, Palette = shapes.Select(s => new PaletteEntry { Color = s.Color }).ToList(),
        Regions = shapes.Select((s, i) => new RegionPath { PaletteIndex = i, Loops = s.Loops }).ToList(),
    };

    static List<CubicBezier> Path(params Vec2[] points) => points.Select((p, i) => CubicBezier.Line(p, points[(i + 1) % points.Length])).ToList();
    static List<CubicBezier> Back(List<CubicBezier> loop) => loop.AsEnumerable().Reverse().Select(s => s.Reversed()).ToList();

    /// <summary>Two shapes that fill the picture left and right of one line, which they share as traced shapes do.</summary>
    static VectorDocument Neighbours(Rgba32 left, Rgba32 right, Vec2 top, Vec2 bottom)
    {
        var line = CubicBezier.Line(top, bottom);
        return Doc((left, [[CubicBezier.Line(new(0, 0), top), line, CubicBezier.Line(bottom, new(0, 20)), CubicBezier.Line(new(0, 20), new(0, 0))]]),
            (right, [[line.Reversed(), CubicBezier.Line(top, new(40, 0)), CubicBezier.Line(new(40, 0), new(40, 20)), CubicBezier.Line(new(40, 20), bottom)]]));
    }

    static readonly Rgba32 Red = new(200, 0, 0, 255), Blue = new(0, 0, 200, 255);

    [Fact]
    public void The_border_between_neighbours_gets_the_colour_painted_first()
    {
        var doc = Neighbours(Red, Blue, new(20, 0), new(20, 20));
        var border = Assert.Single(Seams.Of(doc));
        Assert.Equal(0, border.PaletteIndex);
        Assert.False(border.Closed);
        Assert.Equal((new Vec2(20, 0), new Vec2(20, 20)), (border.Pieces.Single().P0, border.Pieces.Single().P3));
    }

    [Fact]
    public void A_shape_inside_another_is_ringed_and_edges_of_the_picture_are_not()
    {
        var hole = Path(new(5, 5), new(5, 15), new(15, 15), new(15, 5));
        var doc = Doc((Red, [Path(new(0, 0), new(40, 0), new(40, 20), new(0, 20)), hole]), (Blue, [Back(hole)]));
        var border = Assert.Single(Seams.Of(doc));
        Assert.True(border.Closed);
        Assert.Equal(4, border.Pieces.Count);
        // nothing is under the edge towards an empty hole
        Assert.Empty(Seams.Of(Doc((Red, [Path(new(0, 0), new(40, 0), new(40, 20), new(0, 20)), hole]))));
    }

    [Fact]
    public void Every_shared_border_of_a_traced_picture_is_there_once()
    {
        var doc = Tracer.Trace(SampleGen.Blended(), new TraceOptions()).Document;
        var all = doc.Regions.SelectMany(r => r.Loops).SelectMany(l => l).ToHashSet();
        int shared = all.Count(s => all.Contains(s.Reversed()));
        var seams = Seams.Of(doc).SelectMany(b => b.Pieces).ToList();
        Assert.True(shared > 20, shared + " pieces");
        Assert.Equal(shared, 2 * seams.Count);
        Assert.Equal(seams.Count, seams.Distinct().Count());
        foreach (var border in Seams.Of(doc))
            for (int i = 1; i < border.Pieces.Count; i++) Assert.Equal(border.Pieces[i - 1].P3, border.Pieces[i].P0);
    }

    [Fact]
    public void Only_on_request_and_without_changing_the_shapes()
    {
        var doc = Tracer.Trace(SampleGen.Blended(), new TraceOptions()).Document;
        string plain = SvgWriter.Write(doc), closed = SvgWriter.Write(doc, closed: true);
        Assert.DoesNotContain("under-the-edges", plain);
        int from = closed.IndexOf("<g id=\"under-the-edges\"", StringComparison.Ordinal), to = closed.IndexOf("</g>\n", StringComparison.Ordinal) + 5;
        Assert.Equal(plain, closed[..from] + closed[to..]);
        Assert.Equal(from, plain.IndexOf("<path", StringComparison.Ordinal));   // under everything
        Assert.All(XDocument.Parse(closed).Descendants().Where(e => e.Name.LocalName == "g").Elements(), p => Assert.Equal("non-scaling-stroke", (string?)p.Attribute("vector-effect")));
    }

    [Fact]
    public void A_PDF_viewer_shows_no_light_between_two_dark_shapes()
    {
        Rgba32 dark = new(43, 27, 71, 255), darker = new(76, 43, 107, 255);
        var doc = Neighbours(dark, darker, new(23.3, 0), new(16.6, 20));
        int Lightest(bool closed)
        {
            var file = System.IO.Path.Combine(TestFolder.Sub("seams"), $"{closed}.pdf");
            PdfWriter.Write(doc, file, closed);
            var page = PdfInput.Load(file, 288, "1")[0].Image;
            int most = 0;
            for (int y = 4; y < page.Height - 4; y++)
                for (int x = 4; x < page.Width - 4; x++) most = Math.Max(most, page.GetPixel(x, y).G);
            return most;
        }
        Assert.True(Lightest(false) > 70, "there is a light line without it: " + Lightest(false));
        Assert.InRange(Lightest(true), 43, 48);
    }
}
