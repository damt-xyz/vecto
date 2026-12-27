using System.Runtime.CompilerServices;

namespace Vecto.Core;

public readonly record struct GradientStop(double Offset, Rgba32 Color);

/// <summary>
/// A linear or radial colour gradient in image coordinates, with the semantics every output
/// format shares: colours interpolate in sRGB between the stops and stay constant beyond them.
/// </summary>
public sealed class Gradient
{
    public bool Radial { get; init; }
    /// <summary>Linear: where offset 0 lies. Radial: the centre.</summary>
    public Vec2 Start { get; init; }
    /// <summary>Linear: where offset 1 lies.</summary>
    public Vec2 End { get; init; }
    /// <summary>Radial: horizontal radius at offset 1.</summary>
    public double RadiusX { get; init; }
    /// <summary>Radial: vertical radius at offset 1; differs from <see cref="RadiusX"/> for an ellipse.</summary>
    public double RadiusY { get; init; }
    /// <summary>At least two, in order of offset, each offset in 0–1.</summary>
    public required IReadOnlyList<GradientStop> Stops
    {
        get => _stops;
        init => _stops = value.ToArray();
    }
    readonly GradientStop[] _stops = [];

    /// <summary>Position along the gradient; 0 and 1 are its ends, values outside are possible.</summary>
    public double OffsetAt(double x, double y)
    {
        if (Radial)
        {
            double dx = (x - Start.X) / RadiusX, dy = (y - Start.Y) / RadiusY;
            return Math.Sqrt(dx * dx + dy * dy);
        }
        double ux = End.X - Start.X, uy = End.Y - Start.Y;
        return ((x - Start.X) * ux + (y - Start.Y) * uy) / (ux * ux + uy * uy);
    }

    /// <summary>Unrounded colour (0–255 per channel) at a point of the image.</summary>
    [MethodImpl(MethodImplOptions.AggressiveOptimization)]
    public (double R, double G, double B) ColorAt(double x, double y)
    {
        double t = OffsetAt(x, y);
        var a = _stops[0];
        if (t <= a.Offset) return (a.Color.R, a.Color.G, a.Color.B);
        for (int i = 1; i < _stops.Length; i++)
        {
            ref readonly var b = ref _stops[i];
            if (t < b.Offset)
            {
                double s = (t - a.Offset) / (b.Offset - a.Offset);
                return (a.Color.R + s * (b.Color.R - a.Color.R),
                    a.Color.G + s * (b.Color.G - a.Color.G),
                    a.Color.B + s * (b.Color.B - a.Color.B));
            }
            a = b;
        }
        return (a.Color.R, a.Color.G, a.Color.B);
    }
}
