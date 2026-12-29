namespace Vecto.Core;

/// <summary>A plain-language tip about an input the tracer handles poorly. Never affects the trace.</summary>
public enum ImageHint { None, SmallPicture, SmoothGradients, LineDrawing }

/// <summary>
/// Cheap, deterministic look at the input to spot known weak cases (VEC-46): a small picture
/// (shortest side of the opaque content under 256 px) or smooth colour fades. Read-only; the
/// trace never calls it, so trace output cannot change.
/// </summary>
public static class ImageHints
{
    public const int SmallSide = 256;
    /// <summary>Shortest ramp window (adjacent pixels, one direction); longer on big pictures (longest side / 16).</summary>
    public const int RampLength = 16;
    /// <summary>Largest per-channel step inside a ramp: bigger is an edge, not a fade.</summary>
    public const int RampMaxStep = 6;
    /// <summary>Net change (largest channel) over the window for it to count as a fade.</summary>
    public const int RampMinNet = 8;
    /// <summary>Share of sampled opaque windows that must be ramps.</summary>
    public const double GradientShare = 0.15;

    public readonly record struct Result(ImageHint Hint, int ContentWidth, int ContentHeight, double RampShare);

    public static Result Analyze(RasterImage img)
    {
        int w = img.Width, h = img.Height;
        var px = img.Pixels;
        int x0 = w, y0 = h, x1 = -1, y1 = -1;
        for (int y = 0; y < h; y++)
            for (int x = 0; x < w; x++)
                if (px[(y * w + x) * 4 + 3] >= 128)
                {
                    if (x < x0) x0 = x;
                    if (x > x1) x1 = x;
                    if (y < y0) y0 = y;
                    if (y > y1) y1 = y;
                }
        if (x1 < 0) return new Result(ImageHint.None, 0, 0, 0);
        int cw = x1 - x0 + 1, ch = y1 - y0 + 1;
        double share = RampShare(img);
        var hint = Math.Min(cw, ch) < SmallSide ? ImageHint.SmallPicture
                 : LooksDrawn(img) ? ImageHint.LineDrawing
                 : share >= GradientShare ? ImageHint.SmoothGradients
                 : ImageHint.None;
        return new Result(hint, cw, ch, share);
    }

    /// <summary>
    /// Thin dark lines without colour on paper: a plan, a technical drawing, a patent, a page of a book. The paper is
    /// taken block by block, so uneven light does not matter.
    /// </summary>
    public static bool LooksDrawn(RasterImage img)
    {
        const int block = 32;
        int w = img.Width, h = img.Height;
        if (Math.Min(w, h) < 400) return false;
        var px = img.Pixels;
        int bw = (w + block - 1) / block, bh = (h + block - 1) / block;
        var paper = new int[bw * bh];
        Parallel.For(0, bw * bh, b =>
        {
            var hist = new int[256];
            int n = 0;
            for (int y = b / bw * block; y < Math.Min(h, (b / bw + 1) * block); y += 2)
                for (int x = b % bw * block; x < Math.Min(w, (b % bw + 1) * block); x += 2, n++) hist[Light(x, y)]++;
            int l = 0;
            for (int sum = hist[0]; sum * 4 < n * 3 && l < 255;) sum += hist[++l];
            paper[b] = l;
        });
        // a stroke is a hundredth of the sheet at most; from any place in it paper is near on both sides
        int reach = Math.Max(5, Math.Max(w, h) / 120), stride = Math.Max(1, Math.Max(w, h) / 700);
        long all = 0, ink = 0, thin = 0, color = 0;
        for (int y = 0; y < h; y += stride)
            for (int x = 0; x < w; x += stride)
            {
                all++;
                int i = (y * w + x) * 4, high = Math.Max(px[i], Math.Max(px[i + 1], px[i + 2])), low = Math.Min(px[i], Math.Min(px[i + 1], px[i + 2]));
                if (high - low > 70) color++;
                if (!Ink(x, y)) continue;
                ink++;
                if ((Paper(x, y, -1, 0) && Paper(x, y, 1, 0)) || (Paper(x, y, 0, -1) && Paper(x, y, 0, 1))) thin++;
            }
        return ink > 0.01 * all && ink < 0.25 * all && thin > 0.93 * ink && color < 0.02 * all;

        int Light(int x, int y)
        {
            int i = (y * w + x) * 4;
            return px[i + 3] < 128 ? 255 : (px[i] * 299 + px[i + 1] * 587 + px[i + 2] * 114) / 1000;
        }
        bool Ink(int x, int y) => paper[y / block * bw + x / block] is var p && p > 60 && Light(x, y) < 0.7 * p;
        bool Paper(int x, int y, int dx, int dy)
        {
            for (int k = 1; k <= reach; k++)
            {
                int xx = x + dx * k, yy = y + dy * k;
                if (xx < 0 || yy < 0 || xx >= w || yy >= h) return true;
                if (!Ink(xx, yy)) return true;
            }
            return false;
        }
    }

    /// <summary>
    /// Share of sampled opaque points where the window to the right or the one below
    /// (at least <see cref="RampLength"/> adjacent pixels) is a gentle steady ramp: every step small, no channel turning back by more
    /// than 1 against its overall direction, and a real net change. Flat fills have no net change,
    /// anti-aliased edges have a big step, JPEG noise and texture turn back and forth.
    /// </summary>
    public static double RampShare(RasterImage img)
    {
        int w = img.Width, h = img.Height;
        int len = Math.Max(RampLength, Math.Max(w, h) / 16);
        int stride = Math.Max(3, Math.Max(w, h) / 160);
        long windows = 0, ramps = 0;
        for (int y = 0; y < h; y += stride)
            for (int x = 0; x < w; x += stride)
            {
                int best = -1;
                if (x + len <= w) best = Math.Max(best, Window(img.Pixels, w, x, y, 1, 0, len));
                if (y + len <= h) best = Math.Max(best, Window(img.Pixels, w, x, y, 0, 1, len));
                if (best < 0) continue;
                windows++;
                if (best == 1) ramps++;
            }
        return windows == 0 ? 0 : (double)ramps / windows;
    }

    /// <summary>-1 = not fully opaque, 0 = not a ramp, 1 = ramp.</summary>
    static int Window(byte[] px, int w, int x, int y, int dx, int dy, int len)
    {
        if (px[(y * w + x) * 4 + 3] < 255) return -1;
        int bestNet = 0;
        for (int c = 0; c < 3; c++)
        {
            int first = px[(y * w + x) * 4 + c];
            int last = px[((y + dy * (len - 1)) * w + x + dx * (len - 1)) * 4 + c];
            int net = last - first, sign = Math.Sign(net);
            int prev = first;
            for (int i = 1; i < len; i++)
            {
                int k = ((y + dy * i) * w + x + dx * i) * 4;
                if (px[k + 3] < 255) return -1;
                int v = px[k + c], step = v - prev;
                if (Math.Abs(step) > RampMaxStep) return 0;
                if (step * sign < -1 || (sign == 0 && step != 0 && Math.Abs(step) > 1)) return 0;
                prev = v;
            }
            bestNet = Math.Max(bestNet, Math.Abs(net));
        }
        return bestNet >= RampMinNet ? 1 : 0;
    }
}
