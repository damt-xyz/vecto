using System.Globalization;

namespace Vecto.Core;

public enum LengthUnit { Pixel, Millimeter, Centimeter, Inch }

/// <summary>How large a drawing comes out: what one of its pixels measures there.</summary>
public readonly record struct Measure(double PerPixel, LengthUnit Unit);

/// <summary>Gives a drawing its size outside the computer, and cuts it down to what is drawn.</summary>
public static class Sizing
{
    /// <summary>The longest side a drawing can get. A PDF page ends at 200 inches.</summary>
    public const double MaxMillimeters = 5000;
    public const double MaxPixels = 20_000;
    /// <summary>Below this nobody can cut or print anything, and above it numbers in files have enough digits.</summary>
    const double MinMillimeters = 0.1;
    /// <summary>Dots per inch of a picture with a real size: what printers ask for.</summary>
    const double PrintDpi = 300;
    const double MaxPicture = 100_000_000;

    /// <summary>An inch in this unit. Pixels are those of the web, 96 to the inch.</summary>
    public static double PerInch(LengthUnit unit) => unit switch
    {
        LengthUnit.Pixel => 96, LengthUnit.Millimeter => 25.4, LengthUnit.Centimeter => 2.54, _ => 1,
    };

    public static double Convert(double length, LengthUnit from, LengthUnit to) => length / PerInch(from) * PerInch(to);

    public static double Longest(LengthUnit unit) => unit == LengthUnit.Pixel ? MaxPixels : Convert(MaxMillimeters, LengthUnit.Millimeter, unit);

    /// <summary>The drawing with this width or height; the other side follows. Too much or too little becomes the most or the least there is.</summary>
    public static VectorDocument Sized(VectorDocument doc, double length, LengthUnit unit, bool height = false)
    {
        double perPixel = length / (height ? doc.Height : doc.Width), longer = Math.Max(doc.Width, doc.Height);
        double least = unit == LengthUnit.Pixel ? 1 : Convert(MinMillimeters, LengthUnit.Millimeter, unit);
        return With(doc, new Measure(Math.Clamp(perPixel, least / longer, Longest(unit) / longer), unit));
    }

    /// <summary>Reads 100mm, 10 cm, 4in, 800px or 800, with a point or a comma.</summary>
    public static bool TryParse(string text, out double length, out LengthUnit unit)
    {
        text = text.Trim();
        unit = LengthUnit.Pixel;
        foreach (var (ending, meant) in new[] { ("mm", LengthUnit.Millimeter), ("cm", LengthUnit.Centimeter), ("in", LengthUnit.Inch), ("\"", LengthUnit.Inch), ("px", LengthUnit.Pixel) })
            if (text.EndsWith(ending, StringComparison.OrdinalIgnoreCase))
            {
                (unit, text) = (meant, text[..^ending.Length]);
                break;
            }
        return TryNumber(text, out length);
    }

    public static bool TryNumber(string text, out double length) =>
        double.TryParse(text.Trim().Replace(',', '.'), NumberStyles.AllowDecimalPoint, CultureInfo.InvariantCulture, out length) && length > 0 && double.IsFinite(length);

    /// <summary>How many pixels a picture of this drawing has: 300 per inch when it has a real size, fewer only when it gets too large.</summary>
    public static (int Width, int Height, double Dpi) Picture(VectorDocument doc)
    {
        var size = doc.Size ?? new Measure(1, LengthUnit.Pixel);
        double dpi = size.Unit == LengthUnit.Pixel ? 96 : PrintDpi;
        double scale = size.PerPixel / PerInch(size.Unit) * dpi;
        double most = Math.Min(MaxPixels / Math.Max(doc.Width, doc.Height), Math.Sqrt(MaxPicture / (doc.Width * doc.Height)));
        if (scale > most) (scale, dpi) = (most, dpi * most / scale);
        return (Math.Max(1, (int)Math.Round(doc.Width * scale)), Math.Max(1, (int)Math.Round(doc.Height * scale)), dpi);
    }

    /// <summary>Is there an empty edge around what is drawn, worth cutting off?</summary>
    public static bool HasEmptyEdge(VectorDocument doc) =>
        Bounds(doc) is var (left, top, right, bottom) && (left > 0.5 || top > 0.5 || right < doc.Width - 0.5 || bottom < doc.Height - 0.5);

    /// <summary>Only as large as what is drawn, to the hundredth of a pixel, so that a width of 100 mm is the width of the shape.</summary>
    public static VectorDocument Trimmed(VectorDocument doc)
    {
        if (Bounds(doc) is not var (left, top, right, bottom)) return doc;
        // what reaches over the edge of the picture was never seen
        (left, top, right, bottom) = (Math.Max(0, left), Math.Max(0, top), Math.Min(doc.Width, right), Math.Min(doc.Height, bottom));
        if (right - left < 0.01 || bottom - top < 0.01) return doc;
        var by = new Vec2(-left, -top);
        CubicBezier Moved(CubicBezier s) => new(s.P0 + by, s.P1 + by, s.P2 + by, s.P3 + by);
        return new VectorDocument
        {
            Width = right - left, Height = bottom - top, Size = doc.Size,
            Palette = doc.Palette.Select(p => p.Gradient is not { } g ? p : new PaletteEntry
            {
                Color = p.Color, PixelCount = p.PixelCount,
                Gradient = new Gradient { Radial = g.Radial, Start = g.Start + by, End = g.End + by, RadiusX = g.RadiusX, RadiusY = g.RadiusY, Stops = g.Stops },
            }).ToList(),
            Regions = doc.Regions.Select(r => new RegionPath { PaletteIndex = r.PaletteIndex, Area = r.Area, Loops = r.Loops.Select(l => l.Select(Moved).ToList()).ToList() }).ToList(),
            Strokes = doc.Strokes.Select(s => new StrokePath
            {
                PaletteIndex = s.PaletteIndex, Width = s.Width, Closed = s.Closed, Dash = s.Dash, DashOffset = s.DashOffset, Segments = s.Segments.Select(Moved).ToList(),
            }).ToList(),
        };
    }

    static VectorDocument With(VectorDocument doc, Measure size) =>
        new() { Width = doc.Width, Height = doc.Height, Palette = doc.Palette, Regions = doc.Regions, Strokes = doc.Strokes, Size = size };

    static (double Left, double Top, double Right, double Bottom)? Bounds(VectorDocument doc)
    {
        double left = double.MaxValue, top = double.MaxValue, right = double.MinValue, bottom = double.MinValue;
        void Add(IEnumerable<CubicBezier> pieces, double around)
        {
            foreach (var s in pieces)
            {
                var (x0, x1) = Range(s.P0.X, s.P1.X, s.P2.X, s.P3.X);
                var (y0, y1) = Range(s.P0.Y, s.P1.Y, s.P2.Y, s.P3.Y);
                left = Math.Min(left, x0 - around);
                right = Math.Max(right, x1 + around);
                top = Math.Min(top, y0 - around);
                bottom = Math.Max(bottom, y1 + around);
            }
        }
        foreach (var loop in doc.Regions.SelectMany(r => r.Loops)) Add(loop, 0);
        foreach (var stroke in doc.Strokes) Add(stroke.Segments, stroke.Width / 2);
        return left > right ? null : (left, top, right, bottom);
    }

    /// <summary>The least and the most one coordinate of a curve reaches: at its ends, or where it turns.</summary>
    static (double Least, double Most) Range(double p0, double p1, double p2, double p3)
    {
        double least = Math.Min(p0, p3), most = Math.Max(p0, p3);
        if (Math.Min(p1, p2) >= least && Math.Max(p1, p2) <= most) return (least, most);
        double a = p3 - 3 * p2 + 3 * p1 - p0, b = 2 * (p2 - 2 * p1 + p0), c = p1 - p0;
        if (Math.Abs(a) < 1e-12)
        {
            if (Math.Abs(b) > 1e-12) At(-c / b);
        }
        else if (b * b - 4 * a * c is var d && d >= 0)
        {
            At((-b + Math.Sqrt(d)) / (2 * a));
            At((-b - Math.Sqrt(d)) / (2 * a));
        }
        return (least, most);

        void At(double t)
        {
            if (!(t > 0 && t < 1)) return;
            double m = 1 - t, v = m * m * m * p0 + 3 * m * m * t * p1 + 3 * m * t * t * p2 + t * t * t * p3;
            (least, most) = (Math.Min(least, v), Math.Max(most, v));
        }
    }
}
