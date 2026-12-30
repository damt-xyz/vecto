using System.Windows;
using System.Windows.Media;
using System.Windows.Media.Imaging;
using Vecto.Core;

namespace Vecto.App;

internal static class VectorRendering
{
    /// <summary>Vector document → WPF DrawingImage; stays crisp at any zoom because it re-renders as geometry.</summary>
    public static ImageSource ToDrawingImage(VectorDocument doc)
    {
        var image = new DrawingImage(ToDrawing(doc));
        image.Freeze();
        return image;
    }

    /// <summary>The drawing in picture coordinates, or only what one palette entry paints of it.</summary>
    /// <param name="seams">Closed with thin lines underneath, one screen pixel wide at this zoom (<see cref="Seams"/>).</param>
    public static Drawing ToDrawing(VectorDocument doc, int? only = null, IReadOnlyList<Seams.Border>? seams = null, double zoom = 1)
    {
        var group = new DrawingGroup
        {
            ClipGeometry = new RectangleGeometry(new Rect(0, 0, doc.Width, doc.Height)),
        };
        // transparent canvas rect keeps bounds equal to the full image even when shapes don't cover it
        group.Children.Add(new GeometryDrawing(
            Brushes.Transparent, null, new RectangleGeometry(new Rect(0, 0, doc.Width, doc.Height))));
        foreach (var color in (seams ?? []).GroupBy(s => s.PaletteIndex))
        {
            var geometry = new StreamGeometry();
            using (var g = geometry.Open())
                foreach (var border in color)
                {
                    g.BeginFigure(P(border.Pieces[0].P0), isFilled: false, border.Closed);
                    foreach (var seg in border.Pieces) g.BezierTo(P(seg.P1), P(seg.P2), P(seg.P3), isStroked: true, isSmoothJoin: true);
                }
            geometry.Freeze();
            var pen = new Pen(ToBrush(doc.Palette[color.Key]), Seams.Width / Math.Max(zoom, 0.01));
            pen.Freeze();
            group.Children.Add(new GeometryDrawing(null, pen, geometry));
        }
        foreach (var region in doc.Regions)
        {
            if (only is { } index && region.PaletteIndex != index) continue;
            var geometry = new StreamGeometry { FillRule = FillRule.Nonzero };
            using (var g = geometry.Open())
            {
                foreach (var loop in region.Loops)
                {
                    if (loop.Count == 0) continue;
                    g.BeginFigure(P(loop[0].P0), isFilled: true, isClosed: true);
                    foreach (var seg in loop)
                        g.BezierTo(P(seg.P1), P(seg.P2), P(seg.P3), isStroked: false, isSmoothJoin: false);
                }
            }
            geometry.Freeze();
            var brush = ToBrush(doc.Palette[region.PaletteIndex]);
            group.Children.Add(new GeometryDrawing(brush, null, geometry));
        }
        foreach (var stroke in doc.Strokes)
        {
            if (stroke.Segments.Count == 0 || (only is { } index && stroke.PaletteIndex != index)) continue;
            var c = doc.Palette[stroke.PaletteIndex].Color;
            var pen = new Pen(new SolidColorBrush(Color.FromRgb(c.R, c.G, c.B)), stroke.Width)
            {
                StartLineCap = PenLineCap.Round, EndLineCap = PenLineCap.Round,
                LineJoin = PenLineJoin.Round,
            };
            if (stroke.Dash.Length > 0)
            {
                // a pen counts its dashes in line widths
                pen.DashStyle = new DashStyle(stroke.Dash.Select(d => d / stroke.Width), stroke.DashOffset / stroke.Width);
                pen.DashCap = PenLineCap.Round;
            }
            pen.Freeze();
            group.Children.Add(new GeometryDrawing(null, pen, StrokeGeometry(stroke)));
        }
        group.Freeze();
        return group;

        static Point P(Vec2 v) => new(v.X, v.Y);
    }

    /// <summary>The entry's flat colour, or its gradient in image coordinates (frozen).</summary>
    public static Brush ToBrush(PaletteEntry entry)
    {
        Brush brush;
        if (entry.Gradient is not { } g)
            brush = new SolidColorBrush(Color.FromRgb(entry.Color.R, entry.Color.G, entry.Color.B));
        else
        {
            var stops = new GradientStopCollection(g.Stops.Select(s => new System.Windows.Media.GradientStop(
                Color.FromRgb(s.Color.R, s.Color.G, s.Color.B), s.Offset)));
            var start = new Point(g.Start.X, g.Start.Y);
            brush = g.Radial
                ? new RadialGradientBrush(stops) { Center = start, GradientOrigin = start, RadiusX = g.RadiusX, RadiusY = g.RadiusY, MappingMode = BrushMappingMode.Absolute }
                : new LinearGradientBrush(stops, start, new Point(g.End.X, g.End.Y)) { MappingMode = BrushMappingMode.Absolute };
        }
        brush.Freeze();
        return brush;
    }

    /// <summary>The entry's paint for a small square: a gradient runs from left to right.</summary>
    public static Brush ToSwatchBrush(PaletteEntry entry)
    {
        if (entry.Gradient is not { } g) return ToBrush(entry);
        var brush = new LinearGradientBrush(new GradientStopCollection(g.Stops.Select(s => new System.Windows.Media.GradientStop(
            Color.FromRgb(s.Color.R, s.Color.G, s.Color.B), s.Offset))), 0);
        brush.Freeze();
        return brush;
    }

    /// <summary>Path outlines + node markers over a transparent canvas; stroke/marker sizes are in
    /// screen pixels (divided by zoom), so callers must rebuild when the zoom changes.</summary>
    public static ImageSource ToWireframeImage(VectorDocument doc, double zoom)
    {
        double t = 1.0 / Math.Max(zoom, 0.01);
        var group = new DrawingGroup
        {
            // strokes/markers overhang the canvas at the border; clipping keeps the image
            // bounds exactly doc-sized so both panes stay in scale
            ClipGeometry = new RectangleGeometry(new Rect(0, 0, doc.Width, doc.Height)),
        };
        group.Children.Add(new GeometryDrawing(
            Brushes.Transparent, null, new RectangleGeometry(new Rect(0, 0, doc.Width, doc.Height))));

        var outlines = new GeometryGroup();
        int nodeTotal = 0;
        foreach (var region in doc.Regions)
        {
            var geometry = new StreamGeometry();
            using (var g = geometry.Open())
            {
                foreach (var loop in region.Loops)
                {
                    if (loop.Count == 0) continue;
                    nodeTotal += loop.Count;
                    g.BeginFigure(P(loop[0].P0), isFilled: false, isClosed: true);
                    foreach (var seg in loop)
                        g.BezierTo(P(seg.P1), P(seg.P2), P(seg.P3), isStroked: true, isSmoothJoin: false);
                }
            }
            geometry.Freeze();
            outlines.Children.Add(geometry);
        }
        foreach (var stroke in doc.Strokes)
        {
            if (stroke.Segments.Count == 0) continue;
            outlines.Children.Add(StrokeGeometry(stroke));
            nodeTotal += StrokeAnchors(stroke).Count();
        }
        outlines.Freeze();
        var line = new SolidColorBrush(Color.FromRgb(0x0c, 0x8c, 0xe9));
        line.Freeze();
        var pen = new Pen(line, t);
        pen.Freeze();
        group.Children.Add(new GeometryDrawing(null, pen, outlines));

        // marker rects are per-node WPF objects; past ~20k the view stops being interactive
        if (nodeTotal <= 20_000)
        {
            var markers = new GeometryGroup();
            double r = 2 * t;
            foreach (var region in doc.Regions)
                foreach (var loop in region.Loops)
                    foreach (var seg in loop)
                        markers.Children.Add(new RectangleGeometry(new Rect(seg.P0.X - r, seg.P0.Y - r, 2 * r, 2 * r)));
            foreach (var stroke in doc.Strokes)
                foreach (var anchor in StrokeAnchors(stroke))
                    markers.Children.Add(new RectangleGeometry(new Rect(anchor.X - r, anchor.Y - r, 2 * r, 2 * r)));
            markers.Freeze();
            var edge = new Pen(line, t);
            edge.Freeze();
            group.Children.Add(new GeometryDrawing(Brushes.White, edge, markers));
        }
        group.Freeze();
        var image = new DrawingImage(group);
        image.Freeze();
        return image;

        static Point P(Vec2 v) => new(v.X, v.Y);
    }

    static StreamGeometry StrokeGeometry(StrokePath stroke)
    {
        var geometry = new StreamGeometry();
        using (var g = geometry.Open())
        {
            if (stroke.Segments.Count > 0)
            {
                var start = stroke.Segments[0].P0;
                g.BeginFigure(new Point(start.X, start.Y), false, stroke.Closed);
                foreach (var seg in stroke.Segments)
                    g.BezierTo(new Point(seg.P1.X, seg.P1.Y), new Point(seg.P2.X, seg.P2.Y),
                        new Point(seg.P3.X, seg.P3.Y), true, false);
            }
        }
        geometry.Freeze();
        return geometry;
    }

    static IEnumerable<Vec2> StrokeAnchors(StrokePath stroke)
    {
        if (stroke.Segments.Count == 0) yield break;
        yield return stroke.Segments[0].P0;
        for (int i = 0; i < stroke.Segments.Count; i++)
        {
            var end = stroke.Segments[i].P3;
            if (i == stroke.Segments.Count - 1 && stroke.Closed && end == stroke.Segments[0].P0)
                continue;
            yield return end;
        }
    }

    /// <summary>RasterImage (RGBA) → frozen BitmapSource, for PNG encoding.</summary>
    public static BitmapSource ToBitmapSource(RasterImage img, double dpi = 96)
    {
        int w = img.Width, h = img.Height;
        var src = img.Pixels;
        var buf = new byte[src.Length];
        for (int i = 0; i < src.Length; i += 4)
        {
            buf[i] = src[i + 2];
            buf[i + 1] = src[i + 1];
            buf[i + 2] = src[i];
            buf[i + 3] = src[i + 3];
        }
        var bmp = BitmapSource.Create(w, h, dpi, dpi, PixelFormats.Bgra32, null, buf, w * 4);
        bmp.Freeze();
        return bmp;
    }
}
