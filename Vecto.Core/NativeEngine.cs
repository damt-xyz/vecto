using System.Buffers.Binary;
using System.Runtime.InteropServices;

namespace Vecto.Core;

/// <summary>
/// The door to the tracing engine, which is written in Rust (<c>engine/</c>): hands it the pixels
/// and options, reads the drawing back. The library lies next to the program.
/// </summary>
internal static class NativeEngine
{
    const string Library = "vecto_engine";
    /// <summary>Must equal <c>FORMAT</c> in engine/src/ffi.rs.</summary>
    const uint Format = 2;
    static readonly string[] Stages = ["palette", "segmentation", "centerline", "boundaries", "curves", "emit"];

    [StructLayout(LayoutKind.Sequential)]
    struct Options
    {
        public int PaletteMode, MaxColors, ColorCount, Style, Detail, Gradients, CurveFitting, Seed;
        public double PolygonEpsilon;
    }

    [StructLayout(LayoutKind.Sequential)]
    struct Block
    {
        public nint Data;
        public nuint Length, Capacity;
    }

    [UnmanagedFunctionPointer(CallingConvention.Cdecl)]
    delegate void Progress(int stage, double done, nint context);

    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    static extern uint vecto_format();

    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    static extern int vecto_trace([In] byte[] pixels, int width, int height, in Options options, nint cancel,
        Progress? progress, nint context, out Block result);

    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    static extern void vecto_free(Block block);

    static readonly Lazy<string?> Unusable = new(() => ProblemWith(vecto_format));

    /// <summary>What is wrong with the library, or null.</summary>
    internal static string? ProblemWith(Func<uint> format)
    {
        try
        {
            uint found = format();
            return found == Format ? null
                : $"The tracing engine ({Library}) does not belong to this version of Vecto: format {found}, expected {Format}. Reinstall or rebuild Vecto.";
        }
        catch (DllNotFoundException)
        {
            return $"The tracing engine ({Library}) is missing or cannot be loaded. It belongs next to the program. Reinstall or rebuild Vecto.";
        }
        catch (Exception e) when (e is BadImageFormatException or EntryPointNotFoundException)
        {
            return $"The tracing engine ({Library}) next to the program does not fit this computer or this version of Vecto. Reinstall or rebuild Vecto.";
        }
    }

    public static TraceResult Trace(RasterImage image, TraceOptions o, CancellationToken ct, Action<string, double>? progress)
    {
        ct.ThrowIfCancellationRequested();
        if (Unusable.Value is { } problem) throw new InvalidOperationException(problem);
        var options = new Options
        {
            PaletteMode = (int)o.PaletteMode, MaxColors = o.MaxColors, ColorCount = o.ColorCount, Style = (int)o.Style, Detail = (int)o.Detail,
            Gradients = o.Gradients ? 1 : 0, CurveFitting = o.CurveFitting ? 1 : 0, Seed = o.Seed, PolygonEpsilon = o.PolygonEpsilon,
        };
        // an exception must not travel through the engine: it is kept and thrown afterwards
        Exception? thrown = null;
        nint flag = Marshal.AllocHGlobal(1);
        Marshal.WriteByte(flag, 0);
        Progress? report = progress == null ? null : (stage, done, _) =>
        {
            try { if (thrown == null) progress(Stages[stage], done); }
            catch (Exception e) { thrown = e; Marshal.WriteByte(flag, 1); }
        };
        try
        {
            int code;
            Block block;
            using (ct.Register(() => Marshal.WriteByte(flag, 1)))
                code = vecto_trace(image.Pixels, image.Width, image.Height, options, flag, report, 0, out block);
            GC.KeepAlive(report);
            try
            {
                if (thrown != null) System.Runtime.ExceptionServices.ExceptionDispatchInfo.Throw(thrown);
                return code switch
                {
                    0 => Read(Bytes(block)),
                    1 => throw new OperationCanceledException(ct),
                    2 => throw new ArgumentException("the picture or the options are not valid"),
                    4 => throw new InsufficientMemoryException($"There is not enough free memory to trace this picture ({image.Width}×{image.Height} pixels). Close other programs, or make the picture smaller."),
                    _ => throw new InvalidOperationException("The tracing engine stopped: " + System.Text.Encoding.UTF8.GetString(Bytes(block))),
                };
            }
            finally
            {
                if (block.Data != 0) vecto_free(block);
            }
        }
        finally
        {
            Marshal.FreeHGlobal(flag);
        }
    }

    static byte[] Bytes(Block block)
    {
        var bytes = new byte[checked((int)block.Length)];
        if (bytes.Length > 0) Marshal.Copy(block.Data, bytes, 0, bytes.Length);
        return bytes;
    }

    ref struct Reader(ReadOnlySpan<byte> data)
    {
        ReadOnlySpan<byte> _data = data;

        ReadOnlySpan<byte> Take(int n)
        {
            var part = _data[..n];
            _data = _data[n..];
            return part;
        }

        public int Int() => BinaryPrimitives.ReadInt32LittleEndian(Take(4));
        public bool Flag() => Int() != 0;
        public double Num() => BinaryPrimitives.ReadDoubleLittleEndian(Take(8));
        public Vec2 Point() => new(Num(), Num());
        public Rgba32 Color() { var c = Take(4); return new Rgba32(c[0], c[1], c[2], c[3]); }

        public List<CubicBezier> Curves()
        {
            int n = Int();
            var list = new List<CubicBezier>(n);
            for (int i = 0; i < n; i++) list.Add(new CubicBezier(Point(), Point(), Point(), Point()));
            return list;
        }

        public double[] Nums(int n)
        {
            var values = new double[n];
            for (int i = 0; i < n; i++) values[i] = Num();
            return values;
        }

        public int[] Ints(int n)
        {
            var values = new int[n];
            for (int i = 0; i < n; i++) values[i] = Int();
            return values;
        }
    }

    /// <summary>Mirrors <c>encode</c> in engine/src/ffi.rs.</summary>
    static TraceResult Read(ReadOnlySpan<byte> data)
    {
        var r = new Reader(data);
        int w = r.Int(), h = r.Int();
        var palette = new List<PaletteEntry>();
        for (int n = r.Int(); n > 0; n--)
        {
            var color = r.Color();
            int count = r.Int();
            palette.Add(new PaletteEntry { Color = color, PixelCount = count, Gradient = r.Flag() ? ReadGradient(ref r) : null });
        }
        var regions = new List<RegionPath>();
        for (int n = r.Int(); n > 0; n--)
        {
            int index = r.Int(), area = r.Int(), count = r.Int();
            var loops = new List<List<CubicBezier>>(count);
            for (int i = 0; i < count; i++) loops.Add(r.Curves());
            regions.Add(new RegionPath { PaletteIndex = index, Area = area, Loops = loops });
        }
        var strokes = new List<StrokePath>();
        for (int n = r.Int(); n > 0; n--)
            strokes.Add(new StrokePath { PaletteIndex = r.Int(), Width = r.Num(), Closed = r.Flag(), Segments = r.Curves(), Dash = r.Nums(r.Int()), DashOffset = r.Num() });

        int textRows = r.Int(), gradients = r.Int(), chains = r.Int(), nodes = r.Int();
        int paletteMs = r.Int(), segmentMs = r.Int(), boundaryMs = r.Int(), fitMs = r.Int(), totalMs = r.Int();
        var p = new EffectiveParams
        {
            Style = (ImageStyle)r.Int(), MaxColors = r.Int(), MinRegionArea = r.Int(), SmoothIterations = r.Int(), Seed = r.Int(),
            ExactPalette = r.Flag(), ExcludeEdgeSamples = r.Flag(), MergeClusters = r.Flag(), MedianPrefilter = r.Flag(),
            Noisy = r.Flag(), Textured = r.Flag(), CurveFitting = r.Flag(),
            MergeThreshold = r.Num(), NoiseShare = r.Num(), SmoothLambda = r.Num(), SmoothClamp = r.Num(),
            CornerThresholdDeg = r.Num(), CornerKeepDeg = r.Num(), SubpixelMaxShift = r.Num(), CornerRelocateMaxShift = r.Num(),
            AngleSnapDeg = r.Num(), FitToleranceSq = r.Num(), PolygonEpsilon = r.Num(),
        };
        return new TraceResult
        {
            Document = new VectorDocument { Width = w, Height = h, Palette = palette, Regions = regions, Strokes = strokes },
            Width = w, Height = h, LabelMap = r.Ints(w * h),
            Diagnostics = new TraceDiagnostics
            {
                Params = p, RegionCount = regions.Count, StrokeCount = strokes.Count, TextRows = textRows, GradientCount = gradients,
                ChainCount = chains, NodeCount = nodes, PaletteMs = paletteMs, SegmentMs = segmentMs, BoundaryMs = boundaryMs, FitMs = fitMs, TotalMs = totalMs,
            },
        };
    }

    static Gradient ReadGradient(ref Reader r)
    {
        bool radial = r.Flag();
        Vec2 start = r.Point(), end = r.Point();
        double rx = r.Num(), ry = r.Num();
        var stops = new GradientStop[r.Int()];
        for (int i = 0; i < stops.Length; i++) stops[i] = new GradientStop(r.Num(), r.Color());
        return new Gradient { Radial = radial, Start = start, End = end, RadiusX = rx, RadiusY = ry, Stops = stops };
    }
}
