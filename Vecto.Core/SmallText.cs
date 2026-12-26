using System.Runtime.CompilerServices;

namespace Vecto.Core;

/// <summary>One word-or-line of small text, re-segmented on a finer lattice than the image.</summary>
internal sealed class TextPatch
{
    /// <summary>Any source pixel of the text; after relabelling it lies in the enclosing region.</summary>
    public required int Anchor { get; init; }
    /// <summary>Source position of the patch's top-left corner.</summary>
    public required int X { get; init; }
    public required int Y { get; init; }
    /// <summary>Patch size on the fine lattice (source pixels × <see cref="SmallText.Scale"/>).</summary>
    public required int Width { get; init; }
    public required int Height { get; init; }
    /// <summary>0 = background, 1 = ink, on the fine lattice.</summary>
    public required int[] Labels { get; init; }
    /// <summary>Background→ink blend whose 50 % crossing is the letter edge.</summary>
    public required RasterImage Coverage { get; init; }
    public int BackLabel { get; set; }
    public int InkLabel { get; set; }
}

/// <summary>
/// Small text (letters up to <see cref="MaxLetterHeight"/> px) has strokes about one pixel wide.
/// On the pixel lattice such strokes fall apart into specks — nearest-colour labelling loses the
/// half-covered pixels, 4-connectivity cuts the diagonals, and the absorption pass eats the rest.
/// This stage finds rows of small letter-sized marks on a flat background, measures how much ink
/// covers each pixel, and re-segments only those rows on a <see cref="Scale"/>× finer lattice.
/// The marks are erased from the main label map, so everything else traces exactly as it would
/// on a picture without the text; the letters are then set into the enclosing region as holes
/// that share their curves, which keeps the planar partition.
/// </summary>
internal static class SmallText
{
    public const int Scale = 4;
    /// <summary>Curve tolerance for letters, as a share of the picture's own (Medium: 0.18 source px).</summary>
    public const double FitToleranceShare = 0.36;
    /// <summary>Tallest mark treated as a small letter; bigger ones trace well on the pixel lattice.</summary>
    const int MaxLetterHeight = 28;
    const int MinLetterHeight = 5;
    /// <summary>A row needs this many letters, or joined letters this many heights wide.</summary>
    const int MinLetters = 3;
    const double MinRunAspect = 2.0;
    /// <summary>Widest gap inside a row, in letter heights: comma plus space between two x-height letters.</summary>
    const double MaxWordGap = 1.5;
    /// <summary>Smallest region that counts as a background or a shape of its own.</summary>
    const int MinBackArea = 400;
    /// <summary>Oklab distance from the background: mark pixels, and the peak a real mark reaches.</summary>
    const float MarkDist = 0.07f, MarkPeak = 0.13f;
    /// <summary>Ink coverage at which the letter edge is placed.</summary>
    const double EdgeCoverage = 0.45;
    /// <summary>Coverage under this is JPEG ringing, not ink.</summary>
    const double RingingCoverage = 0.10;
    /// <summary>Largest share of mark pixels allowed off the background–ink colour line.</summary>
    const double MaxOffAxisShare = 0.15;
    const int BlockSize = 8;
    /// <summary>Share of a mark's peak contrast below which pixels are a ringing bridge, not ink.</summary>
    const float BridgeShare = 0.25f;
    /// <summary>Contrast a dot or dash needs, relative to its row, to be punctuation and not noise.</summary>
    const float DotPeakShare = 0.4f;
    const int Margin = 3;
    /// <summary>Pixels a palette colour needs outside small marks to count as one of the picture's own.</summary>
    const int MinSolid = 60;

    sealed class Mark
    {
        public int X0 = int.MaxValue, Y0 = int.MaxValue, X1 = -1, Y1 = -1;
        public int Region = -1;      // enclosing background region; -2 = unusable
        public float Peak;
        public readonly List<int> Pixels = new();
        public int W => X1 - X0 + 1;
        public int H => Y1 - Y0 + 1;
    }

    /// <summary>
    /// Finds the text rows, erases them from <paramref name="labels"/> and appends their ink
    /// colours to <paramref name="palette"/> (at most <paramref name="maxColors"/> entries;
    /// beyond that the nearest existing colour is used).
    /// </summary>
    public static List<TextPatch> Extract(RasterImage img, int[] labels, List<PaletteEntry> palette,
        int maxColors, CancellationToken ct)
    {
        int w = img.Width, h = img.Height;
        var seg = Segmenter.Components(labels, w, h);
        var owner = new int[labels.Length];   // mark id + 1
        var marks = FindMarks(img, labels, palette, seg, owner, ct);
        // a palette colour only the letters' own fringes made up is a guess at their ink, not a
        // colour of the picture: the ink measured here is better
        var solid = new int[palette.Count];
        for (int i = 0; i < labels.Length; i++)
            if (labels[i] >= 0 && (owner[i] == 0 || marks[owner[i] - 1].H > MaxLetterHeight)) solid[labels[i]]++;
        int left = solid.Count(n => n > 0);

        var words = new List<(List<Mark> Marks, Rgba32 Ink, int BackLabel, int InkLabel)>();
        foreach (var row in FindRows(marks).OrderByDescending(r => r.Max(m => m.H)))
        {
            ct.ThrowIfCancellationRequested();
            int backLabel = seg.RegionPalette[row[0].Region];
            var back = palette[backLabel].Color;
            foreach (var (all, ink) in SplitByInk(img, row, back))
            {
                // an icon beside the text has colours of its own: it stays with the main trace
                var word = all.Where(m => OffAxisShare(img, m, back, ink) <= MaxOffAxisShare).ToList();
                if (word.Count == 0) continue;
                int inkLabel = InkLabel(palette, solid, backLabel, ink, maxColors - left);
                if (inkLabel == backLabel) continue;   // no colour left to draw it in
                words.Add((word, ink, backLabel, inkLabel));
            }
        }
        var patches = new TextPatch[words.Count];
        Parallel.For(0, words.Count, new ParallelOptions { CancellationToken = ct }, k =>
            patches[k] = Build(img, owner, marks, words[k].Marks, palette[words[k].BackLabel].Color, words[k].Ink, words[k].BackLabel, words[k].InkLabel));
        foreach (var word in words)
            foreach (var m in word.Marks)
                foreach (int i in m.Pixels) labels[i] = word.BackLabel;
        return patches.ToList();
    }

    /// <summary>
    /// Marks: 8-connected groups of pixels that are not plain background — outside every large
    /// region, or inside one but clearly off its colour (letters the absorption pass already ate).
    /// </summary>
    [MethodImpl(MethodImplOptions.AggressiveOptimization)]
    static List<Mark> FindMarks(RasterImage img, int[] labels, List<PaletteEntry> palette, Segmentation seg,
        int[] owner, CancellationToken ct)
    {
        int w = img.Width, h = img.Height;
        var px = img.Pixels;
        var lab = palette.Select(e => Oklab.FromRgb(e.Color.R, e.Color.G, e.Color.B)).ToArray();
        var isMark = new bool[labels.Length];
        Parallel.For(0, h, new ParallelOptions { CancellationToken = ct }, [MethodImpl(MethodImplOptions.AggressiveOptimization)] (y) =>
        {
            for (int i = y * w; i < (y + 1) * w; i++)
            {
                if (labels[i] < 0) continue;
                isMark[i] = seg.RegionArea[seg.RegionId[i]] < MinBackArea
                    || Oklab.DistSq(Oklab.FromRgb(px[i * 4], px[i * 4 + 1], px[i * 4 + 2]), lab[labels[i]]) > MarkDist * MarkDist;
            }
        });

        var marks = new List<Mark>();
        var stack = new Stack<int>();
        for (int s = 0; s < isMark.Length; s++)
        {
            if (!isMark[s] || owner[s] != 0) continue;
            var m = new Mark();
            marks.Add(m);
            int id = marks.Count;
            owner[s] = id;
            stack.Push(s);
            while (stack.Count > 0)
            {
                int i = stack.Pop(), x = i % w, y = i / w;
                m.Pixels.Add(i);
                m.X0 = Math.Min(m.X0, x); m.X1 = Math.Max(m.X1, x);
                m.Y0 = Math.Min(m.Y0, y); m.Y1 = Math.Max(m.Y1, y);
                if (x == 0 || y == 0 || x == w - 1 || y == h - 1) m.Region = -2;
                for (int dy = -1; dy <= 1; dy++)
                    for (int dx = -1; dx <= 1; dx++)
                    {
                        int xx = x + dx, yy = y + dy;
                        if ((uint)xx >= (uint)w || (uint)yy >= (uint)h) continue;
                        int j = yy * w + xx;
                        if (isMark[j])
                        {
                            if (owner[j] == 0) { owner[j] = id; stack.Push(j); }
                        }
                        else if (labels[j] < 0) m.Region = -2;
                        else if (m.Region == -1) m.Region = seg.RegionId[j];
                        else if (m.Region != seg.RegionId[j]) m.Region = -2;
                    }
            }
        }
        int found = marks.Count;
        for (int id = 1; id <= found; id++)
        {
            var m = marks[id - 1];
            if (m.Region < 0 || m.H > MaxLetterHeight) continue;
            var back = lab[seg.RegionPalette[m.Region]];
            m.Peak = Peak(px, m, back);
            Split(px, w, h, marks, owner, id, back);
        }
        foreach (var m in marks)
            if (m.Region >= 0 && m.H <= MaxLetterHeight && IsBlock(px, w, m, lab[seg.RegionPalette[m.Region]])) m.Region = -2;
        return marks;
    }

    static float DistSq(byte[] px, int i, Lab back) =>
        Oklab.DistSq(Oklab.FromRgb(px[i * 4], px[i * 4 + 1], px[i * 4 + 2]), back);

    static float Peak(byte[] px, Mark m, Lab back)
    {
        float peak = 0;
        foreach (int i in m.Pixels) peak = Math.Max(peak, DistSq(px, i, back));
        return peak;
    }

    /// <summary>
    /// JPEG ringing bridges neighbouring marks (an icon and the word beside it). Where only pixels
    /// far weaker than the mark's peak join two parts, each part becomes a mark of its own and
    /// the weak pixels go to the part they are closest to.
    /// </summary>
    static void Split(byte[] px, int w, int h, List<Mark> marks, int[] owner, int id, Lab back)
    {
        var whole = marks[id - 1];
        if (whole.W <= whole.H) return;
        foreach (int i in whole.Pixels) owner[i] = -1;
        var parts = new List<Mark>();
        var queue = new Queue<int>();
        var stack = new Stack<int>();
        foreach (int s in whole.Pixels)
        {
            if (owner[s] != -1 || !Strong(s)) continue;
            int part = parts.Count == 0 ? id : marks.Count + parts.Count;
            parts.Add(new Mark { Region = whole.Region });
            owner[s] = part;
            stack.Push(s);
            while (stack.Count > 0)
            {
                int i = stack.Pop();
                queue.Enqueue(i);
                foreach (int j in Around(i))
                    if (owner[j] == -1 && Strong(j)) { owner[j] = part; stack.Push(j); }
            }
        }
        while (queue.Count > 0)
        {
            int i = queue.Dequeue(), part = owner[i];
            var m = parts[part == id ? 0 : part - marks.Count];
            m.Pixels.Add(i);
            m.X0 = Math.Min(m.X0, i % w); m.X1 = Math.Max(m.X1, i % w);
            m.Y0 = Math.Min(m.Y0, i / w); m.Y1 = Math.Max(m.Y1, i / w);
            foreach (int j in Around(i))
                if (owner[j] == -1) { owner[j] = part; queue.Enqueue(j); }
        }
        foreach (var m in parts) m.Peak = Peak(px, m, back);
        marks[id - 1] = parts[0];
        marks.AddRange(parts.Skip(1));

        bool Strong(int i) => DistSq(px, i, back) >= BridgeShare * BridgeShare * whole.Peak;
        IEnumerable<int> Around(int i)
        {
            int x = i % w, y = i / w;
            for (int yy = Math.Max(0, y - 1); yy <= Math.Min(h - 1, y + 1); yy++)
                for (int xx = Math.Max(0, x - 1); xx <= Math.Min(w - 1, x + 1); xx++)
                    yield return yy * w + xx;
        }
    }

    /// <summary>
    /// Does the mark hold a solid <see cref="BlockSize"/>-px square of ink? No stroke of a small
    /// letter is that thick; colour swatches, bullets and icons are, and they trace well as they are.
    /// </summary>
    static bool IsBlock(byte[] px, int w, Mark m, Lab back)
    {
        if (m.W < BlockSize || m.H < BlockSize) return false;
        var side = new int[(m.W + 1) * (m.H + 1)];   // largest full square ending at each pixel
        foreach (int i in m.Pixels)
            if (DistSq(px, i, back) > 0.25f * m.Peak)
                side[(i / w - m.Y0 + 1) * (m.W + 1) + i % w - m.X0 + 1] = 1;
        for (int y = 1; y <= m.H; y++)
            for (int x = 1; x <= m.W; x++)
            {
                int k = y * (m.W + 1) + x;
                if (side[k] == 0) continue;
                side[k] = 1 + Math.Min(side[k - 1], Math.Min(side[k - m.W - 1], side[k - m.W - 2]));
                if (side[k] >= BlockSize) return true;
            }
        return false;
    }

    /// <summary>Rows of letter-sized marks on one background, left to right, with their dots and dashes.</summary>
    static IEnumerable<List<Mark>> FindRows(List<Mark> marks)
    {
        var usable = marks.Where(m => m.Region >= 0 && m.H <= MaxLetterHeight)
            .OrderBy(m => m.X0).ThenBy(m => m.Y0).ToList();
        var letters = usable.Where(m => m.H >= MinLetterHeight && m.Peak >= MarkPeak * MarkPeak).ToList();
        var parent = Enumerable.Range(0, letters.Count).ToArray();
        int Root(int a) { while (parent[a] != a) a = parent[a] = parent[parent[a]]; return a; }
        for (int a = 0; a < letters.Count; a++)
            for (int b = a + 1; b < letters.Count; b++)
            {
                var (p, q) = (letters[a], letters[b]);
                if (q.X0 - p.X1 > MaxWordGap * MaxLetterHeight) break;   // sorted by X0: nothing closer follows
                if (p.Region != q.Region) continue;
                int tall = Math.Max(p.H, q.H), low = Math.Min(p.H, q.H);
                int overlap = Math.Min(p.Y1, q.Y1) - Math.Max(p.Y0, q.Y0) + 1;
                if (q.X0 - p.X1 <= MaxWordGap * tall && low * 5 >= tall * 2 && overlap * 2 >= low) parent[Root(b)] = Root(a);
            }

        var rows = letters.Select((m, i) => (m, root: Root(i))).GroupBy(t => t.root, t => t.m).Select(g => g.ToList())
            .Where(IsRow).ToList();
        var taken = new HashSet<Mark>(rows.SelectMany(row => row));
        foreach (var row in rows)
        {
            int height = row.Max(m => m.H);
            float faint = DotPeakShare * DotPeakShare * row.Max(m => m.Peak);   // weaker specks are ringing
            int x0 = row.Min(m => m.X0) - height, x1 = row.Max(m => m.X1) + height;
            int y0 = row.Min(m => m.Y0) - height / 3, y1 = row.Max(m => m.Y1) + height / 3;
            foreach (var m in usable)
            {
                if (m.X0 > x1) break;
                if (taken.Contains(m) || m.Region != row[0].Region || m.W > 2 * height || m.Peak < faint) continue;
                if (m.X1 >= x0 && m.Y0 >= y0 && m.Y1 <= y1) { row.Add(m); taken.Add(m); }
            }
            yield return row.OrderBy(m => m.X0).ThenBy(m => m.Y0).ToList();
        }
    }

    static bool IsRow(List<Mark> row)
    {
        int height = row.Max(m => m.H);
        return row.Count >= MinLetters || row.Sum(m => m.W) >= MinRunAspect * height
            || (row.Count == 2 && 3 * (row[1].X0 - row[0].X1) <= height && 4 * Math.Min(row[0].H, row[1].H) >= 3 * height);
    }

    /// <summary>
    /// Ink colour of a row; words clearly paler than, or of another hue to, the row's strongest ink
    /// (a grey word after a black one) get their own.
    /// </summary>
    static IEnumerable<(List<Mark> Marks, Rgba32 Ink)> SplitByInk(RasterImage img, List<Mark> row, Rgba32 back)
    {
        int height = row.Max(m => m.H);
        // letters make the words; a dot or dash is too small to measure and joins the nearest one
        var words = new List<List<Mark>>();
        int end = int.MinValue;
        foreach (var m in row.Where(m => m.H >= MinLetterHeight))
        {
            if (words.Count == 0 || m.X0 - end > Math.Max(2, height / 5)) words.Add(new List<Mark>());
            words[^1].Add(m);
            end = Math.Max(end, m.X1);
        }
        var spans = words.Select(v => (X0: v.Min(m => m.X0), X1: v.Max(m => m.X1))).ToList();
        foreach (var m in row.Where(m => m.H < MinLetterHeight))
        {
            int near = 0;
            for (int k = 1; k < words.Count; k++)
                if (Gap(m, spans[k]) < Gap(m, spans[near])) near = k;
            words[near].Add(m);
        }
        static int Gap(Mark m, (int X0, int X1) s) => Math.Max(0, Math.Max(s.X0 - m.X1, m.X0 - s.X1));

        var groups = new List<(List<Mark> Marks, Rgba32 Ink)>();
        foreach (var word in words.OrderByDescending(v => v.Sum(m => m.Pixels.Count)))
        {
            var ink = EstimateInk(img, word, back);
            int g = groups.FindIndex(t => SameInk(t.Ink, ink, back));
            if (g >= 0) groups[g].Marks.AddRange(word);
            else groups.Add((word, ink));
        }
        foreach (var g in groups) yield return (g.Marks, EstimateInk(img, g.Marks, back));
    }

    static bool SameInk(Rgba32 a, Rgba32 b, Rgba32 back)
    {
        double ax = a.R - back.R, ay = a.G - back.G, az = a.B - back.B;
        double bx = b.R - back.R, by = b.G - back.G, bz = b.B - back.B;
        double la = Math.Sqrt(ax * ax + ay * ay + az * az), lb = Math.Sqrt(bx * bx + by * by + bz * bz);
        if (la < 1 || lb < 1) return true;
        return (ax * bx + ay * by + az * bz) / (la * lb) > 0.98 && Math.Min(la, lb) > 0.62 * Math.Max(la, lb);
    }

    /// <summary>Mean of the 8 % of mark pixels farthest from the background.</summary>
    static Rgba32 EstimateInk(RasterImage img, List<Mark> marks, Rgba32 back)
    {
        var px = img.Pixels;
        var far = marks.SelectMany(m => m.Pixels)
            .Select(i => (i, d: Sq(px[i * 4] - back.R) + Sq(px[i * 4 + 1] - back.G) + Sq(px[i * 4 + 2] - back.B)))
            .OrderByDescending(t => t.d).ThenBy(t => t.i).ToList();
        int n = Math.Min(far.Count, Math.Max(3, far.Count * 8 / 100));
        long r = 0, g = 0, b = 0;
        for (int k = 0; k < n; k++)
        {
            int i = far[k].i * 4;
            r += px[i]; g += px[i + 1]; b += px[i + 2];
        }
        return new Rgba32((byte)(r / n), (byte)(g / n), (byte)(b / n), 255);
    }

    static int Sq(int v) => v * v;

    /// <summary>Share of a mark's pixels that are not a blend of background and ink (other colours present).</summary>
    static double OffAxisShare(RasterImage img, Mark mark, Rgba32 back, Rgba32 ink)
    {
        var px = img.Pixels;
        double ux = ink.R - back.R, uy = ink.G - back.G, uz = ink.B - back.B, uu = ux * ux + uy * uy + uz * uz;
        if (uu < 1) return 1;
        int off = 0;
        foreach (int i in mark.Pixels)
        {
            double x = px[i * 4] - back.R, y = px[i * 4 + 1] - back.G, z = px[i * 4 + 2] - back.B;
            double t = (x * ux + y * uy + z * uz) / uu;
            double ex = x - t * ux, ey = y - t * uy, ez = z - t * uz;
            if (ex * ex + ey * ey + ez * ez > 0.09 * uu) off++;
        }
        return (double)off / mark.Pixels.Count;
    }

    /// <summary>
    /// Palette entry to paint the ink with. Thin strokes never reach their full colour, so a
    /// palette colour a little further along the same background→ink direction is the same ink.
    /// </summary>
    static int InkLabel(List<PaletteEntry> palette, int[] solid, int backLabel, Rgba32 ink, int maxNew)
    {
        var back = palette[backLabel].Color;
        double x = ink.R - back.R, y = ink.G - back.G, z = ink.B - back.B, len = Math.Sqrt(x * x + y * y + z * z);
        int best = -1;
        double bestOff = double.MaxValue;
        for (int c = 0; c < palette.Count; c++)
        {
            if (c == backLabel || (c < solid.Length && maxNew > 0 && solid[c] < MinSolid)) continue;
            var p = palette[c].Color;
            double ux = p.R - back.R, uy = p.G - back.G, uz = p.B - back.B, uu = ux * ux + uy * uy + uz * uz;
            if (uu < 1) continue;
            double t = (x * ux + y * uy + z * uz) / uu;
            double off = Math.Sqrt((x - t * ux) * (x - t * ux) + (y - t * uy) * (y - t * uy) + (z - t * uz) * (z - t * uz)) / len;
            if (t < 0.85 || t > 1.12 || off > 0.15) continue;
            double score = off + Math.Abs(1 - t);
            if (score < bestOff) { bestOff = score; best = c; }
        }
        if (best >= 0) return best;
        if (palette.Count - solid.Length < maxNew)
        {
            palette.Add(new PaletteEntry { Color = ink, PixelCount = 0 });
            return palette.Count - 1;
        }
        // no colour slot left: nearest existing colour, hue before lightness (grey text must not turn teal)
        var lab = Oklab.FromRgb(ink.R, ink.G, ink.B);
        float bd = float.MaxValue;
        for (int c = 0; c < palette.Count; c++)
        {
            var q = Oklab.FromRgb(palette[c].Color.R, palette[c].Color.G, palette[c].Color.B);
            float dl = q.L - lab.L, da = 3 * (q.A - lab.A), db = 3 * (q.B - lab.B), d = dl * dl + da * da + db * db;
            if (d < bd) { bd = d; best = c; }
        }
        return best;
    }

    /// <summary>Ink coverage of the marks, enlarged with a Catmull-Rom kernel and cut at the letter edge.</summary>
    [MethodImpl(MethodImplOptions.AggressiveOptimization)]
    static TextPatch Build(RasterImage img, int[] owner, List<Mark> all, List<Mark> marks, Rgba32 back, Rgba32 ink,
        int backLabel, int inkLabel)
    {
        int w = img.Width, h = img.Height;
        int x0 = marks.Min(m => m.X0) - Margin, y0 = marks.Min(m => m.Y0) - Margin;
        int pw = marks.Max(m => m.X1) + Margin + 1 - x0, ph = marks.Max(m => m.Y1) + Margin + 1 - y0;
        var px = img.Pixels;
        var mine = new HashSet<Mark>(marks);
        double ux = ink.R - back.R, uy = ink.G - back.G, uz = ink.B - back.B, uu = ux * ux + uy * uy + uz * uz;

        // coverage of the marks and of the plain background within one pixel of them
        var cover = new double[pw * ph];
        foreach (var m in marks)
            foreach (int i in m.Pixels)
                for (int dy = -1; dy <= 1; dy++)
                    for (int dx = -1; dx <= 1; dx++)
                    {
                        int x = i % w + dx, y = i / w + dy;
                        if ((uint)x >= (uint)w || (uint)y >= (uint)h) continue;
                        int j = y * w + x;
                        if (owner[j] != 0 && !mine.Contains(all[owner[j] - 1])) continue;
                        double t = ((px[j * 4] - back.R) * ux + (px[j * 4 + 1] - back.G) * uy + (px[j * 4 + 2] - back.B) * uz) / uu;
                        cover[(y - y0) * pw + x - x0] = t < RingingCoverage ? 0 : Math.Min(1, t);
                    }

        int fw = pw * Scale, fh = ph * Scale;
        var wide = new double[fw * ph];
        var weights = new double[Scale][];
        var shift = new int[Scale];
        for (int k = 0; k < Scale; k++)
        {
            double u = (k + 0.5) / Scale - 0.5;
            shift[k] = u < 0 ? -1 : 0;
            weights[k] = CatmullRom(u - shift[k]);
        }
        for (int y = 0; y < ph; y++)
            for (int x = 0; x < fw; x++)
            {
                double s = 0;
                for (int k = 0; k < 4; k++)
                    s += weights[x % Scale][k] * cover[y * pw + Math.Clamp(x / Scale + shift[x % Scale] - 1 + k, 0, pw - 1)];
                wide[y * fw + x] = s;
            }
        var labels = new int[fw * fh];
        var blend = new RasterImage(fw, fh);
        for (int y = 0; y < fh; y++)
            for (int x = 0; x < fw; x++)
            {
                double s = 0;
                for (int k = 0; k < 4; k++)
                    s += weights[y % Scale][k] * wide[Math.Clamp(y / Scale + shift[y % Scale] - 1 + k, 0, ph - 1) * fw + x];
                s = Math.Clamp(s, 0, 1);
                // the letter edge goes to 50 % so the sub-pixel refinement finds it there
                s = s < EdgeCoverage ? 0.5 * s / EdgeCoverage : 0.5 + 0.5 * (s - EdgeCoverage) / (1 - EdgeCoverage);
                bool border = x == 0 || y == 0 || x == fw - 1 || y == fh - 1;
                labels[y * fw + x] = s >= 0.5 && !border ? 1 : 0;
                byte v = (byte)Math.Round(255 * s);
                blend.SetPixel(x, y, new Rgba32(v, v, v, 255));
            }
        Segmenter.AbsorbSmallRegions(labels, fw, fh, Scale * Scale, CancellationToken.None);
        return new TextPatch
        {
            Anchor = marks[0].Pixels[0], X = x0, Y = y0, Width = fw, Height = fh,
            Labels = labels, Coverage = blend, BackLabel = backLabel, InkLabel = inkLabel,
        };
    }

    static double[] CatmullRom(double t) =>
    [
        0.5 * (-t + 2 * t * t - t * t * t),
        0.5 * (2 - 5 * t * t + 3 * t * t * t),
        0.5 * (t + 4 * t * t - 3 * t * t * t),
        0.5 * (-t * t + t * t * t),
    ];
}
