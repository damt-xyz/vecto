using System.Runtime.CompilerServices;

namespace Vecto.Core;

/// <summary>One gradient of the picture and the flat colour that stands in for it while tracing.</summary>
internal sealed class Fade
{
    public required Gradient Gradient { get; init; }
    /// <summary>Replaces the gradient in the flattened picture; chosen to stand out from what lies on it.</summary>
    public Rgba32 Target { get; set; }
    /// <summary>Average colour of the area, for uses that need one colour (swatches, DXF layers).</summary>
    public Rgba32 Mean { get; set; }
}

/// <summary>
/// Smooth colour fades used to come out as bands: k-means splits them into a few palette colours
/// and the border between two bands is a ragged line that follows pixel noise. This stage finds
/// the areas a linear or radial gradient explains (<see cref="Find"/>) and flattens them: the
/// gradient is subtracted and one flat colour put in its place, also under the anti-aliased rim
/// of the shapes on top. Everything downstream — palette, labels, sub-pixel edges, small text —
/// then sees an ordinary flat background, and the tracer paints the gradient onto the finished
/// region. Pictures without such an area return null and trace exactly as before.
/// </summary>
internal sealed class GradientFinder
{
    /// <summary>Largest second difference between neighbouring cell means (per channel): more is an edge.</summary>
    const float MaxBend = 4f;
    /// <summary>Largest value range inside a smooth cell, and step between two cells.</summary>
    const int MaxCellRange = 20;
    const float MaxCellStep = 16f;
    /// <summary>Smallest smooth area worth a gradient, in cells; at least a thousandth of the picture.</summary>
    const int MinCells = 48;
    /// <summary>Smallest smooth area that can be a further part of a gradient (a letter of a word).</summary>
    const int MinPart = 12;
    /// <summary>Cells of an area that take part in measuring it.</summary>
    const int MaxCells = 12_000;
    /// <summary>Smallest change (levels, largest channel) of an area that starts a search.</summary>
    const int MinRange = 10;
    /// <summary>Oklab change a gradient must span: less than the palette merge distance never showed bands.</summary>
    const double MinChange = 0.055;
    /// <summary>Fit quality on the area's cells, in levels: median and 90th percentile of the error.</summary>
    const double MaxMedianError = 1.8, MaxTailError = 5.5;
    /// <summary>Largest share of the area that may show one and the same colour.</summary>
    const double MaxPlateau = 0.55;
    const int MaxStops = 8;
    /// <summary>Share of a smooth area the gradient must explain once flat shapes are taken out of it.</summary>
    const double MainShare = 0.6;
    const double StopTolerance = 1.2;
    /// <summary>Error up to which a pixel inside a smooth area belongs to its gradient (soft shadows stay in).</summary>
    const double SoftError = 16;
    /// <summary>Error up to which a pixel outside the smooth cells is taken to show the gradient.</summary>
    const double TightError = 8;
    /// <summary>
    /// Between an area and the shapes on it the gradient goes on under soft shadows and JPEG
    /// ringing: up to this error, this far, and as long as the (3×3 averaged) error changes no
    /// faster than this per pixel — a faint shape has an edge, a shadow has none.
    /// </summary>
    const int MaxCreepError = 44, MaxCreep = 14, MaxCreepStep = 6;
    /// <summary>
    /// Error an owned pixel may keep in the flattened picture, in 8×8 blocks with an edge in them.
    /// That is where JPEG noise lives on flat colour, and how it is recognised later on; a compressed
    /// fade has some everywhere, which would pass for the texture of a photo.
    /// </summary>
    const double KeptError = 8;
    /// <summary>Oklab distance to the shapes on a gradient at which its average colour is a good stand-in.</summary>
    const double GoodClearance = 0.2;
    /// <summary>Error from which a rim pixel is a shape's and not noise, when choosing the stand-in.</summary>
    const double ShapeError = 30;
    /// <summary>Rim of partly covered pixels around a gradient area, px.</summary>
    const int Rim = 4, RimSearch = 3;
    /// <summary>
    /// The rim reaches this much further where the gradient shows through within two pixels, up to
    /// this error: between small letters, where JPEG colour bleeding keeps pixels from matching.
    /// </summary>
    const int WideRim = 18, SeenThrough = 2;
    const double SeenThroughError = 14;

    public required List<Fade> Fades { get; init; }
    /// <summary>Per pixel: fade index + 1 where the gradient itself shows, 0 elsewhere.</summary>
    public required byte[] Owner { get; init; }
    /// <summary>Per pixel: fade index + 1 in the rim around an area, 0 elsewhere.</summary>
    public required byte[] RimOf { get; init; }
    public required RasterImage Source { get; init; }
    /// <summary>Pixels of flat shapes that lie on a gradient without an edge all round.</summary>
    public required HashSet<int> Shapes { get; init; }
    /// <summary>The picture with every gradient replaced by its flat <see cref="Fade.Target"/>.</summary>
    public required RasterImage Flat { get; init; }

    /// <summary>Share of the picture's pixels that show a gradient.</summary>
    public double Share => (double)Owner.Count(o => o != 0) / Owner.Length;

    /// <summary>The flattened picture with the gradient areas transparent, so they don't cost palette colours.</summary>
    public RasterImage WithoutFades()
    {
        var img = new RasterImage(Flat.Width, Flat.Height);
        Array.Copy(Flat.Pixels, img.Pixels, img.Pixels.Length);
        for (int i = 0; i < Owner.Length; i++)
            if (Owner[i] != 0) img.Pixels[i * 4 + 3] = 0;
        return img;
    }

    /// <summary>Gives the gradient areas their labels (<paramref name="first"/> + fade index); in the rim the nearer colour wins.</summary>
    public void Claim(int[] labels, Lab[] centers, int first)
    {
        var px = Flat.Pixels;
        for (int i = 0; i < labels.Length; i++)
        {
            if (Owner[i] != 0) labels[i] = first + Owner[i] - 1;
            else if (RimOf[i] != 0 && labels[i] >= 0)
            {
                var lab = Oklab.FromRgb(px[i * 4], px[i * 4 + 1], px[i * 4 + 2]);
                int own = first + RimOf[i] - 1;
                if (Oklab.DistSq(lab, centers[own]) < Oklab.DistSq(lab, centers[labels[i]])) labels[i] = own;
            }
        }
    }

    /// <summary>
    /// Regions beside a gradient whose own colour is as close to it as two palette colours may be
    /// before they merge (<paramref name="mergeDistance"/>, Oklab) join it, specks from further
    /// away: JPEG colour bleeding, mostly. Known flat shapes stay.
    /// </summary>
    [MethodImpl(MethodImplOptions.AggressiveOptimization)]
    public void AbsorbNear(int[] labels, int first, double mergeDistance, CancellationToken ct)
    {
        int w = Flat.Width, h = Flat.Height;
        var px = Source.Pixels;
        var seg = Segmenter.Components(labels, w, h);
        var border = new int[seg.RegionCount];
        var beside = new int[seg.RegionCount];   // border with a gradient
        var next = new int[seg.RegionCount];     // that gradient's label
        for (int i = 0; i < labels.Length; i++)
        {
            if (labels[i] < 0) continue;
            if (i % w < w - 1) Meet(i, i + 1);
            if (i + w < labels.Length) Meet(i, i + w);
        }
        void Meet(int i, int j)
        {
            int a = labels[i], b = labels[j];
            if (a == b) return;
            if (a < first) { border[seg.RegionId[i]]++; if (b >= first) { beside[seg.RegionId[i]]++; next[seg.RegionId[i]] = b; } }
            if (b >= 0 && b < first) { border[seg.RegionId[j]]++; if (a >= first) { beside[seg.RegionId[j]]++; next[seg.RegionId[j]] = a; } }
        }
        ct.ThrowIfCancellationRequested();
        const int speck = 100;
        const double speckReach = 1.8, maxError = 24;
        var error = new double[seg.RegionCount];
        var shape = new int[seg.RegionCount];
        var sum = new double[seg.RegionCount * 6];
        var candidate = new bool[seg.RegionCount];
        for (int r = 0; r < candidate.Length; r++) candidate[r] = beside[r] > 0 && 2 * beside[r] >= border[r];
        for (int i = 0; i < labels.Length; i++)
        {
            int r = seg.RegionId[i];
            if (r < 0 || !candidate[r]) continue;
            var (cr, cg, cb) = Fades[next[r] - first].Gradient.ColorAt(i % w + 0.5, i / w + 0.5);
            sum[r * 6] += px[i * 4]; sum[r * 6 + 1] += px[i * 4 + 1]; sum[r * 6 + 2] += px[i * 4 + 2];
            sum[r * 6 + 3] += cr; sum[r * 6 + 4] += cg; sum[r * 6 + 5] += cb;
            error[r] += Math.Max(Math.Abs(px[i * 4] - cr), Math.Max(Math.Abs(px[i * 4 + 1] - cg), Math.Abs(px[i * 4 + 2] - cb)));
            if (Shapes.Contains(i)) shape[r]++;
        }
        for (int r = 0; r < candidate.Length; r++)
        {
            int n = seg.RegionArea[r];
            double reach = mergeDistance * (n <= speck ? speckReach : 1);
            candidate[r] &= 5 * shape[r] < n && error[r] <= maxError * n && Oklab.DistSq(Mean(r * 6, n), Mean(r * 6 + 3, n)) <= reach * reach;
        }
        for (int i = 0; i < labels.Length; i++)
            if (seg.RegionId[i] is var r && r >= 0 && candidate[r]) labels[i] = next[r];
        Lab Mean(int at, int n) => Oklab.FromRgb((byte)(sum[at] / n), (byte)(sum[at + 1] / n), (byte)(sum[at + 2] / n));
    }

    // ---------------------------------------------------------------- cells

    /// <summary>Mean colour of c×c pixel cells and whether each lies in a smooth area.</summary>
    sealed class Grid
    {
        public int Cell, W, H;
        public float[] R = [], G = [], B = [];
        public bool[] Smooth = [];
        public double X(int i) => (i % W + 0.5) * Cell;
        public double Y(int i) => (i / W + 0.5) * Cell;
    }

    [MethodImpl(MethodImplOptions.AggressiveOptimization)]
    static Grid BuildGrid(RasterImage img, CancellationToken ct)
    {
        int c = Math.Max(img.Width, img.Height) <= 400 ? 2 : 4;
        int gw = img.Width / c, gh = img.Height / c, w = img.Width;
        var g = new Grid { Cell = c, W = gw, H = gh, R = new float[gw * gh], G = new float[gw * gh], B = new float[gw * gh], Smooth = new bool[gw * gh] };
        var px = img.Pixels;
        var calm = new bool[gw * gh];
        var opt = new ParallelOptions { CancellationToken = ct };
        Parallel.For(0, gh, opt, [MethodImpl(MethodImplOptions.AggressiveOptimization)] (cy) =>
        {
            for (int cx = 0; cx < gw; cx++)
            {
                int r0 = 255, r1 = 0, g0 = 255, g1 = 0, b0 = 255, b1 = 0, sr = 0, sg = 0, sb = 0, a = 255;
                for (int y = cy * c; y < cy * c + c; y++)
                    for (int x = cx * c, p = (y * w + x) * 4; x < cx * c + c; x++, p += 4)
                    {
                        int r = px[p], gr = px[p + 1], b = px[p + 2];
                        sr += r; sg += gr; sb += b; a &= px[p + 3];
                        if (r < r0) r0 = r; if (r > r1) r1 = r;
                        if (gr < g0) g0 = gr; if (gr > g1) g1 = gr;
                        if (b < b0) b0 = b; if (b > b1) b1 = b;
                    }
                int i = cy * gw + cx;
                float n = 1f / (c * c);
                g.R[i] = sr * n; g.G[i] = sg * n; g.B[i] = sb * n;
                calm[i] = a == 255 && Math.Max(r1 - r0, Math.Max(g1 - g0, b1 - b0)) <= MaxCellRange;
            }
        });
        Parallel.For(0, gh, opt, [MethodImpl(MethodImplOptions.AggressiveOptimization)] (y) =>
        {
            for (int x = 0; x < gw; x++)
            {
                int i = y * gw + x;
                g.Smooth[i] = calm[i] && Straight(i, x, gw, 1) && Straight(i, y, gh, gw);
            }
            bool Straight(int i, int at, int n, int step)
            {
                if (n < 3) return true;
                int m = at == 0 ? i + step : at == n - 1 ? i - step : i;   // one-sided at the picture's edge
                return Bend(g.R, m, step) && Bend(g.G, m, step) && Bend(g.B, m, step);
            }
            static bool Bend(float[] v, int m, int step) => Math.Abs(v[m - step] - 2 * v[m] + v[m + step]) <= MaxBend;
        });
        return g;
    }

    static List<List<int>> Areas(Grid g)
    {
        var areas = new List<List<int>>();
        var seen = new bool[g.Smooth.Length];
        var stack = new Stack<int>();
        for (int s = 0; s < seen.Length; s++)
        {
            if (seen[s] || !g.Smooth[s]) continue;
            var area = new List<int>();
            seen[s] = true;
            stack.Push(s);
            while (stack.Count > 0)
            {
                int i = stack.Pop(), x = i % g.W, y = i / g.W;
                area.Add(i);
                if (x > 0) Visit(i, i - 1);
                if (x < g.W - 1) Visit(i, i + 1);
                if (y > 0) Visit(i, i - g.W);
                if (y < g.H - 1) Visit(i, i + g.W);
            }
            if (area.Count < MinPart) continue;
            area.Sort();
            areas.Add(area);
        }
        return areas;

        void Visit(int i, int j)
        {
            if (seen[j] || !g.Smooth[j]) return;
            if (Math.Abs(g.R[i] - g.R[j]) > MaxCellStep || Math.Abs(g.G[i] - g.G[j]) > MaxCellStep || Math.Abs(g.B[i] - g.B[j]) > MaxCellStep) return;
            seen[j] = true;
            stack.Push(j);
        }
    }

    /// <summary>Largest channel range over the area, without its most extreme 2 % at either end.</summary>
    static int Range(Grid g, List<int> area)
    {
        int best = 0;
        foreach (var v in new[] { g.R, g.G, g.B })
        {
            var hist = new int[256];
            foreach (int i in area) hist[(int)v[i]]++;
            int skip = area.Count / 50, lo = 0, hi = 255;
            for (int n = 0; (n += hist[lo]) <= skip;) lo++;
            for (int n = 0; (n += hist[hi]) <= skip;) hi--;
            best = Math.Max(best, hi - lo);
        }
        return best;
    }

    // ---------------------------------------------------------------- fitting

    /// <summary>The shape of a gradient: which points share a colour. Colours follow from the profile.</summary>
    readonly record struct Shape(bool Radial, double A, double B, double K)
    {
        /// <summary>Linear: (A, B) is the unit direction. Radial: (A, B) is the centre, K the vertical stretch.</summary>
        public double T(double x, double y)
        {
            if (!Radial) return x * A + y * B;
            double dx = x - A, dy = (y - B) * K;
            return Math.Sqrt(dx * dx + dy * dy);
        }

        /// <summary>Direction from u in [-1, 1): half a turn without trigonometry (same bits on every platform).</summary>
        public static Shape Line(double u) => new(false, (1 - u * u) / (1 + u * u), 2 * u / (1 + u * u), 1);
    }

    const int Bins = 48;

    /// <summary>Colour points of an area and scratch space to score shapes on them.</summary>
    sealed class Samples
    {
        public readonly double[] X, Y, R, G, B, T;
        readonly double[] _r = new double[Bins], _g = new double[Bins], _b = new double[Bins], _e;
        readonly int[] _n = new int[Bins], _hist = new int[257];
        public int Count => X.Length;

        public Samples(Grid g, List<int> cells, int max)
        {
            int n = Math.Min(max, cells.Count);
            X = new double[n]; Y = new double[n]; R = new double[n]; G = new double[n]; B = new double[n]; T = new double[n]; _e = new double[n];
            for (int k = 0; k < n; k++)
            {
                int i = cells[(int)((long)k * cells.Count / n)];
                X[k] = g.X(i); Y[k] = g.Y(i); R[k] = g.R[i]; G[k] = g.G[i]; B[k] = g.B[i];
            }
        }

        /// <summary>
        /// Error of the best colour profile along the shape: root mean square in levels, single
        /// errors capped, so shadows and other extras on the gradient don't steer the fit.
        /// </summary>
        [MethodImpl(MethodImplOptions.AggressiveOptimization)]
        public double Score(in Shape s)
        {
            int n = Count;
            double lo = double.MaxValue, hi = double.MinValue;
            for (int k = 0; k < n; k++)
            {
                double t = T[k] = s.T(X[k], Y[k]);
                if (t < lo) lo = t;
                if (t > hi) hi = t;
            }
            double f = (Bins - 1) / Math.Max(1e-9, hi - lo);
            for (int k = 0; k < n; k++) T[k] = (T[k] - lo) * f;
            Fill(double.MaxValue);
            Errors();
            Fill(Math.Max(4, 1.5 * Percentile(0.75)));
            Errors();
            double sum = 0;
            for (int k = 0; k < n; k++) sum += Math.Min(_e[k] * _e[k], 144);
            return Math.Sqrt(sum / n);
        }

        void Fill(double cut)
        {
            Array.Clear(_r); Array.Clear(_g); Array.Clear(_b); Array.Clear(_n);
            for (int k = 0; k < Count; k++)
            {
                if (_e[k] > cut) continue;
                int b = (int)(T[k] + 0.5);
                _r[b] += R[k]; _g[b] += G[k]; _b[b] += B[k]; _n[b]++;
            }
            for (int b = 0; b < Bins; b++)
                if (_n[b] > 0) { _r[b] /= _n[b]; _g[b] /= _n[b]; _b[b] /= _n[b]; }
            int prev = -1;
            for (int b = 0; b < Bins; b++)
            {
                if (_n[b] == 0) continue;
                for (int m = prev + 1; m < b; m++)
                {
                    double q = prev < 0 ? 1 : (double)(m - prev) / (b - prev);
                    int p = Math.Max(prev, 0);
                    _r[m] = prev < 0 ? _r[b] : _r[p] + q * (_r[b] - _r[p]);
                    _g[m] = prev < 0 ? _g[b] : _g[p] + q * (_g[b] - _g[p]);
                    _b[m] = prev < 0 ? _b[b] : _b[p] + q * (_b[b] - _b[p]);
                }
                prev = b;
            }
            for (int m = prev + 1; m < Bins && prev >= 0; m++) { _r[m] = _r[prev]; _g[m] = _g[prev]; _b[m] = _b[prev]; }
        }

        [MethodImpl(MethodImplOptions.AggressiveOptimization)]
        void Errors()
        {
            for (int k = 0; k < Count; k++)
            {
                int b = Math.Min((int)T[k], Bins - 2);
                double q = T[k] - b;
                double e = Math.Abs(_r[b] + q * (_r[b + 1] - _r[b]) - R[k]);
                e = Math.Max(e, Math.Abs(_g[b] + q * (_g[b + 1] - _g[b]) - G[k]));
                _e[k] = Math.Max(e, Math.Abs(_b[b] + q * (_b[b + 1] - _b[b]) - B[k]));
            }
        }

        double Percentile(double p)
        {
            Array.Clear(_hist);
            for (int k = 0; k < Count; k++) _hist[Math.Min(256, (int)(_e[k] * 8))]++;
            int need = (int)(p * Count), b = 0;
            for (int n = 0; b < 256 && (n += _hist[b]) <= need;) b++;
            return (b + 1) / 8.0;
        }
    }

    static Shape BestShape(Grid g, List<int> cells, CancellationToken ct)
    {
        var s = new Samples(g, cells, 2500);
        // linear: every direction, then halving steps around the best
        double u = 0, best = double.MaxValue;
        for (int k = 0; k < 36; k++) Try(-1 + (k + 0.5) / 18);
        for (double step = 1 / 36.0; step > 1e-4; step /= 2) { double at = u; Try(at - step); Try(at + step); }
        void Try(double v)
        {
            double e = s.Score(Shape.Line(v));
            if (e < best) { best = e; u = v; }
        }
        var line = Shape.Line(u);
        if (best < 0.6) return line;

        // radial: a coarse grid of centres in and around the area, then coordinate descent
        ct.ThrowIfCancellationRequested();
        double x0 = s.X.Min(), x1 = s.X.Max(), y0 = s.Y.Min(), y1 = s.Y.Max(), size = Math.Max(x1 - x0, y1 - y0);
        var round = new Shape(true, 0, 0, 1);
        double bestRound = double.MaxValue;
        for (int iy = -2; iy <= 6; iy++)
            for (int ix = -2; ix <= 6; ix++)
                for (double k = 0.5; k <= 2; k *= 2)
                    TryRound(new Shape(true, x0 + (x1 - x0) * ix / 4, y0 + (y1 - y0) * iy / 4, k));
        double move = size / 8, stretch = 0.25;
        for (int pass = 0; pass < 9; pass++, move /= 2, stretch /= 2)
            for (int turn = 0; turn < 12; turn++)
            {
                var from = round;
                TryRound(round with { A = round.A - move });
                TryRound(round with { A = round.A + move });
                TryRound(round with { B = round.B - move });
                TryRound(round with { B = round.B + move });
                TryRound(round with { K = round.K / (1 + stretch) });
                TryRound(round with { K = round.K * (1 + stretch) });
                if (round == from) break;
            }
        void TryRound(Shape v)
        {
            if (v.K < 0.2 || v.K > 5) return;
            double e = s.Score(v);
            if (e < bestRound - 1e-6) { bestRound = e; round = v; }
        }
        return bestRound < 0.8 * best - 0.1 ? round : line;
    }

    /// <summary>At most <see cref="MaxCells"/> of the cells, evenly spread: plenty to measure an area by.</summary>
    static List<int> Thin(List<int> cells)
    {
        if (cells.Count <= MaxCells) return cells;
        var some = new List<int>(MaxCells);
        for (int k = 0; k < MaxCells; k++) some.Add(cells[(int)((long)k * cells.Count / MaxCells)]);
        return some;
    }

    /// <summary>A stretch of the profile: mean position and colour of the cells in it.</summary>
    struct Bin { public double T, R, G, B, N; }

    /// <summary>
    /// Colours along the shape, reduced to as few stops as the tolerance allows. Each stretch of
    /// the profile is represented by the mean position and mean colour of its cells, so a straight
    /// ramp stays exactly straight; cells far off the profile (shadows) are left out.
    /// </summary>
    [MethodImpl(MethodImplOptions.AggressiveOptimization)]
    static Gradient? Paint(Grid g, List<int> cells, in Shape shape)
    {
        cells = Thin(cells);
        var t = new double[cells.Count];
        double lo = double.MaxValue, hi = double.MinValue;
        for (int k = 0; k < t.Length; k++)
        {
            t[k] = shape.T(g.X(cells[k]), g.Y(cells[k]));
            lo = Math.Min(lo, t[k]);
            hi = Math.Max(hi, t[k]);
        }
        int count = (int)Math.Clamp((hi - lo) / (2 * g.Cell), 8, 128);
        double width = (hi - lo) / count;
        if (hi - lo < 2 * g.Cell) return null;
        var keep = new bool[t.Length];
        Array.Fill(keep, true);
        var bins = new List<Bin>();
        var error = new double[t.Length];
        for (int pass = 0; pass < 3; pass++)
        {
            var all = new Bin[count];
            for (int k = 0; k < t.Length; k++)
            {
                if (!keep[k]) continue;
                int i = cells[k];
                ref var b = ref all[Math.Min((int)((t[k] - lo) / width), count - 1)];
                b.T += t[k]; b.R += g.R[i]; b.G += g.G[i]; b.B += g.B[i]; b.N++;
            }
            // a stretch with next to no cells says little: noise there must not cost a stop
            double few = Math.Max(3, 0.1 * t.Length / count);
            bins = all.Where(b => b.N >= few).Select(b => new Bin { T = b.T / b.N, R = b.R / b.N, G = b.G / b.N, B = b.B / b.N, N = b.N }).ToList();
            if (bins.Count < 3) return null;
            var next = new int[count + 1];   // per stretch: the first kept bin at or after it
            for (int b = 0, n = 0; b <= count; b++)
            {
                while (n < bins.Count - 1 && bins[n].T < lo + b * width) n++;
                next[b] = n;
            }
            for (int k = 0; k < t.Length; k++)
            {
                int n = Math.Max(1, next[Math.Min((int)((t[k] - lo) / width), count - 1)]);
                while (n < bins.Count - 1 && bins[n].T < t[k]) n++;
                var (a, b) = (bins[n - 1], bins[n]);
                double q = Math.Clamp((t[k] - a.T) / (b.T - a.T), 0, 1);
                int i = cells[k];
                error[k] = Math.Max(Math.Abs(a.R + q * (b.R - a.R) - g.R[i]), Math.Max(Math.Abs(a.G + q * (b.G - a.G) - g.G[i]), Math.Abs(a.B + q * (b.B - a.B) - g.B[i])));
            }
            var sorted = (double[])error.Clone();
            Array.Sort(sorted);
            double cut = Math.Max(3, 2 * sorted[t.Length * 3 / 4]);
            for (int k = 0; k < t.Length; k++) keep[k] = error[k] <= cut;
        }

        // add a stop where the profile deviates most, let the inner stops settle, repeat
        var at = new List<double> { bins[0].T, bins[^1].T };
        var stop = FitStops(at, bins, out _);
        while (at.Count < MaxStops && Worst() is var worst && worst >= 0)
        {
            at.Add(bins[worst].T);
            at.Sort();
            stop = Settle(at, bins, width);
        }
        for (int k = 1; k < at.Count - 1; k++)   // a stop the others can do without
        {
            var fewer = new List<double>(at);
            fewer.RemoveAt(k);
            var (keptAt, keptStop) = (at, stop);
            at = fewer;
            stop = Settle(at, bins, width);
            if (Worst() >= 0) (at, stop) = (keptAt, keptStop);
            else k = 0;
        }

        // the cells stop short of the area's edge: carry the end slopes on to it
        double reach = 3 * g.Cell;
        Extend(0, 1, shape.Radial ? Math.Min(reach, at[0]) : reach);
        Extend(at.Count - 1, at.Count - 2, reach);

        double t0 = at[0], t1 = at[^1], zero = shape.Radial ? 0 : t0;   // radial offsets count from the centre
        var stops = new List<GradientStop>();
        for (int k = 0; k < at.Count; k++)
        {
            double off = Math.Round(Math.Clamp((at[k] - zero) / (t1 - zero), 0, 1), 4);
            if (stops.Count > 0 && off <= stops[^1].Offset) return null;
            stops.Add(new(off, new Rgba32(Level(stop[k, 0]), Level(stop[k, 1]), Level(stop[k, 2]), 255)));
        }
        if (shape.Radial)
            return new Gradient
            {
                Radial = true, Start = Round(new(shape.A, shape.B)), End = Round(new(shape.A, shape.B)),
                RadiusX = Math.Round(t1, 2), RadiusY = Math.Round(t1 / shape.K, 2), Stops = stops,
            };
        // anchored next to the area, so the handles sit where one would expect them in an editor
        double mx = 0, my = 0;
        foreach (int i in cells) { mx += g.X(i); my += g.Y(i); }
        mx /= cells.Count; my /= cells.Count;
        double mt = shape.T(mx, my);
        return new Gradient
        {
            Start = Round(new(mx + (t0 - mt) * shape.A, my + (t0 - mt) * shape.B)),
            End = Round(new(mx + (t1 - mt) * shape.A, my + (t1 - mt) * shape.B)), Stops = stops,
        };

        [MethodImpl(MethodImplOptions.AggressiveOptimization)]
        int Worst()
        {
            int worst = -1;
            double most = StopTolerance;
            for (int k = 0; k < bins.Count; k++)
            {
                double d = Deviation(at, stop, bins[k]);
                if (d <= most) continue;
                bool taken = false;   // a stop sits there already
                foreach (double v in at) taken |= Math.Abs(v - bins[k].T) < 1.5 * width;
                if (!taken) { most = d; worst = k; }
            }
            return worst;
        }
        void Extend(int end, int next, double by)
        {
            double span = Math.Abs(at[next] - at[end]);
            if (by <= 0 || span < 1e-6) return;
            double far = Math.Min(by, span) / span;   // never beyond doubling the end segment
            for (int c = 0; c < 3; c++) stop[end, c] = Math.Clamp(stop[end, c] + far * (stop[end, c] - stop[next, c]), 0, 255);
            at[end] += Math.Sign(at[end] - at[next]) * far * span;
        }
        static byte Level(double v) => (byte)Math.Clamp(Math.Round(v), 0, 255);
        static Vec2 Round(Vec2 v) => new(Math.Round(v.X, 2), Math.Round(v.Y, 2));
    }

    [MethodImpl(MethodImplOptions.AggressiveOptimization)]
    static double Deviation(List<double> at, double[,] stop, in Bin b)
    {
        int n = 1;
        while (n < at.Count - 1 && at[n] < b.T) n++;
        double q = Math.Clamp((b.T - at[n - 1]) / (at[n] - at[n - 1]), 0, 1);
        double r = stop[n - 1, 0] + q * (stop[n, 0] - stop[n - 1, 0]) - b.R;
        double g = stop[n - 1, 1] + q * (stop[n, 1] - stop[n - 1, 1]) - b.G;
        double l = stop[n - 1, 2] + q * (stop[n, 2] - stop[n - 1, 2]) - b.B;
        return Math.Max(Math.Abs(r), Math.Max(Math.Abs(g), Math.Abs(l)));
    }

    /// <summary>Moves the inner stops, in shrinking steps, to where the colours fit best.</summary>
    [MethodImpl(MethodImplOptions.AggressiveOptimization)]
    static double[,] Settle(List<double> at, List<Bin> bins, double width)
    {
        var stop = FitStops(at, bins, out double best);
        for (double step = 4 * width; step >= width / 4; step /= 2)
            for (int k = 1; k < at.Count - 1; k++)
                for (int side = -1; side <= 1; side += 2)
                {
                    double from = at[k], to = from + side * step;
                    if (to < at[k - 1] + 1.5 * width || to > at[k + 1] - 1.5 * width) continue;
                    at[k] = to;
                    var trial = FitStops(at, bins, out double e);
                    if (e < best - 1e-9) { best = e; stop = trial; }
                    else at[k] = from;
                }
        return stop;
    }

    /// <summary>Weighted least-squares colours for stops at the given positions (tridiagonal normal equations).</summary>
    [MethodImpl(MethodImplOptions.AggressiveOptimization)]
    static double[,] FitStops(List<double> at, List<Bin> bins, out double error)
    {
        int n = at.Count;
        var diag = new double[n];
        var off = new double[n];
        var rhs = new double[n, 3];
        for (int k = 0; k < n; k++) diag[k] = 1e-9;
        int s = 1;
        foreach (var b in bins)
        {
            while (s < n - 1 && at[s] < b.T) s++;
            double q = Math.Clamp((b.T - at[s - 1]) / (at[s] - at[s - 1]), 0, 1), w = Math.Sqrt(b.N);
            diag[s - 1] += w * (1 - q) * (1 - q);
            diag[s] += w * q * q;
            off[s - 1] += w * q * (1 - q);
            for (int c = 0; c < 3; c++)
            {
                double v = c == 0 ? b.R : c == 1 ? b.G : b.B;
                rhs[s - 1, c] += w * (1 - q) * v;
                rhs[s, c] += w * q * v;
            }
        }
        for (int k = 1; k < n; k++)
        {
            double f = off[k - 1] / diag[k - 1];
            diag[k] -= f * off[k - 1];
            for (int c = 0; c < 3; c++) rhs[k, c] -= f * rhs[k - 1, c];
        }
        for (int c = 0; c < 3; c++)
        {
            rhs[n - 1, c] /= diag[n - 1];
            for (int k = n - 2; k >= 0; k--) rhs[k, c] = (rhs[k, c] - off[k] * rhs[k + 1, c]) / diag[k];
        }
        error = 0;
        foreach (var b in bins)
        {
            double d = Deviation(at, rhs, b);
            error += Math.Sqrt(b.N) * d * d;
        }
        return rhs;
    }

    /// <summary>Median and 90th percentile of the gradient's error over the cells, in levels.</summary>
    [MethodImpl(MethodImplOptions.AggressiveOptimization)]
    static (double Median, double Tail) Errors(Grid g, List<int> cells, Gradient gradient)
    {
        cells = Thin(cells);
        var e = new double[cells.Count];
        for (int k = 0; k < e.Length; k++)
        {
            int i = cells[k];
            var (r, gr, b) = gradient.ColorAt(g.X(i), g.Y(i));
            e[k] = Math.Max(Math.Abs(r - g.R[i]), Math.Max(Math.Abs(gr - g.G[i]), Math.Abs(b - g.B[i])));
        }
        Array.Sort(e);
        return (e[e.Length / 2], e[e.Length * 9 / 10]);
    }

    static double Change(Gradient gradient)
    {
        var lab = gradient.Stops.Select(s => Oklab.FromRgb(s.Color.R, s.Color.G, s.Color.B)).ToArray();
        double most = 0;
        foreach (var a in lab)
            foreach (var b in lab) most = Math.Max(most, Oklab.DistSq(a, b));
        return Math.Sqrt(most);
    }

    /// <summary>
    /// Takes flat shapes out of a smooth area. Where a flat shape has just the gradient's colour
    /// there is no edge between them, so the two share one smooth area; the shape shows as cells of
    /// one colour that the gradient doesn't explain, and claims the cells of that colour between them.
    /// </summary>
    static List<int> WithoutShapes(Grid g, List<int> cells, Gradient gradient, List<(int Cell, Rgba32 Color)> shapes)
    {
        var off = new HashSet<int>(cells.Where(i =>
        {
            var (r, gr, b) = gradient.ColorAt(g.X(i), g.Y(i));
            return Math.Max(Math.Abs(r - g.R[i]), Math.Max(Math.Abs(gr - g.G[i]), Math.Abs(b - g.B[i]))) > MaxTailError;
        }));
        var gone = new HashSet<int>(off);
        var claimed = new HashSet<int>();
        var parts = new List<(int X0, int Y0, int X1, int Y1, float R, float G, float B)>();
        var stack = new Stack<int>();
        foreach (int s in cells)
        {
            if (!off.Remove(s)) continue;
            var part = new List<int>();
            stack.Push(s);
            while (stack.Count > 0)
            {
                int i = stack.Pop();
                part.Add(i);
                foreach (int j in new[] { i % g.W > 0 ? i - 1 : -1, i % g.W < g.W - 1 ? i + 1 : -1, i - g.W, i + g.W })
                    if (off.Remove(j)) stack.Push(j);
            }
            if (part.Count < MinPart) continue;
            float Middle(float[] v) { var a = part.Select(i => v[i]).ToArray(); Array.Sort(a); return a[a.Length / 2]; }
            var p = (X0: part.Min(i => i % g.W), Y0: part.Min(i => i / g.W), X1: part.Max(i => i % g.W), Y1: part.Max(i => i / g.W),
                R: Middle(g.R), G: Middle(g.G), B: Middle(g.B));
            if (part.Count(i => Same(i, p.R, p.G, p.B)) * 10 < part.Count * 8) continue;
            // a strip along the gradient's own lines of equal colour is flat as well, but no shape
            var off0 = part.Select(i => Off(i, p.R, p.G, p.B)).ToList();
            if (off0.Max() - off0.Min() >= MinRange) parts.Add(p);
        }
        // the gradient passes through the shape's colour somewhere inside it: the halves on
        // either side of that stretch are one shape
        for (int a = 0; a < parts.Count; a++)
            for (int b = a + 1; b < parts.Count; b++)
            {
                var (p, q) = (parts[a], parts[b]);
                if (Math.Max(Math.Abs(p.R - q.R), Math.Max(Math.Abs(p.G - q.G), Math.Abs(p.B - q.B))) > 2.5f) continue;
                bool beside = Math.Min(p.Y1, q.Y1) - Math.Max(p.Y0, q.Y0) >= Math.Max(p.Y1 - p.Y0, q.Y1 - q.Y0) / 2;
                bool above = Math.Min(p.X1, q.X1) - Math.Max(p.X0, q.X0) >= Math.Max(p.X1 - p.X0, q.X1 - q.X0) / 2;
                if (!beside && !above) continue;
                var gap = beside ? (X0: Math.Min(p.X1, q.X1), Y0: Math.Max(p.Y0, q.Y0), X1: Math.Max(p.X0, q.X0), Y1: Math.Min(p.Y1, q.Y1))
                    : (X0: Math.Max(p.X0, q.X0), Y0: Math.Min(p.Y1, q.Y1), X1: Math.Min(p.X1, q.X1), Y1: Math.Max(p.Y0, q.Y0));
                bool same = true;
                for (int y = gap.Y0; y <= gap.Y1 && same; y++)
                    for (int x = gap.X0; x <= gap.X1 && same; x++)
                        same = Off(y * g.W + x, p.R, p.G, p.B) <= 2 * MaxTailError;
                if (!same) continue;
                parts[a] = (Math.Min(p.X0, q.X0), Math.Min(p.Y0, q.Y0), Math.Max(p.X1, q.X1), Math.Max(p.Y1, q.Y1), p.R, p.G, p.B);
                parts.RemoveAt(b);   // one part fewer each time, so this ends
                b = a;
            }
        foreach (var p in parts)
            foreach (int i in cells)
                if (i % g.W >= p.X0 && i % g.W <= p.X1 && i / g.W >= p.Y0 && i / g.W <= p.Y1 && Same(i, p.R, p.G, p.B))
                {
                    gone.Add(i);
                    if (claimed.Add(i)) shapes.Add((i, new Rgba32((byte)Math.Round(p.R), (byte)Math.Round(p.G), (byte)Math.Round(p.B), 255)));
                }
        return cells.Where(i => !gone.Contains(i)).ToList();

        bool Same(int i, float r, float gr, float b) => Math.Abs(g.R[i] - r) <= 2.5f && Math.Abs(g.G[i] - gr) <= 2.5f && Math.Abs(g.B[i] - b) <= 2.5f;
        double Off(int i, float r, float gr, float b)   // how far the gradient is from the shape's colour here
        {
            var c = gradient.ColorAt(g.X(i), g.Y(i));
            return Math.Max(Math.Abs(c.R - r), Math.Max(Math.Abs(c.G - gr), Math.Abs(c.B - b)));
        }
    }

    /// <summary>
    /// Is the area mostly fade? A flat shape with a soft shadow across one corner is not: it keeps
    /// its flat colour.
    /// </summary>
    static bool Sloped(Grid g, List<int> cells, Gradient gradient)
    {
        cells = Thin(cells);
        foreach (var stop in gradient.Stops)
        {
            int same = 0;
            foreach (int i in cells)
            {
                var (r, gr, b) = gradient.ColorAt(g.X(i), g.Y(i));
                if (Math.Abs(r - stop.Color.R) <= 3 && Math.Abs(gr - stop.Color.G) <= 3 && Math.Abs(b - stop.Color.B) <= 3) same++;
            }
            if (same > MaxPlateau * cells.Count) return false;
        }
        return true;
    }

    // ---------------------------------------------------------------- finding

    public static GradientFinder? Find(RasterImage img, CancellationToken ct)
    {
        var g = BuildGrid(img, ct);
        if (g.W < 4 || g.H < 4) return null;
        var areas = Areas(g).OrderByDescending(a => a.Count).ThenBy(a => a[0]).ToList();
        int least = Math.Max(MinCells, g.Smooth.Length / 1000);
        var main = areas.TakeWhile(a => a.Count >= least).Where(a => Range(g, a) >= MinRange).Take(64).ToList();
        if (main.Count == 0) return null;
        var shapes = new Shape[main.Count];
        Parallel.For(0, main.Count, new ParallelOptions { CancellationToken = ct }, k => shapes[k] = BestShape(g, main[k], ct));

        var found = new List<(List<int> Cells, Gradient Gradient, List<(int Cell, Rgba32 Color)> Shapes)>();
        var weak = new List<List<int>>();   // fades too slight to show bands on their own
        for (int k = 0; k < main.Count; k++)
        {
            if (Join(main[k])) continue;
            var cells = main[k];
            var flatCells = new List<(int, Rgba32)>();
            if (Paint(g, cells, shapes[k]) is not { } gradient) continue;
            if (!Good(Errors(g, cells, gradient)))
            {
                cells = WithoutShapes(g, cells, gradient, flatCells);
                if (cells.Count < MainShare * main[k].Count || Paint(g, cells, shapes[k]) is not { } second || !Good(Errors(g, cells, second))) continue;
                gradient = second;
                var shape = flatCells.Select(s => s.Item1).ToHashSet();
                cells = main[k].Where(i => !shape.Contains(i)).ToList();
            }
            if (!Sloped(g, cells, gradient)) continue;
            if (Change(gradient) >= MinChange) found.Add((cells, gradient, flatCells));
            else weak.Add(cells);
        }
        // one gradient running across several shapes, like the letters of a word
        if (weak.Count > 1)
        {
            var parts = weak.Concat(areas.Where(a => a.Count < least).Take(200)).ToList();
            var all = parts.SelectMany(a => a).Order().ToList();
            for (int pass = 0; pass < 3 && all.Count >= least; pass++)
            {
                if (Paint(g, all, BestShape(g, all, ct)) is not { } gradient) break;
                var fit = parts.Where(a => Good(Errors(g, a, gradient))).ToList();
                if (fit.Count < 2) break;
                if (fit.Count == parts.Count || pass == 2)
                {
                    all = fit.SelectMany(a => a).Order().ToList();
                    if (Change(gradient) >= MinChange && Good(Errors(g, all, gradient))) found.Add((all, gradient, []));
                    break;
                }
                parts = fit;
                all = parts.SelectMany(a => a).Order().ToList();
            }
        }
        // a part of a gradient already found, cut off by something lying across it
        bool Join(List<int> area)
        {
            int same = found.FindIndex(f => Good(Errors(g, area, f.Gradient)));
            if (same >= 0) found[same].Cells.AddRange(area);
            return same >= 0;
        }
        if (found.Count == 0) return null;

        int w = img.Width, h = img.Height;
        var owner = new byte[w * h];
        var taken = new HashSet<int>();
        var fades = new List<Fade>();
        foreach (var (cells, gradient, flatCells) in found)
        {
            ct.ThrowIfCancellationRequested();
            fades.Add(new Fade { Gradient = gradient });
            Own(img, g, cells, flatCells, gradient, owner, (byte)fades.Count, taken);
        }
        var rim = new byte[w * h];
        var flat = Flatten(img, fades, owner, rim, ct);
        return new GradientFinder { Source = img, Shapes = taken, Fades = fades, Owner = owner, RimOf = rim, Flat = flat };

        static bool Good((double Median, double Tail) e) => e.Median <= MaxMedianError && e.Tail <= MaxTailError;
    }

    [MethodImpl(MethodImplOptions.AggressiveOptimization)]
    static double Error(byte[] px, int i, Gradient gradient, int w)
    {
        var (r, g, b) = gradient.ColorAt(i % w + 0.5, i / w + 0.5);
        return Math.Max(Math.Abs(px[i * 4] - r), Math.Max(Math.Abs(px[i * 4 + 1] - g), Math.Abs(px[i * 4 + 2] - b)));
    }

    /// <summary>
    /// Marks the pixels that show the gradient: those of the smooth cells, then pieces around and
    /// between the shapes on top (inside an "o", the strip next to an edge). A piece counts only
    /// when real edges bound it: where a flat shape merely passes through the gradient's colour the
    /// match fades out gradually instead.
    /// </summary>
    [MethodImpl(MethodImplOptions.AggressiveOptimization)]
    static void Own(RasterImage img, Grid g, List<int> cells, List<(int Cell, Rgba32 Color)> shapes, Gradient gradient, byte[] owner, byte id, HashSet<int> taken)
    {
        int w = img.Width, h = img.Height, c = g.Cell;
        var px = img.Pixels;
        // pixels of flat shapes taken out of the area: nearer to the shape's colour than to the gradient
        foreach (var (cell, color) in shapes)
            for (int y = Math.Max(0, (cell / g.W - 1) * c); y < Math.Min(h, (cell / g.W + 2) * c); y++)
                for (int x = Math.Max(0, (cell % g.W - 1) * c); x < Math.Min(w, (cell % g.W + 2) * c); x++)
                {
                    int i = y * w + x;
                    double d = Math.Max(Math.Abs(px[i * 4] - color.R), Math.Max(Math.Abs(px[i * 4 + 1] - color.G), Math.Abs(px[i * 4 + 2] - color.B)));
                    if (d <= Error(px, i, gradient, w)) taken.Add(i);
                }
        int x0 = w, y0 = h, x1 = 0, y1 = 0;
        foreach (int cell in cells)
        {
            int cx = cell % g.W * c, cy = cell / g.W * c;
            x0 = Math.Min(x0, cx); y0 = Math.Min(y0, cy);
            x1 = Math.Max(x1, cx + c); y1 = Math.Max(y1, cy + c);
        }
        int gap = Math.Max(24, Math.Max(w, h) * 3 / 100);
        x0 = Math.Max(0, x0 - gap); y0 = Math.Max(0, y0 - gap);
        x1 = Math.Min(w, x1 + gap); y1 = Math.Min(h, y1 + gap);
        int bw = x1 - x0;
        var error = new float[bw * (y1 - y0)];
        Parallel.For(y0, y1, [MethodImpl(MethodImplOptions.AggressiveOptimization)] (y) =>
        {
            for (int x = x0; x < x1; x++)
            {
                int i = y * w + x;
                error[(y - y0) * bw + x - x0] = px[i * 4 + 3] < 255 ? 999 : (float)Error(px, i, gradient, w);
            }
        });
        foreach (int i in taken)
            if (Inside(i % w - x0, i / w - y0)) error[(i / w - y0) * bw + i % w - x0] = 999;
        foreach (int cell in cells)
            for (int y = cell / g.W * c; y < cell / g.W * c + c; y++)
                for (int x = cell % g.W * c; x < cell % g.W * c + c; x++)
                    if (owner[y * w + x] == 0 && error[(y - y0) * bw + x - x0] <= SoftError) owner[y * w + x] = id;
        var seen = new bool[error.Length];
        var piece = new List<int>();
        var stack = new Stack<int>();
        Span<int> dx = stackalloc int[] { -1, 1, 0, 0 }, dy = stackalloc int[] { 0, 0, -1, 1 };
        for (int s = 0; s < error.Length; s++)
        {
            if (seen[s] || error[s] > TightError || owner[At(s)] != 0) continue;
            piece.Clear();
            seen[s] = true;
            stack.Push(s);
            int hard = 0, leak = 0, near = 0, rays = 0;
            while (stack.Count > 0)
            {
                int k = stack.Pop(), x = k % bw, y = k / bw;
                piece.Add(k);
                for (int d = 0; d < 4; d++)
                {
                    int xx = x + dx[d], yy = y + dy[d];
                    if (!Inside(xx, yy)) continue;
                    int n = yy * bw + xx;
                    int o = owner[At(n)];
                    if (o == id) { near++; rays++; continue; }
                    if (o == 0 && error[n] <= TightError)
                    {
                        if (!seen[n]) { seen[n] = true; stack.Push(n); }
                        continue;
                    }
                    // an edge leaves the gradient's colour within two pixels
                    int x2 = xx + dx[d], y2 = yy + dy[d];
                    float far = Inside(x2, y2) ? Math.Max(error[n], error[y2 * bw + x2]) : error[n];
                    if (o != 0 || far >= 3 * TightError) hard++;
                    else
                    {
                        // the match fades out — unless it is back a few pixels on: then this was noise
                        bool back = false;
                        for (int r = 3; r <= 7 && !back; r++)
                            back = Inside(x + r * dx[d], y + r * dy[d]) && error[(y + r * dy[d]) * bw + x + r * dx[d]] <= TightError;
                        if (back) continue;
                        leak++;
                    }
                    rays++;
                    for (int r = 2; r <= gap; r++)
                    {
                        x2 = x + r * dx[d]; y2 = y + r * dy[d];
                        if (!Inside(x2, y2)) break;
                        if (owner[At(y2 * bw + x2)] == id) { near++; break; }
                    }
                }
            }
            if (leak * 4 > hard + leak || near * 4 < rays) continue;
            foreach (int k in piece) owner[At(k)] = id;
        }
        Creep();

        [MethodImpl(MethodImplOptions.AggressiveOptimization)]
        void Creep()
        {
            int bh = y1 - y0;
            Span<int> step4 = stackalloc int[] { -1, 1, -bw, bw };
            var from = new List<int>();
            for (int k = 0; k < error.Length; k++)
            {
                if (owner[At(k)] != id) continue;
                for (int d = 0; d < 4; d++)
                    if (Next(k, d) && owner[At(k + step4[d])] == 0) { from.Add(k); break; }
            }
            for (int step = 0; step < MaxCreep && from.Count > 0; step++)
            {
                var next = new List<int>();
                foreach (int k in from)
                {
                    bool known = false;
                    (double R, double G, double B) a = default;
                    for (int d = 0; d < 4; d++)
                    {
                        int n = k + step4[d];
                        if (!Next(k, d) || error[n] > MaxCreepError || owner[At(n)] != 0) continue;
                        if (!known) { a = Mean(k); known = true; }
                        var b = Mean(n);
                        if (Math.Abs(a.R - b.R) > MaxCreepStep || Math.Abs(a.G - b.G) > MaxCreepStep || Math.Abs(a.B - b.B) > MaxCreepStep) continue;
                        owner[At(n)] = id;
                        next.Add(n);
                    }
                }
                from = next;
            }

            bool Next(int k, int d) => d == 0 ? k % bw > 0 : d == 1 ? k % bw < bw - 1 : d == 2 ? k >= bw : k < (bh - 1) * bw;

            // average error around a pixel, with its sign
            [MethodImpl(MethodImplOptions.AggressiveOptimization)]
            (double R, double G, double B) Mean(int k)
            {
                int x = k % bw, y = k / bw, n = 0;
                double r = 0, gr = 0, b = 0;
                for (int yy = Math.Max(0, y - 1); yy <= Math.Min(bh - 1, y + 1); yy++)
                    for (int xx = Math.Max(0, x - 1); xx <= Math.Min(bw - 1, x + 1); xx++)
                    {
                        int i = (yy + y0) * w + xx + x0;
                        r += px[i * 4]; gr += px[i * 4 + 1]; b += px[i * 4 + 2];
                        n++;
                    }
                // the gradient is as good as straight over three pixels: its middle stands for the average
                var c = gradient.ColorAt(x + x0 + 0.5, y + y0 + 0.5);
                return (r / n - c.R, gr / n - c.G, b / n - c.B);
            }
        }

        int At(int k) => (k / bw + y0) * w + k % bw + x0;
        bool Inside(int x, int y) => (uint)x < (uint)bw && (uint)y < (uint)(y1 - y0);
    }

    // ---------------------------------------------------------------- flattening

    static RasterImage Flatten(RasterImage img, List<Fade> fades, byte[] owner, byte[] rim, CancellationToken ct)
    {
        int w = img.Width, h = img.Height;
        var px = img.Pixels;
        // the rim: rings of unowned pixels around the areas, nearest area first
        var ring = new List<int>();
        for (int i = 0; i < owner.Length; i++)
            if (owner[i] == 0 && px[i * 4 + 3] >= Segmenter.OpaqueThreshold && Touches(i, owner) is var o && o != 0) { rim[i] = o; ring.Add(i); }
        for (int step = 1, from = 0; step < WideRim && from < ring.Count; step++)
        {
            int to = ring.Count;
            bool wide = step >= Rim;
            for (; from < to; from++)
            {
                int i = ring[from], x = i % w, y = i / w;
                if (x > 0) Grow(i, i - 1, wide);
                if (x < w - 1) Grow(i, i + 1, wide);
                if (y > 0) Grow(i, i - w, wide);
                if (y < h - 1) Grow(i, i + w, wide);
            }
        }
        [MethodImpl(MethodImplOptions.AggressiveOptimization)]
        void Grow(int i, int j, bool wide)
        {
            if (owner[j] != 0 || rim[j] != 0 || px[j * 4 + 3] < Segmenter.OpaqueThreshold) return;
            if (wide)
            {
                var gradient = fades[rim[i] - 1].Gradient;
                bool seen = false;
                for (int y = Math.Max(0, j / w - SeenThrough); y <= Math.Min(h - 1, j / w + SeenThrough) && !seen; y++)
                    for (int x = Math.Max(0, j % w - SeenThrough); x <= Math.Min(w - 1, j % w + SeenThrough) && !seen; x++)
                        seen = owner[y * w + x] == rim[i] || Error(px, y * w + x, gradient, w) <= SeenThroughError;
                if (!seen) return;
            }
            rim[j] = rim[i];
            ring.Add(j);
        }
        byte Touches(int i, byte[] map)
        {
            int x = i % w, y = i / w;
            return x > 0 && map[i - 1] != 0 ? map[i - 1] : x < w - 1 && map[i + 1] != 0 ? map[i + 1]
                : y > 0 && map[i - w] != 0 ? map[i - w] : y < h - 1 && map[i + w] != 0 ? map[i + w] : (byte)0;
        }

        // what lies on the other side of each rim pixel: another gradient, or the nearby pixel
        // that differs most from this one
        var other = new int[ring.Count];   // -(fade + 1), or pixel index
        Parallel.For(0, ring.Count, new ParallelOptions { CancellationToken = ct }, [MethodImpl(MethodImplOptions.AggressiveOptimization)] (k) =>
        {
            int i = ring[k], x = i % w, y = i / w, me = rim[i];
            var gradient = fades[me - 1].Gradient;
            int best = i;
            double most = Error(px, i, gradient, w);
            for (int yy = Math.Max(0, y - RimSearch); yy <= Math.Min(h - 1, y + RimSearch); yy++)
                for (int xx = Math.Max(0, x - RimSearch); xx <= Math.Min(w - 1, x + RimSearch); xx++)
                {
                    int j = yy * w + xx;
                    if (owner[j] == me || px[j * 4 + 3] < Segmenter.OpaqueThreshold) continue;
                    double e = Error(px, j, gradient, w);
                    if (e > most) { most = e; best = j; }
                }
            other[k] = owner[best] != 0 ? -owner[best] : best;
        });

        for (int f = 0; f < fades.Count; f++) PickColors(fades[f], f + 1);

        const int block = 8;
        int blocks = (w + block - 1) / block;
        var edgy = new bool[blocks * ((h + block - 1) / block)];
        foreach (int i in ring) edgy[i / w / block * blocks + i % w / block] = true;

        var flat = new RasterImage(w, h);
        Array.Copy(px, flat.Pixels, px.Length);
        var fp = flat.Pixels;
        Parallel.For(0, h, new ParallelOptions { CancellationToken = ct }, y =>
        {
            for (int i = y * w; i < (y + 1) * w; i++)
            {
                if (owner[i] == 0) continue;
                var fade = fades[owner[i] - 1];
                if (!edgy[y / block * blocks + i % w / block])
                {
                    Set(i, fade.Target.R, fade.Target.G, fade.Target.B);
                    continue;
                }
                var (r, g, b) = fade.Gradient.ColorAt(i % w + 0.5, y + 0.5);
                Set(i, fade.Target.R + Kept(px[i * 4] - r), fade.Target.G + Kept(px[i * 4 + 1] - g), fade.Target.B + Kept(px[i * 4 + 2] - b));
            }
        });
        for (int k = 0; k < ring.Count; k++)
        {
            int i = ring[k];
            var fade = fades[rim[i] - 1];
            var (r, g, b) = fade.Gradient.ColorAt(i % w + 0.5, i / w + 0.5);
            double fr, fg, fb, sr, sg, sb;   // the other side's colour here, and in the flattened picture
            if (other[k] < 0)
            {
                var second = fades[-other[k] - 1];
                (fr, fg, fb) = second.Gradient.ColorAt(i % w + 0.5, i / w + 0.5);
                (sr, sg, sb) = (second.Target.R, second.Target.G, second.Target.B);
            }
            else
            {
                int j = other[k] * 4;
                (sr, sg, sb) = (fr, fg, fb) = (px[j], px[j + 1], px[j + 2]);
            }
            double ux = fr - r, uy = fg - g, uz = fb - b, uu = ux * ux + uy * uy + uz * uz;
            double cover = uu < 1 ? 0 : Math.Clamp(((px[i * 4] - r) * ux + (px[i * 4 + 1] - g) * uy + (px[i * 4 + 2] - b) * uz) / uu, 0, 1);
            // what is not a blend of the two sides counts only as far as the other side covers the pixel
            Set(i, Mix(r, fr, fade.Target.R, sr, px[i * 4]), Mix(g, fg, fade.Target.G, sg, px[i * 4 + 1]), Mix(b, fb, fade.Target.B, sb, px[i * 4 + 2]));
            double Mix(double from, double to, double flatFrom, double flatTo, double v) =>
                flatFrom + cover * (flatTo - flatFrom) + cover * (v - from - cover * (to - from));
        }
        return flat;

        static double Kept(double error) => Math.Clamp(error, -KeptError, KeptError);
        void Set(int i, double r, double g, double b)
        {
            fp[i * 4] = Level(r);
            fp[i * 4 + 1] = Level(g);
            fp[i * 4 + 2] = Level(b);
        }
        static byte Level(double v) => (byte)Math.Clamp(Math.Round(v), 0, 255);

        // the stand-in is the average colour, unless a shape on the gradient has nearly that colour
        // and would vanish in the flattened picture: then the gradient's own colour farthest from
        // all shapes. (Not always the farthest: in a very dark one, JPEG noise weighs far more.)
        void PickColors(Fade fade, int id)
        {
            long r = 0, g = 0, b = 0, n = 0;
            int stride = Math.Max(1, owner.Length / 200_000);
            for (int i = 0; i < owner.Length; i += stride)
                if (owner[i] == id) { r += px[i * 4]; g += px[i * 4 + 1]; b += px[i * 4 + 2]; n++; }
            n = Math.Max(n, 1);
            fade.Mean = new Rgba32((byte)(r / n), (byte)(g / n), (byte)(b / n), 255);
            var beside = new List<Lab>();
            stride = Math.Max(1, ring.Count / 4000);
            for (int k = 0; k < ring.Count; k += stride)
                if (rim[ring[k]] == id && other[k] >= 0 && Error(px, other[k], fade.Gradient, w) >= ShapeError)
                    beside.Add(Oklab.FromRgb(px[other[k] * 4], px[other[k] * 4 + 1], px[other[k] * 4 + 2]));
            fade.Target = fade.Mean;
            double best = Clearance(fade.Mean);
            if (best >= GoodClearance) return;
            var stops = fade.Gradient.Stops;
            for (int k = 0; k + 1 < stops.Count; k++)
                for (int q = 0; q <= 4; q++)
                {
                    var (p, s) = (stops[k].Color, stops[k + 1].Color);
                    var c = new Rgba32((byte)(p.R + (s.R - p.R) * q / 4), (byte)(p.G + (s.G - p.G) * q / 4), (byte)(p.B + (s.B - p.B) * q / 4), 255);
                    double d = Clearance(c);
                    if (d > best) { best = d; fade.Target = c; }
                }
            double Clearance(Rgba32 c)
            {
                if (beside.Count == 0) return 1;
                var lab = Oklab.FromRgb(c.R, c.G, c.B);
                var d = beside.Select(v => Oklab.DistSq(v, lab)).ToArray();
                Array.Sort(d);
                return Math.Sqrt(d[d.Length / 20]);
            }
        }
    }
}
