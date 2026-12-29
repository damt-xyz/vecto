namespace Vecto.Core;

/// <summary>
/// A change of the user's own to a finished drawing: one colour, or only the area at one point, gets another colour or none.
/// It names what it means by colour and place and not by number, so it can be repeated on a new drawing of the same picture.
/// </summary>
/// <param name="To">The new colour, or null to take it away.</param>
/// <param name="At">Only the area here, in picture coordinates; null for the colour wherever it is.</param>
public sealed record ColorChange(Rgba32 From, Rgba32? To, Vec2? At = null);

/// <summary>
/// Works on the drawing and not on the picture. Because neighbours share every point of their border, taking a shape away
/// leaves a clean edge without a rim of the old colour, and shapes that get the same colour become one shape.
/// </summary>
public static class Recolor
{
    /// <summary>How far apart two colours may be (Oklab) to count as the same one after the picture was traced again.</summary>
    const double Alike = 0.05;
    /// <summary>A background holds at least this share of the picture's edge.</summary>
    const double BackgroundShare = 0.5;

    /// <summary>The colour behind everything: the one along most of the picture's edge. Null when none is.</summary>
    public static int? Background(VectorDocument doc)
    {
        var along = new double[doc.Palette.Count];
        foreach (var region in doc.Regions)
            along[region.PaletteIndex] += AlongEdge(doc, region);
        int best = -1;
        for (int i = 0; i < along.Length; i++)
            if (along[i] > 0 && (best < 0 || along[i] > along[best])) best = i;
        return best >= 0 && along[best] >= BackgroundShare * 2 * (doc.Width + doc.Height) ? best : null;
    }

    /// <summary>Areas in the colour of the background that do not reach the edge: the hole of an O, or white paint on a badge.</summary>
    public static int Enclosed(VectorDocument doc) =>
        Background(doc) is { } b ? doc.Regions.Count(r => r.PaletteIndex == b && AlongEdge(doc, r) == 0) : 0;

    /// <param name="enclosed">Take away the areas in the same colour inside the drawing as well.</param>
    public static VectorDocument WithoutBackground(VectorDocument doc, bool enclosed = false)
    {
        if (Background(doc) is not { } b) return doc;
        return Tidy(doc, doc.Palette, doc.Regions.Where(r => r.PaletteIndex != b || (!enclosed && AlongEdge(doc, r) == 0)).ToList(), doc.Strokes);
    }

    public static VectorDocument Apply(VectorDocument doc, IEnumerable<ColorChange> changes) => changes.Aggregate(doc, Apply);

    /// <summary>The drawing with the change, or the same drawing when there is nothing it could mean.</summary>
    public static VectorDocument Apply(VectorDocument doc, ColorChange change)
    {
        bool Meant(int index) => IsAlike(doc.Palette[index].Color, change.From);
        var regions = new HashSet<RegionPath>(ReferenceEqualityComparer.Instance);
        var strokes = new HashSet<StrokePath>(ReferenceEqualityComparer.Instance);
        if (change.At is { } at)
        {
            var (region, stroke) = Find(doc, at);
            if (stroke != null && Meant(stroke.PaletteIndex)) strokes.Add(stroke);
            else if (region != null && Meant(region.PaletteIndex)) regions.Add(region);
        }
        else if (Nearest(doc, change.From) is { } index)
        {
            regions.UnionWith(doc.Regions.Where(r => r.PaletteIndex == index));
            strokes.UnionWith(doc.Strokes.Where(s => s.PaletteIndex == index));
        }
        if (regions.Count + strokes.Count == 0) return doc;

        if (change.To is not { } to)
            return Tidy(doc, doc.Palette, doc.Regions.Where(r => !regions.Contains(r)).ToList(), doc.Strokes.Where(s => !strokes.Contains(s)).ToList());

        var palette = doc.Palette.ToList();
        int target = palette.FindIndex(p => p.Gradient == null && p.Color == to);
        if (target < 0)
        {
            // in the place of the old one, so that the row of colours keeps its order
            int old = regions.Count > 0 ? regions.First().PaletteIndex : strokes.First().PaletteIndex;
            bool all = doc.Regions.All(r => r.PaletteIndex != old || regions.Contains(r)) && doc.Strokes.All(s => s.PaletteIndex != old || strokes.Contains(s));
            target = all ? old : palette.Count;
            var entry = new PaletteEntry { Color = to };
            if (target == old) palette[old] = entry;
            else palette.Add(entry);
        }
        var painted = doc.Regions.Select(r => regions.Contains(r) ? new RegionPath { PaletteIndex = target, Area = r.Area, Loops = r.Loops } : r).ToList();
        return Tidy(doc, palette, Joined(painted, target),
            doc.Strokes.Select(s => !strokes.Contains(s) ? s : new StrokePath
            {
                PaletteIndex = target, Width = s.Width, Closed = s.Closed, Segments = s.Segments, Dash = s.Dash, DashOffset = s.DashOffset,
            }).ToList());
    }

    static bool IsAlike(Rgba32 a, Rgba32 b) => Distance(a, b) <= Alike * Alike;

    static float Distance(Rgba32 a, Rgba32 b) => Oklab.DistSq(Oklab.FromRgb(a.R, a.G, a.B), Oklab.FromRgb(b.R, b.G, b.B));

    static int? Nearest(VectorDocument doc, Rgba32 color)
    {
        int best = -1;
        for (int i = 0; i < doc.Palette.Count; i++)
            if (best < 0 || Distance(doc.Palette[i].Color, color) < Distance(doc.Palette[best].Color, color)) best = i;
        return best >= 0 && IsAlike(doc.Palette[best].Color, color) ? best : null;
    }

    /// <summary>What is painted at a point, the topmost first; both null where nothing is.</summary>
    public static (RegionPath? Region, StrokePath? Stroke) Find(VectorDocument doc, Vec2 at)
    {
        for (int i = doc.Strokes.Count - 1; i >= 0; i--)
        {
            // a thin line is hard to hit: two pixels of room
            double reach = doc.Strokes[i].Width / 2 + 2;
            var previous = doc.Strokes[i].Segments[0].P0;
            foreach (var p in doc.Strokes[i].Segments.SelectMany(Flat))
            {
                if (FromLine(at, previous, p) <= reach) return (null, doc.Strokes[i]);
                previous = p;
            }
        }
        for (int i = doc.Regions.Count - 1; i >= 0; i--)
            if (Holds(doc.Regions[i], at)) return (doc.Regions[i], null);
        return (null, null);
    }

    const int Steps = 12;

    static IEnumerable<Vec2> Flat(CubicBezier s)
    {
        if (s.IsLine()) yield return s.P3;
        else
            for (int i = 1; i <= Steps; i++) yield return i == Steps ? s.P3 : s.Eval(i / (double)Steps);
    }

    static double FromLine(Vec2 p, Vec2 a, Vec2 b)
    {
        var ab = b - a;
        double t = ab.LengthSq < 1e-12 ? 0 : Math.Clamp((p - a).Dot(ab) / ab.LengthSq, 0, 1);
        return (p - (a + ab * t)).Length;
    }

    /// <summary>Nonzero winding, as the drawing is filled.</summary>
    static bool Holds(RegionPath region, Vec2 p)
    {
        int winding = 0;
        foreach (var loop in region.Loops)
        {
            if (loop.Count == 0) continue;
            var a = loop[0].P0;
            foreach (var s in loop)
            {
                // a curve stays within its control points: most are above, below or left of the point
                double low = Math.Min(Math.Min(s.P0.Y, s.P1.Y), Math.Min(s.P2.Y, s.P3.Y)), high = Math.Max(Math.Max(s.P0.Y, s.P1.Y), Math.Max(s.P2.Y, s.P3.Y));
                if (p.Y < low || p.Y > high || Math.Max(Math.Max(s.P0.X, s.P1.X), Math.Max(s.P2.X, s.P3.X)) < p.X)
                {
                    a = s.P3;
                    continue;
                }
                foreach (var b in Flat(s))
                {
                    if (a.Y <= p.Y != b.Y <= p.Y && a.X + (p.Y - a.Y) / (b.Y - a.Y) * (b.X - a.X) > p.X) winding += b.Y > a.Y ? 1 : -1;
                    a = b;
                }
            }
        }
        return winding != 0;
    }

    static double AlongEdge(VectorDocument doc, RegionPath region)
    {
        double sum = 0;
        foreach (var s in region.Loops.SelectMany(l => l))
        {
            bool On(double a, double b, double edge) => Math.Abs(a - edge) < 0.01 && Math.Abs(b - edge) < 0.01;
            if (On(s.P0.X, s.P3.X, 0) || On(s.P0.X, s.P3.X, doc.Width) || On(s.P0.Y, s.P3.Y, 0) || On(s.P0.Y, s.P3.Y, doc.Height)) sum += (s.P3 - s.P0).Length;
        }
        return sum;
    }

    /// <summary>Neighbours in this colour become one region: the borders between them, walked once each way, go.</summary>
    static List<RegionPath> Joined(List<RegionPath> regions, int color)
    {
        var same = regions.Where(r => r.PaletteIndex == color).ToList();
        if (same.Count < 2) return regions;

        // every piece of border, and who walks it
        var walks = new Dictionary<CubicBezier, int>();
        var group = Enumerable.Range(0, same.Count).ToArray();
        int Root(int i) => group[i] == i ? i : group[i] = Root(group[i]);
        for (int r = 0; r < same.Count; r++)
            foreach (var s in same[r].Loops.SelectMany(l => l)) walks[s] = r;
        for (int r = 0; r < same.Count; r++)
            foreach (var s in same[r].Loops.SelectMany(l => l))
                if (walks.TryGetValue(s.Reversed(), out int other)) group[Root(r)] = Root(other);

        var result = regions.Where(r => r.PaletteIndex != color).ToList();
        foreach (var members in Enumerable.Range(0, same.Count).GroupBy(Root).Select(g => g.Select(i => same[i]).ToList()))
        {
            // a line one pixel wide can have both sides in the same place: it paints nothing, and nothing would be joined to it
            if (members.Count == 1 && members[0].Loops.SelectMany(l => l).All(s => walks.TryGetValue(s.Reversed(), out int r) && same[r] == members[0])) continue;
            var loops = members.Count == 1 ? null : Linked(members.SelectMany(m => m.Loops).SelectMany(l => l).Where(s => !walks.ContainsKey(s.Reversed())).ToList());
            if (loops == null) result.AddRange(members);   // one alone, or borders that do not close: better two shapes than a broken one
            else result.Add(new RegionPath { PaletteIndex = color, Area = members.Sum(m => m.Area), Loops = loops });
        }
        return result;
    }

    /// <summary>Puts pieces of border back into closed loops; null if they are none.</summary>
    static List<List<CubicBezier>>? Linked(List<CubicBezier> pieces)
    {
        var from = pieces.GroupBy(s => s.P0).ToDictionary(g => g.Key, g => g.ToList());
        var loops = new List<List<CubicBezier>>();
        foreach (var first in pieces)
        {
            if (!Take(first)) continue;
            var loop = new List<CubicBezier> { first };
            while (loop[^1].P3 != first.P0)
            {
                if (!from.TryGetValue(loop[^1].P3, out var next) || next.Count == 0) return null;
                // where loops touch, the sharpest turn keeps them apart
                var last = loop[^1];
                var way = next.MaxBy(s => Turn(last, s));
                Take(way);
                loop.Add(way);
            }
            loops.Add(loop);
        }
        return loops;

        bool Take(CubicBezier s) => from[s.P0].Remove(s);
    }

    /// <summary>The turn from one piece into the next, from -π (sharp left) to π.</summary>
    static double Turn(CubicBezier a, CubicBezier b)
    {
        Vec2 First(params Vec2[] ways) => ways.FirstOrDefault(w => w.LengthSq > 1e-12);
        var into = First(a.P3 - a.P2, a.P3 - a.P1, a.P3 - a.P0);
        var on = First(b.P1 - b.P0, b.P2 - b.P0, b.P3 - b.P0);
        return Math.Atan2(into.X * on.Y - into.Y * on.X, into.Dot(on));
    }

    /// <summary>Only colours that are still used, with what they cover now, and the largest areas first.</summary>
    static VectorDocument Tidy(VectorDocument doc, List<PaletteEntry> palette, List<RegionPath> regions, List<StrokePath> strokes)
    {
        var area = new int[palette.Count];
        var place = new int[palette.Count];
        Array.Fill(place, -1);
        foreach (var r in regions)
        {
            area[r.PaletteIndex] += r.Area;
            place[r.PaletteIndex] = 0;
        }
        foreach (var s in strokes) place[s.PaletteIndex] = 0;
        var kept = new List<PaletteEntry>();
        for (int i = 0; i < palette.Count; i++)
        {
            if (place[i] < 0) continue;
            place[i] = kept.Count;
            kept.Add(new PaletteEntry { Color = palette[i].Color, Gradient = palette[i].Gradient, PixelCount = area[i] > 0 ? area[i] : palette[i].PixelCount });
        }
        return new VectorDocument
        {
            Width = doc.Width, Height = doc.Height, Palette = kept,
            Regions = regions.OrderByDescending(r => r.Area).Select(r => new RegionPath { PaletteIndex = place[r.PaletteIndex], Area = r.Area, Loops = r.Loops }).ToList(),
            Strokes = strokes.Select(s => new StrokePath
            {
                PaletteIndex = place[s.PaletteIndex], Width = s.Width, Closed = s.Closed, Segments = s.Segments, Dash = s.Dash, DashOffset = s.DashOffset,
            }).ToList(),
        };
    }
}
