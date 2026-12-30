namespace Vecto.Core;

/// <summary>
/// Renders a <see cref="VectorDocument"/> to RGBA pixels: nonzero scanline fill in document (painter's) order,
/// supersampled and box-downsampled. For PNG files of any size, and to compare a drawing with its picture without
/// external renderers. Works in strips, one core each: a large picture needs little memory beside its own.
/// </summary>
public static class Rasterizer
{
    public static RasterImage Render(VectorDocument doc, double scale = 1.0, int supersample = 4, Rgba32? background = null) =>
        Render(doc, Math.Max(1, (int)Math.Round(doc.Width * scale)), Math.Max(1, (int)Math.Round(doc.Height * scale)), supersample, background);

    public static RasterImage Render(VectorDocument doc, int width, int height, int supersample = 4, Rgba32? background = null)
    {
        var img = new RasterImage(width, height);
        int fine = width * supersample;
        double sx = (double)fine / doc.Width, sy = (double)(height * supersample) / doc.Height;
        int rows = Math.Clamp(1_000_000 / (fine * supersample), 1, 64), strips = (height + rows - 1) / rows;

        // strokes paint after the fills: thin line-work sits on paper, never under a region
        var shapes = new Shape[doc.Regions.Count + doc.Strokes.Count];
        Parallel.For(0, shapes.Length, i => shapes[i] = i < doc.Regions.Count
            ? Shape.Of(doc.Regions[i], sx, sy, rows * supersample)
            : Shape.Of(doc.Strokes[i - doc.Regions.Count], sx, sy, rows * supersample));
        var paint = doc.Regions.Select(r => r.PaletteIndex).Concat(doc.Strokes.Select(s => s.PaletteIndex)).Select(i => doc.Palette[i]).ToArray();
        var colors = paint.Select(p => p.Color).ToArray();
        var gradients = paint.Select((p, i) => i < doc.Regions.Count ? p.Gradient : null).ToArray();
        bool faded = gradients.Any(g => g != null);

        Parallel.For(0, strips, () => new Strip(fine, rows * supersample), (s, _, strip) =>
        {
            int top = s * rows, count = Math.Min(rows, height - top);
            strip.Start(top * supersample, count * supersample);
            for (int i = 0; i < shapes.Length; i++) shapes[i].Paint(strip, i);
            for (int y = 0; y < count; y++) Mix(strip.Owner, top, y);
            return strip;
        }, _ => { });
        return img;

        void Mix(int[] owner, int top, int row)
        {
            var px = img.Pixels;
            int area = supersample * supersample, y = top + row;
            for (int x = 0; x < width; x++)
            {
                if (faded && MixGradients(owner, x, y, row)) continue;
                int sr = 0, sg = 0, sb = 0, hit = 0;
                for (int dy = 0; dy < supersample; dy++)
                    foreach (int o in owner.AsSpan((row * supersample + dy) * fine + x * supersample, supersample))
                    {
                        if (o < 0 && background == null) continue;
                        var c = o >= 0 ? colors[o] : background!.Value;
                        sr += c.R;
                        sg += c.G;
                        sb += c.B;
                        hit++;
                    }
                if (hit == 0) continue;   // fully transparent
                int pi = (y * width + x) * 4;
                px[pi] = (byte)(sr / hit);
                px[pi + 1] = (byte)(sg / hit);
                px[pi + 2] = (byte)(sb / hit);
                px[pi + 3] = (byte)(255 * hit / area);
            }
        }

        // a pixel any gradient region touches: colours at the pixel centre, mixed by coverage
        bool MixGradients(int[] owner, int x, int y, int row)
        {
            bool any = false;
            for (int dy = 0; dy < supersample && !any; dy++)
                foreach (int o in owner.AsSpan((row * supersample + dy) * fine + x * supersample, supersample))
                    any |= o >= 0 && gradients[o] != null;
            if (!any) return false;
            double cx = (x + 0.5) * doc.Width / width, cy = (y + 0.5) * doc.Height / height;
            double r = 0, g = 0, b = 0;
            int hit = 0, last = -1;
            (double R, double G, double B) c = default;
            for (int dy = 0; dy < supersample; dy++)
                foreach (int o in owner.AsSpan((row * supersample + dy) * fine + x * supersample, supersample))
                {
                    if (o < 0 && background == null) continue;
                    if (o != last || hit == 0)
                    {
                        var flat = o < 0 ? background!.Value : colors[o];
                        c = o >= 0 && gradients[o] is { } gradient ? gradient.ColorAt(cx, cy) : (flat.R, flat.G, flat.B);
                        last = o;
                    }
                    r += c.R; g += c.G; b += c.B;
                    hit++;
                }
            int pi = (y * width + x) * 4;
            var px = img.Pixels;
            px[pi] = (byte)(r / hit + 0.5);
            px[pi + 1] = (byte)(g / hit + 0.5);
            px[pi + 2] = (byte)(b / hit + 0.5);
            px[pi + 3] = (byte)(255 * hit / (supersample * supersample));
            return true;
        }
    }

    /// <summary>Some rows of fine pixels, and which shape each belongs to.</summary>
    sealed class Strip(int width, int rows)
    {
        public readonly int Width = width;
        public readonly int[] Owner = new int[width * rows];
        public readonly List<(double X, int Winding)>[] Crossings = Enumerable.Range(0, rows).Select(_ => new List<(double, int)>()).ToArray();
        public int Top { get; private set; }
        public int Rows { get; private set; }

        public void Start(int top, int count)
        {
            (Top, Rows) = (top, count);
            Array.Fill(Owner, -1, 0, Width * count);
        }
    }

    readonly record struct Piece(Vec2 A, Vec2 B)
    {
        public double Low => Math.Min(A.Y, B.Y);
        public double High => Math.Max(A.Y, B.Y);
    }

    /// <summary>A shape as straight pieces, kept so that those of a strip are found without going through all.</summary>
    sealed class Shape
    {
        Piece[] _short = [], _long = [];
        double[] _lows = [];
        /// <summary>Half the width of a pen, or 0 for an area.</summary>
        double _pen;
        double _low, _high, _tall;

        static Shape Of(List<Piece> pieces, double pen, double tall)
        {
            if (pieces.Count == 0) return new Shape { _low = double.MaxValue, _high = double.MinValue };
            var brief = pieces.Where(p => p.High - p.Low <= tall).ToArray();
            var lows = Array.ConvertAll(brief, p => p.Low);
            Array.Sort(lows, brief);
            return new Shape
            {
                _short = brief, _lows = lows, _long = pieces.Where(p => p.High - p.Low > tall).ToArray(), _pen = pen, _tall = tall,
                _low = pieces.Min(p => p.Low) - pen, _high = pieces.Max(p => p.High) + pen,
            };
        }

        public void Paint(Strip strip, int id)
        {
            if (_low > strip.Top + strip.Rows || _high < strip.Top) return;
            foreach (var p in _long) Add(p);
            int first = Array.BinarySearch(_lows, strip.Top - _tall - _pen);
            if (first < 0) first = ~first;
            while (first > 0 && _lows[first - 1] >= strip.Top - _tall - _pen) first--;
            for (int i = first; i < _short.Length && _lows[i] <= strip.Top + strip.Rows + _pen; i++) Add(_short[i]);
            if (_pen == 0) Fill(strip, id);

            void Add(Piece p)
            {
                if (_pen > 0) Draw(strip, p, id);
                else Cross(strip, p);
            }
        }

        // ---- areas ------------------------------------------------------------

        public static Shape Of(RegionPath region, double sx, double sy, double tall)
        {
            var pieces = new List<Piece>();
            foreach (var loop in region.Loops)
            {
                if (loop.Count == 0) continue;
                var line = Flat(loop, sx, sy);
                line.Add(line[0]);   // closed also when it is not
                for (int i = 0; i + 1 < line.Count; i++)
                    if (line[i].Y != line[i + 1].Y) pieces.Add(new(line[i], line[i + 1]));
            }
            return Of(pieces, 0, tall);
        }

        /// <summary>Where a piece crosses the middle of the rows. The upper end counts, the lower does not, so that no corner counts twice.</summary>
        static void Cross(Strip strip, Piece p)
        {
            int from = Math.Max(0, (int)Math.Ceiling(p.Low - 0.5) - strip.Top), to = Math.Min(strip.Rows - 1, (int)Math.Ceiling(p.High - 0.5) - 1 - strip.Top);
            for (int row = from; row <= to; row++)
                strip.Crossings[row].Add((p.A.X + (strip.Top + row + 0.5 - p.A.Y) / (p.B.Y - p.A.Y) * (p.B.X - p.A.X), p.B.Y > p.A.Y ? 1 : -1));
        }

        static void Fill(Strip strip, int id)
        {
            for (int row = 0; row < strip.Rows; row++)
            {
                var crossings = strip.Crossings[row];
                if (crossings.Count == 0) continue;
                crossings.Sort((a, b) => a.X.CompareTo(b.X));
                int winding = 0;
                double start = 0;
                foreach (var (x, w) in crossings)
                {
                    int before = winding;
                    winding += w;
                    if (before == 0) start = x;
                    else if (winding == 0)
                    {
                        int from = Math.Max(0, (int)Math.Ceiling(start - 0.5)), to = Math.Min(strip.Width, (int)Math.Ceiling(x - 0.5));
                        if (to > from) Array.Fill(strip.Owner, id, row * strip.Width + from, to - from);
                    }
                }
                crossings.Clear();
            }
        }

        // ---- lines ------------------------------------------------------------

        /// <summary>
        /// A line claims every fine pixel within half its width: that gives round ends and round corners for free, as in the SVG
        /// (stroke-linecap/join="round") and the PDF (1 J / 1 j).
        /// </summary>
        public static Shape Of(StrokePath stroke, double sx, double sy, double tall)
        {
            var pieces = new List<Piece>();
            if (stroke.Segments.Count == 0) return Of(pieces, 0, tall);
            var points = new List<Vec2>();
            foreach (var p in Flat(stroke.Segments, sx, sy)) Add(p);
            if (stroke.Closed && points.Count > 2) Add(points[0]);
            double scale = Math.Sqrt(sx * sy);
            if (stroke.Dash.Length > 0) Dashes();
            else if (points.Count == 1) pieces.Add(new(points[0], points[0]));
            else
                for (int i = 0; i + 1 < points.Count; i++) pieces.Add(new(points[i], points[i + 1]));
            return Of(pieces, Math.Max(0.05, stroke.Width * scale / 2), tall);

            void Add(Vec2 p)
            {
                if (points.Count == 0 || p.DistSq(points[^1]) > 1e-12) points.Add(p);
            }

            void Dashes()
            {
                int part = 0;
                double left = stroke.Dash[0] * scale, skip = stroke.DashOffset * scale;
                while (skip >= left)
                {
                    skip -= left;
                    part = (part + 1) % stroke.Dash.Length;
                    left = stroke.Dash[part] * scale;
                }
                left -= skip;
                for (int i = 0; i + 1 < points.Count; i++)
                {
                    var (a, b) = (points[i], points[i + 1]);
                    double length = (b - a).Length, done = 0;
                    while (done < length)
                    {
                        double next = Math.Min(length, done + left);
                        if (part % 2 == 0) pieces.Add(new(a + (b - a) * (done / length), a + (b - a) * (next / length)));
                        left -= next - done;
                        done = next;
                        if (left > 1e-9) continue;
                        part = (part + 1) % stroke.Dash.Length;
                        left = Math.Max(1e-6, stroke.Dash[part] * scale);
                    }
                }
            }
        }

        void Draw(Strip strip, Piece p, int id)
        {
            var ab = p.B - p.A;
            double length = ab.LengthSq, reach = _pen * _pen;
            int from = Math.Max(0, (int)Math.Floor(p.Low - _pen) - strip.Top), to = Math.Min(strip.Rows - 1, (int)Math.Ceiling(p.High + _pen) - strip.Top);
            for (int row = from; row <= to; row++)
            {
                double y = strip.Top + row + 0.5;
                // only the part of the line that is near this row can claim anything in it
                double t0 = 0, t1 = 1;
                if (Math.Abs(ab.Y) > 1e-9)
                {
                    t0 = Math.Clamp((y - _pen - p.A.Y) / ab.Y, 0, 1);
                    t1 = Math.Clamp((y + _pen - p.A.Y) / ab.Y, 0, 1);
                }
                double x0 = p.A.X + ab.X * t0, x1 = p.A.X + ab.X * t1;
                int left = Math.Max(0, (int)Math.Floor(Math.Min(x0, x1) - _pen) - 1), right = Math.Min(strip.Width - 1, (int)Math.Ceiling(Math.Max(x0, x1) + _pen) + 1);
                for (int x = left; x <= right; x++)
                {
                    var q = new Vec2(x + 0.5, y);
                    double t = length < 1e-12 ? 0 : Math.Clamp((q - p.A).Dot(ab) / length, 0, 1);
                    if (q.DistSq(p.A + ab * t) <= reach) strip.Owner[row * strip.Width + x] = id;
                }
            }
        }
    }

    /// <summary>A path as points no more than half a fine pixel apart where it bends.</summary>
    static List<Vec2> Flat(List<CubicBezier> path, double sx, double sy)
    {
        Vec2 Scaled(Vec2 v) => new(v.X * sx, v.Y * sy);
        var points = new List<Vec2> { Scaled(path[0].P0) };
        foreach (var s in path)
        {
            if (s.IsLine(0.001))
            {
                points.Add(Scaled(s.P3));
                continue;
            }
            Vec2 a = points[^1], b = Scaled(s.P1), c = Scaled(s.P2), d = Scaled(s.P3);
            int steps = Math.Clamp((int)Math.Ceiling(((b - a).Length + (c - b).Length + (d - c).Length) / 0.5), 2, 512);
            for (int i = 1; i <= steps; i++) points.Add(Scaled(s.Eval(i / (double)steps)));
        }
        return points;
    }
}
