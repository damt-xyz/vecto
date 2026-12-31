using System.Globalization;
using System.IO.Compression;
using System.Text;

namespace Vecto.Core;

/// <summary>
/// PDF 1.4 output: one page in the size of the drawing (1 px = 1 pt without one), one filled path per region with
/// all loops as subpaths and nonzero winding (<c>f</c>) — holes wind opposite, so they
/// render as holes, exactly like the SVG output. Where nothing is drawn the page is empty: a viewer shows it white,
/// and a print shop or another program puts it on its own background. Hand-assembled from text operators,
/// BCL only, culture-invariant by construction; the same document always produces
/// byte-identical bytes (no timestamps, explicit compression level).
/// </summary>
public static class PdfWriter
{
    /// <param name="closed">Closes the light lines between shapes with thin lines under them (<see cref="Seams"/>).</param>
    public static void Write(VectorDocument doc, string path, bool closed = false) => File.WriteAllBytes(path, Write(doc, closed));

    /// <summary>Points on the page for one unit of the drawing.</summary>
    internal static double Scale(VectorDocument doc) =>
        doc.Size is not { } size ? 1 : size.Unit == LengthUnit.Pixel ? size.PerPixel : size.PerPixel / Sizing.PerInch(size.Unit) * 72;

    internal static List<int> Gradients(VectorDocument doc) => Enumerable.Range(0, doc.Palette.Count).Where(i => doc.Palette[i].Gradient != null).ToList();

    /// <summary>The drawing itself; <see cref="EpsWriter"/> teaches PostScript the same operators.</summary>
    internal static string Content(VectorDocument doc, bool closed)
    {
        var content = new StringBuilder(1 << 16);
        double scale = Scale(doc);
        if (scale != 1) content.Append(N(scale)).Append(" 0 0 ").Append(N(scale)).Append(" 0 0 cm\n");
        if (closed && Seams.Of(doc) is { Count: > 0 } seams)
        {
            // a point of the page is a little more than a pixel of the screen when a page is read at its own size
            content.Append(N(1 / scale)).Append(" w\n1 j\n");
            foreach (var color in seams.GroupBy(s => s.PaletteIndex))
            {
                var c = doc.Palette[color.Key].Color;
                if (doc.Palette[color.Key].Gradient != null)
                    content.Append("/Pattern CS\n/").Append(PatternName(color.Key)).Append(" SCN\n");
                else
                    content.Append(C(c.R)).Append(' ').Append(C(c.G)).Append(' ').Append(C(c.B)).Append(" RG\n");
                foreach (var border in color) AppendPieces(content, border.Pieces, border.Closed, doc.Height);
                content.Append("S\n");
            }
        }
        foreach (var region in doc.Regions)
        {
            if (!region.Loops.Any(l => l.Count > 0)) continue;
            var c = doc.Palette[region.PaletteIndex].Color;
            if (doc.Palette[region.PaletteIndex].Gradient != null)
                content.Append("/Pattern cs\n/").Append(PatternName(region.PaletteIndex)).Append(" scn\n");
            else
                content.Append(C(c.R)).Append(' ').Append(C(c.G)).Append(' ').Append(C(c.B)).Append(" rg\n");
            foreach (var loop in region.Loops)
                AppendLoop(content, loop, doc.Height);
            content.Append("f\n");
        }
        foreach (var stroke in doc.Strokes)
        {
            var c = doc.Palette[stroke.PaletteIndex].Color;
            content.Append(C(c.R)).Append(' ').Append(C(c.G)).Append(' ').Append(C(c.B)).Append(" RG\n");
            content.Append(stroke.Width.ToString("0.00", CultureInfo.InvariantCulture)).Append(" w\n");
            content.Append("1 J\n1 j\n");
            bool dashed = stroke.Dash.Length > 0;
            if (dashed)
                content.Append('[').AppendJoin(' ', stroke.Dash.Select(D)).Append("] ").Append(D(stroke.DashOffset)).Append(" d\n");
            AppendStroke(content, stroke, doc.Height);
            content.Append("S\n");
            if (dashed) content.Append("[] 0 d\n");
        }
        return content.ToString();
    }

    public static byte[] Write(VectorDocument doc, bool closed = false)
    {
        double scale = Scale(doc);
        var stream = Compress(Encoding.Latin1.GetBytes(Content(doc, closed)));
        using var pdf = new MemoryStream();
        var gradients = Gradients(doc);
        var resources = gradients.Count == 0 ? "<< >>"
            : "<< /Pattern << " + string.Concat(gradients.Select((g, k) => FormattableString.Invariant($"/{PatternName(g)} {5 + k} 0 R "))) + ">> >>";
        var offsets = new long[4 + gradients.Count];
        void Put(string s) => pdf.Write(Encoding.Latin1.GetBytes(s));
        Put("%PDF-1.4\n%\u00E2\u00E3\u00CF\u00D3\n");
        offsets[0] = pdf.Position; Put("1 0 obj << /Type /Catalog /Pages 2 0 R >> endobj\n");
        offsets[1] = pdf.Position; Put("2 0 obj << /Type /Pages /Kids [3 0 R] /Count 1 >> endobj\n");
        offsets[2] = pdf.Position; Put(FormattableString.Invariant(
            $"3 0 obj << /Type /Page /Parent 2 0 R /MediaBox [0 0 {N(doc.Width * scale)} {N(doc.Height * scale)}] /Resources {resources} /Contents 4 0 R >> endobj\n"));
        offsets[3] = pdf.Position; Put(FormattableString.Invariant(
            $"4 0 obj << /Filter /FlateDecode /Length {stream.Length} >> stream\n"));
        pdf.Write(stream);
        Put("\nendstream endobj\n");
        for (int k = 0; k < gradients.Count; k++)
        {
            offsets[4 + k] = pdf.Position;
            Put(FormattableString.Invariant($"{5 + k} 0 obj {Pattern(doc.Palette[gradients[k]].Gradient!, doc.Height, scale)} endobj\n"));
        }
        long xref = pdf.Position;
        Put(FormattableString.Invariant($"xref\n0 {offsets.Length + 1}\n0000000000 65535 f \n"));
        foreach (var o in offsets)
            Put(FormattableString.Invariant($"{o:D10} 00000 n \n"));
        Put(FormattableString.Invariant($"trailer << /Size {offsets.Length + 1} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n"));
        return pdf.ToArray();
    }

    internal static string PatternName(int paletteIndex) => "P" + (paletteIndex + 1).ToString(CultureInfo.InvariantCulture);

    /// <summary>
    /// A gradient as an axial or radial shading pattern. Coordinates are the image's own; the
    /// pattern matrix flips y (and stretches the circle of an elliptical gradient). It counts from the page and not from
    /// the scaled drawing.
    /// </summary>
    static string Pattern(Gradient g, double height, double scale)
    {
        var (shading, matrix) = Shading(g, height, scale);
        return $"<< /Type /Pattern /PatternType 2 /Matrix {matrix} /Shading {shading} >>";
    }

    internal static (string Shading, string Matrix) Shading(Gradient g, double height, double scale)
    {
        static string Rgb(Rgba32 c) => $"{C(c.R)} {C(c.G)} {C(c.B)}";
        // the function covers offsets 0-1: constant up to the first stop and beyond the last
        var stops = g.Stops.ToList();
        if (stops[0].Offset > 0) stops.Insert(0, new(0, stops[0].Color));
        if (stops[^1].Offset < 1) stops.Add(new(1, stops[^1].Color));
        var parts = stops.Skip(1).Select((s, k) => $"<< /FunctionType 2 /Domain [0 1] /C0 [{Rgb(stops[k].Color)}] /C1 [{Rgb(s.Color)}] /N 1 >>").ToList();
        var function = parts.Count == 1 ? parts[0]
            : $"<< /FunctionType 3 /Domain [0 1] /Functions [{string.Join(" ", parts)}] /Bounds [{string.Join(" ", stops.Skip(1).SkipLast(1).Select(s => N(s.Offset)))}] /Encode [{string.Join(" ", parts.Select(_ => "0 1"))}] >>";
        var (matrix, coords, type) = g.Radial
            ? ($"{N(g.RadiusX * scale)} 0 0 {N(-g.RadiusY * scale)} {N(g.Start.X * scale)} {N((height - g.Start.Y) * scale)}", "0 0 0 0 0 1", 3)
            : ($"{N(scale)} 0 0 {N(-scale)} 0 {N(height * scale)}", $"{N(g.Start.X)} {N(g.Start.Y)} {N(g.End.X)} {N(g.End.Y)}", 2);
        return ($"<< /ShadingType {type.ToString(CultureInfo.InvariantCulture)} /ColorSpace /DeviceRGB /Coords [{coords}] /Extend [true true] /Function {function} >>", $"[{matrix}]");
    }

    /// <summary>One loop as one subpath: move, line/curve operators, close. y is flipped
    /// (PDF origin is bottom-left); mirroring preserves the outer/hole winding relation.</summary>
    static void AppendLoop(StringBuilder sb, List<CubicBezier> loop, double height)
    {
        if (loop.Count == 0) return;
        P(sb, loop[0].P0.X, height - loop[0].P0.Y);
        sb.Append(" m\n");
        foreach (var seg in loop)
        {
            if (seg.IsLine())
            {
                P(sb, seg.P3.X, height - seg.P3.Y);
                sb.Append(" l\n");
            }
            else
            {
                P(sb, seg.P1.X, height - seg.P1.Y);
                sb.Append(' ');
                P(sb, seg.P2.X, height - seg.P2.Y);
                sb.Append(' ');
                P(sb, seg.P3.X, height - seg.P3.Y);
                sb.Append(" c\n");
            }
        }
        sb.Append("h\n");
    }

    /// <summary>Stroked centerline path: same operators, but h only closes true rings — an open
    /// stroke must not gain a closing chord. Stroked, not filled, by the caller's S.</summary>
    static void AppendStroke(StringBuilder sb, StrokePath stroke, double height) => AppendPieces(sb, stroke.Segments, stroke.Closed, height);

    static void AppendPieces(StringBuilder sb, List<CubicBezier> pieces, bool closed, double height)
    {
        P(sb, pieces[0].P0.X, height - pieces[0].P0.Y);
        sb.Append(" m\n");
        foreach (var seg in pieces)
        {
            if (seg.IsLine())
            {
                P(sb, seg.P3.X, height - seg.P3.Y);
                sb.Append(" l\n");
            }
            else
            {
                P(sb, seg.P1.X, height - seg.P1.Y);
                sb.Append(' ');
                P(sb, seg.P2.X, height - seg.P2.Y);
                sb.Append(' ');
                P(sb, seg.P3.X, height - seg.P3.Y);
                sb.Append(" c\n");
            }
        }
        if (closed) sb.Append("h\n");
    }

    internal static string N(double v) => v.ToString("0.######", CultureInfo.InvariantCulture);

    static string D(double v) => v.ToString("0.00", CultureInfo.InvariantCulture);

    static void P(StringBuilder sb, double x, double y)
    {
        sb.Append(x.ToString("0.00", CultureInfo.InvariantCulture));
        sb.Append(' ');
        sb.Append(y.ToString("0.00", CultureInfo.InvariantCulture));
    }

    /// <summary>Fill colour component in 0–1, 3 decimals (error well under 1/255).</summary>
    static string C(byte v) => (v / 255.0).ToString("0.###", CultureInfo.InvariantCulture);

    static byte[] Compress(byte[] data)
    {
        using var raw = new MemoryStream();
        using (var zlib = new ZLibStream(raw, CompressionLevel.Optimal, leaveOpen: true))
            zlib.Write(data, 0, data.Length);
        return raw.ToArray();
    }
}
