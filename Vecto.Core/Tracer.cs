namespace Vecto.Core;

public sealed class PaletteEntry
{
    public Rgba32 Color { get; init; }
    public int PixelCount { get; init; }
    /// <summary>When set, regions of this entry are painted with it; <see cref="Color"/> is then its average.</summary>
    public Gradient? Gradient { get; init; }
}

public sealed class RegionPath
{
    public int PaletteIndex { get; init; }
    /// <summary>Exact pixel count of the region.</summary>
    public int Area { get; init; }
    /// <summary>Outer boundary + holes; holes wind opposite, so nonzero fill renders correctly.</summary>
    public required List<List<CubicBezier>> Loops { get; init; }
}

/// <summary>One stroked centerline path of the line-art style: an open or closed fitted curve plus a stroke weight.</summary>
public sealed class StrokePath
{
    public int PaletteIndex { get; init; }
    /// <summary>Stroke weight in document pixels.</summary>
    public double Width { get; init; }
    /// <summary>Closed ring (a circle stroke): the curve already loops back to its start.</summary>
    public bool Closed { get; init; }
    public required List<CubicBezier> Segments { get; init; }
    /// <summary>Lengths of dash and gap by turns for a pen with round ends, or empty for a solid line. The ink of a dash is one
    /// stroke width longer than its number, and the gap after it as much shorter.</summary>
    public double[] Dash { get; init; } = [];
    /// <summary>How far into the pattern the line starts.</summary>
    public double DashOffset { get; init; }
}

public sealed class VectorDocument
{
    /// <summary>In pixels of the picture; whole ones unless the empty edge was cut off.</summary>
    public double Width { get; init; }
    public double Height { get; init; }
    /// <summary>How large it comes out; without one, a pixel stays a pixel.</summary>
    public Measure? Size { get; init; }
    public required List<PaletteEntry> Palette { get; init; }
    /// <summary>Largest area first, so backgrounds paint below details regardless of renderer.</summary>
    public required List<RegionPath> Regions { get; init; }
    /// <summary>Stroked centerline paths (line art); painted after the fills.</summary>
    public List<StrokePath> Strokes { get; init; } = [];
}

public sealed class TraceDiagnostics
{
    public required EffectiveParams Params { get; init; }
    public int RegionCount { get; init; }
    public int StrokeCount { get; init; }
    /// <summary>Small-text rows traced on their own finer lattice.</summary>
    public int TextRows { get; init; }
    /// <summary>Areas painted with a real gradient.</summary>
    public int GradientCount { get; init; }
    public int ChainCount { get; init; }
    public int NodeCount { get; init; }
    public long PaletteMs { get; init; }
    public long SegmentMs { get; init; }
    public long BoundaryMs { get; init; }
    public long FitMs { get; init; }
    public long TotalMs { get; init; }
}

public sealed class TraceResult
{
    public required VectorDocument Document { get; init; }
    /// <summary>Palette index per pixel (-1 transparent) — feeds the segmentation view.</summary>
    public required int[] LabelMap { get; init; }
    public int Width { get; init; }
    public int Height { get; init; }
    public required TraceDiagnostics Diagnostics { get; init; }
}

/// <summary>
/// The tracing pipeline: palette → label map → small-region absorption → planar boundary graph →
/// per-chain corner detection, smoothing, Bezier fitting → document assembly. It is written in
/// Rust and lives in <c>engine/</c>; this is its door to the .NET side. The same input and
/// options give the same drawing, on every platform.
/// </summary>
public static class Tracer
{
    /// <param name="progress">Called on the calling thread with the stage that starts and the share done.</param>
    public static TraceResult Trace(RasterImage image, TraceOptions options, CancellationToken ct = default, Action<string, double>? progress = null) =>
        NativeEngine.Trace(image, options, ct, progress);
}
