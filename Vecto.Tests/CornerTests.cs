using Vecto.Core;
using Xunit;
using Xunit.Abstractions;

namespace Vecto.Tests;

/// <summary>
/// Structural corner stage (CornerPolygon): thin-bar ends keep both corners and a straight end,
/// circles and shallow staircases get none, narrow rounded tips stay round while true acute
/// wedges stay sharp. Inputs are anti-aliased (8×8 supersampled).
/// </summary>
public class CornerTests
{
    readonly ITestOutputHelper _out;
    public CornerTests(ITestOutputHelper output) => _out = output;

    static readonly Rgba32 White = new(255, 255, 255, 255);
    static readonly Rgba32 Ink = new(30, 40, 160, 255);

    /// <summary>Two inferred colours: the AA ramp is split at its midpoint like real input.</summary>
    static TraceOptions Options => new() { MaxColors = 2 };

    static RasterImage Render(int size, Func<double, double, bool> inside)
    {
        var img = new RasterImage(size, size);
        for (int y = 0; y < size; y++)
            for (int x = 0; x < size; x++)
            {
                int hit = 0;
                for (int sy = 0; sy < 8; sy++)
                    for (int sx = 0; sx < 8; sx++)
                        if (inside(x + (sx + 0.5) / 8, y + (sy + 0.5) / 8)) hit++;
                double f = hit / 64.0;
                byte Mix(byte a, byte b) => (byte)Math.Round(a * f + b * (1 - f));
                img.SetPixel(x, y, new Rgba32(Mix(Ink.R, White.R), Mix(Ink.G, White.G), Mix(Ink.B, White.B), 255));
            }
        return img;
    }

    /// <summary>Outer loop of the ink region (the darker palette entry).</summary>
    static List<CubicBezier> InkLoop(VectorDocument doc)
    {
        var region = doc.Regions.Single(r => doc.Palette[r.PaletteIndex].Color.R < 128);
        return region.Loops[0];
    }

    /// <summary>Joins where the tangent turns by more than 30° — the corners of the fitted path.</summary>
    static List<Vec2> SharpJoins(List<CubicBezier> loop)
    {
        var joins = new List<Vec2>();
        for (int i = 0; i < loop.Count; i++)
        {
            var a = loop[i];
            var b = loop[(i + 1) % loop.Count];
            var tIn = -Tangent(a.P3, a.P2, a.P1, a.P0);
            var tOut = Tangent(b.P0, b.P1, b.P2, b.P3);
            double cos = Math.Clamp(tIn.Dot(tOut), -1, 1);
            if (Math.Acos(cos) * 180 / Math.PI > 30) joins.Add(b.P0);
        }
        return joins;

        static Vec2 Tangent(Vec2 p, Vec2 q1, Vec2 q2, Vec2 q3)
        {
            foreach (var q in new[] { q1, q2, q3 })
                if (q.DistSq(p) > 1e-8) return (q - p).Normalized();
            return new Vec2(0, 0);
        }
    }

    static (RasterImage Img, Vec2[] Corners) Bar(double cx, double cy, double length, double width, double deg)
    {
        double t = deg * Math.PI / 180;
        var u = new Vec2(Math.Cos(t), Math.Sin(t));
        var v = new Vec2(-u.Y, u.X);
        var c = new Vec2(cx, cy);
        var img = Render(128, (x, y) =>
        {
            var d = new Vec2(x, y) - c;
            return Math.Abs(d.Dot(u)) <= length / 2 && Math.Abs(d.Dot(v)) <= width / 2;
        });
        var corners = new[]
        {
            c + u * (length / 2) + v * (width / 2), c + u * (length / 2) - v * (width / 2),
            c - u * (length / 2) + v * (width / 2), c - u * (length / 2) - v * (width / 2),
        };
        return (img, corners);
    }

    [Theory]
    [InlineData(0)]
    [InlineData(15)]
    [InlineData(30)]
    [InlineData(45)]
    [InlineData(60)]
    [InlineData(75)]
    [InlineData(90)]
    public void ThreePxBar_BothEndCornersSurvive_EndsStraight(int deg)
    {
        // Where the bar lies between the pixels decides the borderline cases (over 140 bars about
        // one in twenty loses an end corner), so one of four positions may fail.
        (double X, double Y)[] centres = [(64.3, 63.8), (64.05, 64.4), (63.7, 63.55), (64.6, 64.15)];
        var problems = centres.Select(c => EndProblem(c.X, c.Y, deg)).Where(p => p != null).ToList();
        foreach (var p in problems) _out.WriteLine(p!);
        Assert.True(problems.Count <= 1, string.Join("; ", problems));
    }

    /// <summary>What is wrong with the ends of a traced 3-px bar, or null.</summary>
    static string? EndProblem(double cx, double cy, int deg)
    {
        var (img, truth) = Bar(cx, cy, 40, 3, deg);
        var loop = InkLoop(Tracer.Trace(img, Options).Document);
        var joins = SharpJoins(loop);
        foreach (var corner in truth)
        {
            double best = joins.Count == 0 ? double.MaxValue : joins.Min(j => Math.Sqrt(j.DistSq(corner)));
            if (best > 1.0) return $"{deg}° at {cx},{cy}: no corner within 1 px of ({corner.X:0.00},{corner.Y:0.00}) (nearest {best:0.00})";
        }
        // each short end is one straight segment between its two corners
        foreach (var (a, b) in new[] { (truth[0], truth[1]), (truth[2], truth[3]) })
        {
            bool straightEnd = loop.Any(s =>
                s.IsLine(0.05) &&
                ((s.P0.DistSq(a) <= 1 && s.P3.DistSq(b) <= 1) || (s.P0.DistSq(b) <= 1 && s.P3.DistSq(a) <= 1)));
            if (!straightEnd) return $"{deg}° at {cx},{cy}: end ({a.X:0.0},{a.Y:0.0})-({b.X:0.0},{b.Y:0.0}) is not one straight segment";
        }
        return null;
    }

    [Theory]
    [InlineData(4)]
    [InlineData(8)]
    [InlineData(12)]
    [InlineData(20)]
    public void Circle_NoCorners(int radius)
    {
        var img = Render(128, (x, y) => (x - 63.7) * (x - 63.7) + (y - 64.2) * (y - 64.2) <= radius * radius);
        var loop = InkLoop(Tracer.Trace(img, Options).Document);
        var joins = SharpJoins(loop);
        Assert.True(joins.Count == 0, $"r={radius}: {joins.Count} corners, e.g. ({joins.FirstOrDefault().X:0.0},{joins.FirstOrDefault().Y:0.0})");
    }

    [Fact]
    public void ShallowBar_NoCornersOnLongSides()
    {
        var (img, truth) = Bar(64.2, 63.6, 90, 5, 7);
        var loop = InkLoop(Tracer.Trace(img, Options).Document);
        var joins = SharpJoins(loop);
        _out.WriteLine(string.Join(" ", joins.Select(j => $"({j.X:0.00},{j.Y:0.00})")));
        foreach (var j in joins)
            Assert.True(truth.Min(c => Math.Sqrt(j.DistSq(c))) <= 1.5,
                $"corner at ({j.X:0.0},{j.Y:0.0}) is on a long side, not at a bar corner");
        Assert.True(joins.Count <= 4, $"{joins.Count} corners");
    }

    /// <summary>
    /// A tapered stripe (convex hull of a 1-px tip disk and a 7-px base disk, ~23° taper) — the
    /// low-resolution rocket stripe: the tip is round, not one acute corner.
    /// </summary>
    [Fact]
    public void TaperedStripe_RoundedTip_NoCorner()
    {
        var tip = new Vec2(82.3, 44.6);
        var tail = new Vec2(58.0, 62.2);
        const double rTip = 1, rTail = 7;
        var axis = tail - tip;
        var img = Render(128, (x, y) =>
        {
            var p = new Vec2(x, y);
            // inside iff some disk along the axis (radius interpolated) holds p; the excess
            // |p − c(t)| − r(t) is convex in t, so a ternary search finds its minimum
            double lo = 0, hi = 1;
            for (int i = 0; i < 40; i++)
            {
                double m1 = lo + (hi - lo) / 3, m2 = hi - (hi - lo) / 3;
                if (Excess(m1) < Excess(m2)) hi = m2; else lo = m1;
            }
            return Excess((lo + hi) / 2) <= 0;

            double Excess(double t) => Math.Sqrt(p.DistSq(tip + axis * t)) - (rTip + (rTail - rTip) * t);
        });
        var loop = InkLoop(Tracer.Trace(img, Options).Document);
        var joins = SharpJoins(loop);
        var end = tip - axis.Normalized() * rTip;
        _out.WriteLine($"{loop.Count} segs, joins " + string.Join(" ", joins.Select(j => $"({j.X:0.00},{j.Y:0.00})")));
        Assert.DoesNotContain(joins, j => Math.Sqrt(j.DistSq(end)) <= 4);
    }

    /// <summary>A true acute wedge (30° tip, straight sides): the tip stays one sharp corner.</summary>
    [Fact]
    public void AcuteWedge_TipStaysSharp()
    {
        var apex = new Vec2(84.3, 40.7);
        var dir = new Vec2(-0.8, 0.6);   // into the wedge
        double half = 15 * Math.PI / 180;
        var a = apex + Rotate(dir, half) * 40;
        var b = apex + Rotate(dir, -half) * 40;
        var img = Render(128, (x, y) =>
        {
            var p = new Vec2(x, y);
            double s1 = Side(apex, a, p), s2 = Side(a, b, p), s3 = Side(b, apex, p);
            return (s1 >= 0 && s2 >= 0 && s3 >= 0) || (s1 <= 0 && s2 <= 0 && s3 <= 0);
        });
        var loop = InkLoop(Tracer.Trace(img, Options).Document);
        var joins = SharpJoins(loop);
        _out.WriteLine($"{loop.Count} segs, joins " + string.Join(" ", joins.Select(j => $"({j.X:0.00},{j.Y:0.00})")));
        double best = joins.Count == 0 ? double.MaxValue : joins.Min(j => Math.Sqrt(j.DistSq(apex)));
        Assert.True(best <= 1.0, $"no corner within 1 px of the apex (nearest {best:0.00})");
        Assert.Equal(1, joins.Count(j => Math.Sqrt(j.DistSq(apex)) <= 4));

        static Vec2 Rotate(Vec2 v, double t) => new(v.X * Math.Cos(t) - v.Y * Math.Sin(t), v.X * Math.Sin(t) + v.Y * Math.Cos(t));
        // the triangle apex → a → b winds one way; same-sign cross products mean inside
        static double Side(Vec2 p0, Vec2 p1, Vec2 q) => (p1.X - p0.X) * (q.Y - p0.Y) - (p1.Y - p0.Y) * (q.X - p0.X);
    }

    /// <summary>
    /// A wide bar whose long edges wave block by block like JPEG ringing (sub-pixel shift per 8×8
    /// block, plus block-wise colour noise so the input is flagged noisy): each long edge comes out
    /// as one straight line segment between its two corners.
    /// </summary>
    [Fact]
    public void NoisyBarEdge_IsOneStraightSegment()
    {
        var rnd = new Random(7);
        var wave = new double[16, 16];
        var tint = new int[16, 16];
        for (int by = 0; by < 16; by++)
            for (int bx = 0; bx < 16; bx++)
            {
                wave[bx, by] = rnd.NextDouble() * 0.5 - 0.25;
                tint[bx, by] = rnd.Next(-6, 7);
            }
        double t = 8 * Math.PI / 180;
        var u = new Vec2(Math.Cos(t), Math.Sin(t));
        var v = new Vec2(-u.Y, u.X);
        var c = new Vec2(64.3, 63.8);
        const double length = 90, width = 36;
        var clean = Render(128, (x, y) =>
        {
            var d = new Vec2(x, y) - c;
            return Math.Abs(d.Dot(u)) <= length / 2 && Math.Abs(d.Dot(v)) <= width / 2 + wave[(int)x / 8, (int)y / 8];
        });
        // blocks the edge crosses ring across their whole area, like quantised DCT blocks
        var edgeBlock = new bool[16, 16];
        for (int y = 0; y < 128; y++)
            for (int x = 0; x < 128; x++)
                if (clean.GetPixel(x, y).R != clean.GetPixel(x / 8 * 8, y / 8 * 8).R) edgeBlock[x / 8, y / 8] = true;
        var img = new RasterImage(128, 128);
        for (int y = 0; y < 128; y++)
            for (int x = 0; x < 128; x++)
            {
                var q = clean.GetPixel(x, y);
                int k = tint[x / 8, y / 8]
                    + (edgeBlock[x / 8, y / 8] ? (int)Math.Round(5 * Math.Cos(Math.PI * (x % 8 + 0.5) / 4) * Math.Cos(Math.PI * (y % 8 + 0.5) / 4)) : 0);
                img.SetPixel(x, y, new Rgba32((byte)Math.Clamp(q.R + k, 0, 255), (byte)Math.Clamp(q.G + k, 0, 255),
                    (byte)Math.Clamp(q.B + k, 0, 255), 255));
            }
        var res = Tracer.Trace(img, Options);
        _out.WriteLine($"noise share {res.Diagnostics.Params.NoiseShare:0.000}");
        Assert.True(res.Diagnostics.Params.Noisy, "test input must take the noisy (JPEG) path");
        var loop = InkLoop(res.Document);
        _out.WriteLine($"{loop.Count} segs, joins " + string.Join(" ", SharpJoins(loop).Select(j => $"({j.X:0.00},{j.Y:0.00})")));
        foreach (double side in new[] { 1.0, -1.0 })
        {
            // segments whose midpoint lies on this long edge
            var onEdge = loop.Where(b => OnEdge((b.P0 + b.P1 * 3 + b.P2 * 3 + b.P3) * 0.125)).ToList();
            Assert.Single(onEdge);
            var seg = onEdge[0];
            var dir = (seg.P3 - seg.P0).Normalized();
            Assert.True((seg.P3 - seg.P0).Length >= length - 12, $"edge segment only {(seg.P3 - seg.P0).Length:0.0} px long");
            foreach (var q in new[] { seg.P1, seg.P2 })
            {
                var r = q - seg.P0;
                Assert.True(Math.Abs(r.X * dir.Y - r.Y * dir.X) <= 0.05, "edge segment bends");
            }

            bool OnEdge(Vec2 p)
            {
                var d = p - c;
                return Math.Abs(d.Dot(v) - side * width / 2) <= 1.5 && Math.Abs(d.Dot(u)) <= length / 2 - 2;
            }
        }
    }
}
