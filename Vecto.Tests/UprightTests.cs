using SixLabors.ImageSharp;
using SixLabors.ImageSharp.Formats.Jpeg;
using SixLabors.ImageSharp.Metadata.Profiles.Exif;
using SixLabors.ImageSharp.Processing;
using Vecto.Cli;
using Vecto.Core;
using Pixel = SixLabors.ImageSharp.PixelFormats.Rgba32;

namespace Vecto.Tests;

public class UprightTests
{
    /// <summary>Four corners in four colours, wider than high, with a note which way up it is.</summary>
    static byte[] Jpeg(int? orientation)
    {
        using var image = new Image<Pixel>(48, 32);
        for (int y = 0; y < 32; y++)
            for (int x = 0; x < 48; x++)
                image[x, y] = (x < 24, y < 16) switch
                {
                    (true, true) => new Pixel(220, 30, 30), (false, true) => new Pixel(30, 160, 60),
                    (true, false) => new Pixel(30, 60, 200), _ => new Pixel(250, 250, 250),
                };
        if (orientation is { } o)
        {
            image.Metadata.ExifProfile = new ExifProfile();
            image.Metadata.ExifProfile.SetValue(ExifTag.Orientation, (ushort)o);
        }
        using var stream = new MemoryStream();
        image.SaveAsJpeg(stream, new JpegEncoder { Quality = 95 });
        return stream.ToArray();
    }

    [Theory]
    [InlineData(1), InlineData(2), InlineData(3), InlineData(4), InlineData(5), InlineData(6), InlineData(7), InlineData(8)]
    public void A_photo_stands_the_right_way_up(int orientation)
    {
        var file = Path.Combine(Path.GetTempPath(), $"vecto-upright-{Guid.NewGuid():N}.jpg");
        try
        {
            var bytes = Jpeg(orientation);
            Assert.Equal(orientation, Upright.Orientation(bytes));
            File.WriteAllBytes(file, bytes);
            var ours = ImageIo.Load(file);
            using var theirs = Image.Load<Pixel>(bytes);
            theirs.Mutate(x => x.AutoOrient());
            Assert.Equal((theirs.Width, theirs.Height), (ours.Width, ours.Height));
            foreach (var (x, y) in new[] { (4, 4), (ours.Width - 5, 4), (4, ours.Height - 5), (ours.Width - 5, ours.Height - 5) })
            {
                var (a, b) = (ours.GetPixel(x, y), theirs[x, y]);
                Assert.True(Math.Abs(a.R - b.R) + Math.Abs(a.G - b.G) + Math.Abs(a.B - b.B) < 20, $"{orientation} at {x},{y}: {a} and {b}");
            }
        }
        finally
        {
            File.Delete(file);
        }
    }

    [Fact]
    public void Without_a_readable_note_a_picture_stays_as_it_is()
    {
        Assert.Equal(1, Upright.Orientation(Jpeg(null)));
        Assert.Equal(1, Upright.Orientation([]));
        Assert.Equal(1, Upright.Orientation([0x89, 0x50, 0x4E, 0x47, 0, 0, 0, 0]));
        // cut off or damaged anywhere: no exception, and nothing but 1 to 8
        var whole = Jpeg(6);
        var random = new Random(5);
        for (int n = 0; n < 400; n++)
        {
            Assert.InRange(Upright.Orientation(whole.AsSpan(0, Math.Min(n, whole.Length))), 1, 8);
            var damaged = (byte[])whole.Clone();
            for (int k = 0; k < 4; k++) damaged[random.Next(120)] = (byte)random.Next(256);
            Assert.InRange(Upright.Orientation(damaged), 1, 8);
        }
        var image = new RasterImage(3, 2);
        Assert.Same(image, Upright.Turn(image, 1));
    }
}
