using Vecto.Core;

namespace Vecto.Tests;

public class RecolorTests
{
    static readonly Rgba32 White = new(255, 255, 255, 255), Red = new(220, 40, 40, 255), Blue = new(20, 60, 200, 255), Green = new(30, 160, 70, 255);

    static RasterImage Make(int w, int h, Func<int, int, Rgba32> f)
    {
        var img = new RasterImage(w, h);
        for (int y = 0; y < h; y++)
            for (int x = 0; x < w; x++)
                img.SetPixel(x, y, f(x, y));
        return img;
    }

    /// <summary>On white: a red ring with a white hole, a blue square that touches a green one.</summary>
    static VectorDocument Drawing() => Tracer.Trace(Make(200, 120, (x, y) =>
    {
        double d = Math.Sqrt((x - 50.0) * (x - 50.0) + (y - 60.0) * (y - 60.0));
        if (d is < 40 and >= 20) return Red;
        if (y is >= 30 and < 90 && x is >= 110 and < 180) return x < 145 ? Blue : Green;
        return White;
    }), new TraceOptions()).Document;

    static Rgba32 At(VectorDocument doc, int x, int y) => Rasterizer.Render(doc).GetPixel(x, y);
    static int Colors(VectorDocument doc) => doc.Palette.Count;

    [Fact]
    public void The_background_goes_and_the_hole_stays_until_asked()
    {
        var doc = Drawing();
        Assert.Equal(White, doc.Palette[Recolor.Background(doc)!.Value].Color);
        Assert.Equal(1, Recolor.Enclosed(doc));

        var open = Recolor.WithoutBackground(doc);
        Assert.Equal(0, At(open, 3, 3).A);
        Assert.Equal(White, At(open, 50, 60));
        Assert.Equal(Red, At(open, 20, 60));
        Assert.Equal(4, Colors(open));

        var all = Recolor.WithoutBackground(doc, enclosed: true);
        Assert.Equal(0, At(all, 50, 60).A);
        Assert.Equal(Red, At(all, 20, 60));
        Assert.Equal(3, Colors(all));
        Assert.DoesNotContain("#ffffff", SvgWriter.Write(all));
    }

    [Fact]
    public void No_background_where_no_colour_holds_most_of_the_edge()
    {
        var stripes = Tracer.Trace(Make(90, 60, (x, _) => x < 30 ? Red : x < 60 ? Blue : Green), new TraceOptions()).Document;
        Assert.Null(Recolor.Background(stripes));
        Assert.Same(stripes, Recolor.WithoutBackground(stripes));
    }

    [Fact]
    public void Neighbours_in_one_colour_become_one_shape()
    {
        var doc = Drawing();
        var joined = Recolor.Apply(doc, new ColorChange(Green, Blue));
        Assert.Equal(doc.Regions.Count - 1, joined.Regions.Count);
        Assert.Equal(Colors(doc) - 1, Colors(joined));
        var square = Assert.Single(joined.Regions, r => joined.Palette[r.PaletteIndex].Color == Blue);
        Assert.Single(square.Loops);
        Assert.Equal(70 * 60, square.Area);
        Assert.Equal(square.Area, joined.Palette[square.PaletteIndex].PixelCount);
        // nothing of the old border: also not as a faint line
        for (int x = 115; x < 175; x++) Assert.Equal(Blue, At(joined, x, 60));
    }

    [Fact]
    public void Everything_in_one_colour_is_the_sheet()
    {
        var doc = Drawing();
        var one = Recolor.Apply(doc, [new(Red, White), new(Blue, White), new(Green, White)]);
        var sheet = Assert.Single(one.Regions);
        Assert.Single(sheet.Loops);
        Assert.Equal(200 * 120, sheet.Area);
    }

    [Fact]
    public void One_area_changes_and_its_twin_does_not()
    {
        var doc = Drawing();
        var hole = Recolor.Apply(doc, new ColorChange(White, Green, new Vec2(50, 60)));
        Assert.Equal(Green, At(hole, 50, 60));
        Assert.Equal(White, At(hole, 3, 3));
        Assert.Equal(Colors(doc), Colors(hole));

        var pink = new Rgba32(255, 150, 180, 255);
        var added = Recolor.Apply(doc, new ColorChange(White, pink, new Vec2(50, 60)));
        Assert.Equal(pink, At(added, 50, 60));
        Assert.Equal(Colors(doc) + 1, Colors(added));

        var gone = Recolor.Apply(doc, new ColorChange(White, null, new Vec2(50, 60)));
        Assert.Equal(0, At(gone, 50, 60).A);
        Assert.Equal(White, At(gone, 3, 3));
    }

    [Fact]
    public void A_change_finds_its_colour_again_in_a_new_trace_or_does_nothing()
    {
        var doc = Drawing();
        var almost = new Rgba32(222, 43, 38, 255);
        Assert.Equal(Blue, At(Recolor.Apply(doc, new ColorChange(almost, Blue)), 20, 60));
        var strange = new Rgba32(250, 220, 0, 255);
        Assert.Same(doc, Recolor.Apply(doc, new ColorChange(strange, Blue)));
        // the place is there, but another colour is on it now
        Assert.Same(doc, Recolor.Apply(doc, new ColorChange(Red, Blue, new Vec2(3, 3))));
    }

    [Fact]
    public void A_new_colour_takes_the_place_of_the_old_one()
    {
        var doc = Drawing();
        int red = doc.Palette.FindIndex(p => p.Color == Red);
        var yellow = new Rgba32(250, 220, 0, 255);
        var changed = Recolor.Apply(doc, new ColorChange(Red, yellow));
        Assert.Equal(yellow, changed.Palette[red].Color);
        Assert.Equal(doc.Palette.Select(p => p.PixelCount), changed.Palette.Select(p => p.PixelCount));
        Assert.Equal(yellow, At(changed, 20, 60));
    }

    [Fact]
    public void A_gradient_can_become_flat_or_go()
    {
        var doc = Tracer.Trace(Make(200, 120, (x, y) => x is >= 20 and < 180 && y is >= 20 and < 100
            ? new Rgba32((byte)(40 + x), 60, (byte)(230 - x), 255) : White), new TraceOptions()).Document;
        var fade = Assert.Single(doc.Palette, p => p.Gradient != null);
        var flat = Recolor.Apply(doc, new ColorChange(fade.Color, Green));
        Assert.All(flat.Palette, p => Assert.Null(p.Gradient));
        Assert.Equal(Green, At(flat, 40, 60));
        Assert.DoesNotContain("Gradient", SvgWriter.Write(Recolor.Apply(doc, new ColorChange(fade.Color, null))));
    }

    [Fact]
    public void Lines_of_a_drawing_change_too()
    {
        var black = new Rgba32(0, 0, 0, 255);
        var doc = Tracer.Trace(Make(300, 200, (x, y) => (y is >= 99 and < 102 && x is >= 30 and < 270) || (x is >= 149 and < 152 && y is >= 20 and < 180) ? black : White),
            new TraceOptions { Style = ImageStyle.LineArt }).Document;
        Assert.NotEmpty(doc.Strokes);
        var ink = doc.Palette[doc.Strokes[0].PaletteIndex].Color;
        var (region, stroke) = Recolor.Find(doc, new Vec2(80, 101.5));
        Assert.Null(region);
        var one = Recolor.Apply(doc, new ColorChange(ink, Red, new Vec2(80, 101.5)));
        Assert.Single(one.Strokes, s => one.Palette[s.PaletteIndex].Color == Red);
        Assert.Equal(stroke!.Segments, one.Strokes.Single(s => one.Palette[s.PaletteIndex].Color == Red).Segments);
        Assert.All(Recolor.Apply(doc, new ColorChange(ink, Red)).Strokes, s => Assert.Equal(doc.Strokes[0].Width, s.Width, 1));
        Assert.Empty(Recolor.Apply(doc, new ColorChange(ink, null)).Strokes);
        var bare = Recolor.WithoutBackground(doc, enclosed: true);
        Assert.Empty(bare.Regions);
        Assert.Equal(doc.Strokes.Count, bare.Strokes.Count);
    }

    /// <summary>Shapes that touch in single points, and shapes inside shapes: the joined drawing looks exactly like the painted one.</summary>
    [Theory]
    [InlineData(1)]
    [InlineData(2)]
    [InlineData(3)]
    public void Joined_shapes_look_like_painted_ones(int seed)
    {
        var random = new Random(seed);
        Rgba32[] paint = [White, Red, Blue, Green];
        var tiles = Enumerable.Range(0, 12 * 8).Select(_ => paint[random.Next(4)]).ToArray();
        var doc = Tracer.Trace(Make(240, 160, (x, y) => tiles[y / 20 * 12 + x / 20]), new TraceOptions()).Document;
        var joined = Recolor.Apply(doc, new ColorChange(Green, Red));
        var painted = new VectorDocument
        {
            Width = doc.Width, Height = doc.Height, Regions = doc.Regions,
            Palette = doc.Palette.Select(p => p.Color == Green ? new PaletteEntry { Color = Red } : p).ToList(),
        };
        Assert.True(joined.Regions.Count < doc.Regions.Count);
        Assert.Equal(Rasterizer.Render(painted).Pixels, Rasterizer.Render(joined).Pixels);
        Assert.Equal(doc.Regions.Sum(r => r.Area), joined.Regions.Sum(r => r.Area));
    }
}
