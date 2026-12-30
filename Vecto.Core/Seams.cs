namespace Vecto.Core;

/// <summary>
/// The borders two shapes share. Programs that show a drawing soften the edge of every shape by itself: where two meet, each
/// covers its part of the pixel and a quarter of the page behind them shines through, a light line that is not in the
/// drawing. A thin line in the colour of the shape painted first, under everything, closes it, and the pixel gets exactly the
/// mix it should have: with a cover of a and 1 - a, (first·a + first·(1 - a))·a + second·(1 - a).
/// </summary>
public static class Seams
{
    /// <summary>How wide the line is, in pixels of the screen. Measured in a browser from 60 to 1,500 pixels: narrower leaves some
    /// light, wider reaches out beside shapes that are thinner than half of it.</summary>
    public const double Width = 1.25;

    /// <summary>Pieces of border that hang together, in the colour of the shape painted first.</summary>
    public sealed record Border(int PaletteIndex, List<CubicBezier> Pieces, bool Closed);

    /// <summary>In the order the shapes are painted. Empty where nothing meets.</summary>
    public static List<Border> Of(VectorDocument doc)
    {
        var walks = new Dictionary<CubicBezier, int>();
        for (int r = 0; r < doc.Regions.Count; r++)
            foreach (var s in doc.Regions[r].Loops.SelectMany(l => l)) walks[s] = r;

        var result = new List<Border>();
        for (int r = 0; r < doc.Regions.Count; r++)
        {
            int color = doc.Regions[r].PaletteIndex;
            bool Seam(CubicBezier s) => walks.TryGetValue(s.Reversed(), out int other) && other > r;
            foreach (var loop in doc.Regions[r].Loops)
            {
                // from a piece that is no seam, so that no run of them is cut at the start of the loop
                int start = loop.FindIndex(s => !Seam(s));
                if (start < 0)
                {
                    if (loop.Count > 0) result.Add(new(color, loop, true));
                    continue;
                }
                List<CubicBezier>? run = null;
                for (int i = 1; i < loop.Count; i++)
                {
                    var s = loop[(start + i) % loop.Count];
                    if (!Seam(s)) run = null;
                    else if (run != null) run.Add(s);
                    else result.Add(new(color, run = [s], false));
                }
            }
        }
        return result;
    }
}
