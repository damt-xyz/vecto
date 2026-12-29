using System.Buffers.Binary;

namespace Vecto.Core;

/// <summary>
/// A phone writes a picture down as its sensor saw it, and notes beside it which way up it was held (EXIF, 1 to 8).
/// Decoders leave the turning to the program. Done here, so that the app and the command line get the same pixels.
/// </summary>
public static class Upright
{
    /// <summary>The note in a JPEG file; 1, "as it is", without a readable one.</summary>
    public static int Orientation(ReadOnlySpan<byte> jpeg)
    {
        if (jpeg.Length < 4 || jpeg[0] != 0xFF || jpeg[1] != 0xD8) return 1;
        for (int at = 2; at + 4 <= jpeg.Length && jpeg[at] == 0xFF;)
        {
            int marker = jpeg[at + 1], length = BinaryPrimitives.ReadUInt16BigEndian(jpeg[(at + 2)..]);
            if (marker is 0xDA or 0xD9 || length < 2 || at + 2 + length > jpeg.Length) return 1;   // the pixels begin
            var part = jpeg.Slice(at + 4, length - 2);
            if (marker == 0xE1 && part.StartsWith("Exif\0\0"u8)) return InTiff(part[6..]);
            at += 2 + length;
        }
        return 1;
    }

    static int InTiff(ReadOnlySpan<byte> tiff)
    {
        bool little = tiff.StartsWith("II"u8);
        if (tiff.Length < 8 || (!little && !tiff.StartsWith("MM"u8))) return 1;
        long first = little ? BinaryPrimitives.ReadUInt32LittleEndian(tiff[4..]) : BinaryPrimitives.ReadUInt32BigEndian(tiff[4..]);
        if (first + 2 > tiff.Length) return 1;
        int Short(ReadOnlySpan<byte> b) => little ? BinaryPrimitives.ReadUInt16LittleEndian(b) : BinaryPrimitives.ReadUInt16BigEndian(b);
        int count = Short(tiff[(int)first..]);
        for (int i = 0; i < count; i++)
        {
            long at = first + 2 + i * 12L;
            if (at + 12 > tiff.Length) return 1;
            var entry = tiff.Slice((int)at, 12);
            if (Short(entry) != 0x0112) continue;
            int value = Short(entry[8..]);
            return value is >= 1 and <= 8 ? value : 1;
        }
        return 1;
    }

    /// <summary>The picture the right way up; the same one when nothing is to be done.</summary>
    public static RasterImage Turn(RasterImage image, int orientation)
    {
        if (orientation is < 2 or > 8) return image;
        int w = image.Width, h = image.Height;
        bool lying = orientation >= 5;
        var turned = new RasterImage(lying ? h : w, lying ? w : h);
        var from = System.Runtime.InteropServices.MemoryMarshal.Cast<byte, uint>(image.Pixels);
        var to = System.Runtime.InteropServices.MemoryMarshal.Cast<byte, uint>(turned.Pixels);
        int i = 0;
        for (int y = 0; y < turned.Height; y++)
        {
            for (int x = 0; x < turned.Width; x++)
            {
                var (u, v) = orientation switch
                {
                    2 => (w - 1 - x, y),
                    3 => (w - 1 - x, h - 1 - y),
                    4 => (x, h - 1 - y),
                    5 => (y, x),
                    6 => (y, h - 1 - x),
                    7 => (w - 1 - y, h - 1 - x),
                    _ => (w - 1 - y, x),
                };
                to[i++] = from[v * w + u];
            }
        }
        return turned;
    }
}
