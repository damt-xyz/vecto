using System.Globalization;
using System.Text;

namespace Vecto.Core;

/// <summary>
/// SVG 1.1 output in the same shape Vector Magic emits: one path per region, holes as
/// subpaths, 2-decimal coordinates, near-straight cubics collapsed to line commands.
/// Formatting is culture-invariant by construction.
/// </summary>
public static class SvgWriter
{
    public static string Write(VectorDocument doc)
    {
        var sb = new StringBuilder(1 << 16);
        sb.Append("<?xml version=\"1.0\" encoding=\"UTF-8\" ?>\n");
        sb.Append("<!DOCTYPE svg PUBLIC \"-//W3C//DTD SVG 1.1//EN\" \"http://www.w3.org/Graphics/SVG/1.1/DTD/svg11.dtd\">\n");
        // without a unit it is the web's pixel: the drawing opens as large as the picture was
        var size = doc.Size ?? new Measure(1, LengthUnit.Pixel);
        var unit = size.Unit switch { LengthUnit.Millimeter => "mm", LengthUnit.Centimeter => "cm", LengthUnit.Inch => "in", _ => "" };
        sb.Append("<svg width=\"").Append(N(doc.Width * size.PerPixel)).Append(unit).Append("\" height=\"").Append(N(doc.Height * size.PerPixel)).Append(unit)
          .Append("\" viewBox=\"0 0 ").Append(N(doc.Width)).Append(' ').Append(N(doc.Height))
          .Append("\" version=\"1.1\" xmlns=\"http://www.w3.org/2000/svg\">\n");
        AppendGradients(sb, doc.Palette);
        foreach (var region in doc.Regions)
        {
            var c = doc.Palette[region.PaletteIndex].Color;
            if (doc.Palette[region.PaletteIndex].Gradient != null)
                sb.Append("<path fill=\"url(#").Append(GradientId(region.PaletteIndex)).Append(')');
            else
                sb.Append("<path fill=\"#")
                  .Append(c.R.ToString("x2", CultureInfo.InvariantCulture))
                  .Append(c.G.ToString("x2", CultureInfo.InvariantCulture))
                  .Append(c.B.ToString("x2", CultureInfo.InvariantCulture));
            sb.Append("\" opacity=\"1.00\" d=\"");
            foreach (var loop in region.Loops) AppendLoop(sb, loop);
            sb.Append("\" />\n");
        }
        foreach (var stroke in doc.Strokes)
        {
            var c = doc.Palette[stroke.PaletteIndex].Color;
            sb.Append("<path fill=\"none\" stroke=\"#")
              .Append(c.R.ToString("x2", CultureInfo.InvariantCulture))
              .Append(c.G.ToString("x2", CultureInfo.InvariantCulture))
              .Append(c.B.ToString("x2", CultureInfo.InvariantCulture))
              .Append("\" stroke-width=\"").Append(F(stroke.Width))
              .Append("\" stroke-linecap=\"round\" stroke-linejoin=\"round\"");
            if (stroke.Dash.Length > 0)
                sb.Append(" stroke-dasharray=\"").AppendJoin(' ', stroke.Dash.Select(F))
                  .Append("\" stroke-dashoffset=\"").Append(F(stroke.DashOffset)).Append('"');
            sb.Append(" opacity=\"1.00\" d=\"");
            AppendStroke(sb, stroke);
            sb.Append("\" />\n");
        }
        sb.Append("</svg>\n");
        return sb.ToString();
    }

    static string GradientId(int paletteIndex) => "gradient-" + (paletteIndex + 1).ToString(CultureInfo.InvariantCulture);

    /// <summary>Gradient definitions in image coordinates; nothing at all for a document without gradients.</summary>
    static void AppendGradients(StringBuilder sb, List<PaletteEntry> palette)
    {
        if (palette.All(e => e.Gradient == null)) return;
        sb.Append("<defs>\n");
        for (int i = 0; i < palette.Count; i++)
        {
            if (palette[i].Gradient is not { } g) continue;
            var tag = g.Radial ? "radialGradient" : "linearGradient";
            sb.Append('<').Append(tag).Append(" id=\"").Append(GradientId(i)).Append("\" gradientUnits=\"userSpaceOnUse\" ");
            if (!g.Radial)
                sb.Append("x1=\"").Append(F(g.Start.X)).Append("\" y1=\"").Append(F(g.Start.Y))
                  .Append("\" x2=\"").Append(F(g.End.X)).Append("\" y2=\"").Append(F(g.End.Y)).Append("\">\n");
            else if (g.RadiusX == g.RadiusY)
                sb.Append("cx=\"").Append(F(g.Start.X)).Append("\" cy=\"").Append(F(g.Start.Y))
                  .Append("\" r=\"").Append(F(g.RadiusX)).Append("\">\n");
            else   // an ellipse is a unit circle, stretched and moved into place
                sb.Append("cx=\"0\" cy=\"0\" r=\"1\" gradientTransform=\"matrix(").Append(F(g.RadiusX)).Append(" 0 0 ").Append(F(g.RadiusY))
                  .Append(' ').Append(F(g.Start.X)).Append(' ').Append(F(g.Start.Y)).Append(")\">\n");
            foreach (var stop in g.Stops)
                sb.Append("<stop offset=\"").Append(stop.Offset.ToString("0.####", CultureInfo.InvariantCulture)).Append("\" stop-color=\"#")
                  .Append(stop.Color.R.ToString("x2", CultureInfo.InvariantCulture))
                  .Append(stop.Color.G.ToString("x2", CultureInfo.InvariantCulture))
                  .Append(stop.Color.B.ToString("x2", CultureInfo.InvariantCulture)).Append("\" />\n");
            sb.Append("</").Append(tag).Append(">\n");
        }
        sb.Append("</defs>\n");
    }

    static void AppendLoop(StringBuilder sb, List<CubicBezier> loop)
    {
        if (loop.Count == 0) return;
        sb.Append(" M ").Append(F(loop[0].P0.X)).Append(' ').Append(F(loop[0].P0.Y));
        foreach (var seg in loop)
        {
            if (seg.IsLine())
                sb.Append(" L ").Append(F(seg.P3.X)).Append(' ').Append(F(seg.P3.Y));
            else
                sb.Append(" C ")
                  .Append(F(seg.P1.X)).Append(' ').Append(F(seg.P1.Y)).Append(' ')
                  .Append(F(seg.P2.X)).Append(' ').Append(F(seg.P2.Y)).Append(' ')
                  .Append(F(seg.P3.X)).Append(' ').Append(F(seg.P3.Y));
        }
        sb.Append(" Z");
    }

    /// <summary>Stroked centerline path: same command grammar, but Z only closes true rings —
    /// an open stroke must not gain a closing chord.</summary>
    static void AppendStroke(StringBuilder sb, StrokePath stroke)
    {
        sb.Append(" M ").Append(F(stroke.Segments[0].P0.X)).Append(' ').Append(F(stroke.Segments[0].P0.Y));
        foreach (var seg in stroke.Segments)
        {
            if (seg.IsLine())
                sb.Append(" L ").Append(F(seg.P3.X)).Append(' ').Append(F(seg.P3.Y));
            else
                sb.Append(" C ")
                  .Append(F(seg.P1.X)).Append(' ').Append(F(seg.P1.Y)).Append(' ')
                  .Append(F(seg.P2.X)).Append(' ').Append(F(seg.P2.Y)).Append(' ')
                  .Append(F(seg.P3.X)).Append(' ').Append(F(seg.P3.Y));
        }
        if (stroke.Closed) sb.Append(" Z");
    }

    static string N(double v) => v.ToString("0.####", CultureInfo.InvariantCulture);

    static string F(double v) => v.ToString("0.00", CultureInfo.InvariantCulture);
}
