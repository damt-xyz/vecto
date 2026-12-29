using System.Globalization;
using System.IO.Compression;
using System.Text;

namespace Vecto.Core;

/// <summary>
/// PDF 1.4 output: one page sized w×h pt (1 px = 1 pt), one filled path per region with
/// all loops as subpaths and nonzero winding (<c>f</c>) — holes wind opposite, so they
/// render as holes, exactly like the SVG output. Hand-assembled from text operators,
/// BCL only, culture-invariant by construction; the same document always produces
/// byte-identical bytes (no timestamps, explicit compression level).
/// </summary>
public static class PdfWriter
{
    public static void Write(VectorDocument doc, string path) => File.WriteAllBytes(path, Write(doc));

    public static byte[] Write(VectorDocument doc)
    {
        var content = new StringBuilder(1 << 16);
        // PDF has no per-page alpha in this model: documents whose regions don't tile the
        // page (transparent backgrounds) get a white page first, like a viewer would show
        if (!CoversPage(doc))
            content.Append("1 1 1 rg\n0 0 ").Append(doc.Width).Append(' ').Append(doc.Height).Append(" re f\n");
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

        var stream = Compress(Encoding.Latin1.GetBytes(content.ToString()));
        using var pdf = new MemoryStream();
        var gradients = Enumerable.Range(0, doc.Palette.Count).Where(i => doc.Palette[i].Gradient != null).ToList();
        var resources = gradients.Count == 0 ? "<< >>"
            : "<< /Pattern << " + string.Concat(gradients.Select((g, k) => FormattableString.Invariant($"/{PatternName(g)} {5 + k} 0 R "))) + ">> >>";
        var offsets = new long[4 + gradients.Count];
        void Put(string s) => pdf.Write(Encoding.Latin1.GetBytes(s));
        Put("%PDF-1.4\n%\u00E2\u00E3\u00CF\u00D3\n");
        offsets[0] = pdf.Position; Put("1 0 obj << /Type /Catalog /Pages 2 0 R >> endobj\n");
        offsets[1] = pdf.Position; Put("2 0 obj << /Type /Pages /Kids [3 0 R] /Count 1 >> endobj\n");
        offsets[2] = pdf.Position; Put(FormattableString.Invariant(
            $"3 0 obj << /Type /Page /Parent 2 0 R /MediaBox [0 0 {doc.Width} {doc.Height}] /Resources {resources} /Contents 4 0 R >> endobj\n"));
        offsets[3] = pdf.Position; Put(FormattableString.Invariant(
            $"4 0 obj << /Filter /FlateDecode /Length {stream.Length} >> stream\n"));
        pdf.Write(stream);
        Put("\nendstream endobj\n");
        for (int k = 0; k < gradients.Count; k++)
        {
            offsets[4 + k] = pdf.Position;
            Put(FormattableString.Invariant($"{5 + k} 0 obj {Pattern(doc.Palette[gradients[k]].Gradient!, doc.Height)} endobj\n"));
        }
        long xref = pdf.Position;
        Put(FormattableString.Invariant($"xref\n0 {offsets.Length + 1}\n0000000000 65535 f \n"));
        foreach (var o in offsets)
            Put(FormattableString.Invariant($"{o:D10} 00000 n \n"));
        Put(FormattableString.Invariant($"trailer << /Size {offsets.Length + 1} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n"));
        return pdf.ToArray();
    }

    static string PatternName(int paletteIndex) => "P" + (paletteIndex + 1).ToString(CultureInfo.InvariantCulture);

    /// <summary>
    /// A gradient as an axial or radial shading pattern. Coordinates are the image's own; the
    /// pattern matrix flips y (and stretches the circle of an elliptical gradient).
    /// </summary>
    static string Pattern(Gradient g, int height)
    {
        static string N(double v) => v.ToString("0.####", CultureInfo.InvariantCulture);
        static string Rgb(Rgba32 c) => $"{C(c.R)} {C(c.G)} {C(c.B)}";
        // the function covers offsets 0-1: constant up to the first stop and beyond the last
        var stops = g.Stops.ToList();
        if (stops[0].Offset > 0) stops.Insert(0, new(0, stops[0].Color));
        if (stops[^1].Offset < 1) stops.Add(new(1, stops[^1].Color));
        var parts = stops.Skip(1).Select((s, k) => $"<< /FunctionType 2 /Domain [0 1] /C0 [{Rgb(stops[k].Color)}] /C1 [{Rgb(s.Color)}] /N 1 >>").ToList();
        var function = parts.Count == 1 ? parts[0]
            : $"<< /FunctionType 3 /Domain [0 1] /Functions [{string.Join(" ", parts)}] /Bounds [{string.Join(" ", stops.Skip(1).SkipLast(1).Select(s => N(s.Offset)))}] /Encode [{string.Join(" ", parts.Select(_ => "0 1"))}] >>";
        var (matrix, coords, type) = g.Radial
            ? ($"{N(g.RadiusX)} 0 0 {N(-g.RadiusY)} {N(g.Start.X)} {N(height - g.Start.Y)}", "0 0 0 0 0 1", 3)
            : ($"1 0 0 -1 0 {height.ToString(CultureInfo.InvariantCulture)}", $"{N(g.Start.X)} {N(g.Start.Y)} {N(g.End.X)} {N(g.End.Y)}", 2);
        return $"<< /Type /Pattern /PatternType 2 /Matrix [{matrix}] /Shading << /ShadingType {type.ToString(CultureInfo.InvariantCulture)} /ColorSpace /DeviceRGB /Coords [{coords}] /Extend [true true] /Function {function} >> >>";
    }

    /// <summary>One loop as one subpath: move, line/curve operators, close. y is flipped
    /// (PDF origin is bottom-left); mirroring preserves the outer/hole winding relation.</summary>
    static void AppendLoop(StringBuilder sb, List<CubicBezier> loop, int height)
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
    static void AppendStroke(StringBuilder sb, StrokePath stroke, int height)
    {
        P(sb, stroke.Segments[0].P0.X, height - stroke.Segments[0].P0.Y);
        sb.Append(" m\n");
        foreach (var seg in stroke.Segments)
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
        if (stroke.Closed) sb.Append("h\n");
    }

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

    /// <summary>
    /// Whether the regions tile the whole page (opaque document). Same 16-sample
    /// quadrature the CLI planarity check uses; holes subtract because they wind opposite.
    /// </summary>
    static bool CoversPage(VectorDocument doc)
    {
        double sum = 0;
        foreach (var region in doc.Regions)
            foreach (var loop in region.Loops)
            {
                if (loop.Count == 0) continue;
                double signed = 0;
                var prev = loop[0].P0;
                foreach (var seg in loop)
                    for (int s = 1; s <= 16; s++)
                    {
                        var cur = seg.Eval(s / 16.0);
                        signed += prev.X * cur.Y - cur.X * prev.Y;
                        prev = cur;
                    }
                sum += signed * 0.5;
            }
        return Math.Abs(sum) >= 0.999 * (double)doc.Width * doc.Height;
    }
}
