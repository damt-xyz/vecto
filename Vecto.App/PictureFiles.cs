using System.IO;
using System.Windows;
using System.Windows.Media;
using System.Windows.Media.Imaging;
using SkiaSharp;
using Vecto.Core;

namespace Vecto.App;

/// <summary>Pictures come in from files, and drawings go out into files.</summary>
internal static class PictureFiles
{
    static readonly string[] Endings = [".png", ".jpg", ".jpeg", ".webp", ".bmp", ".gif", ".tif", ".tiff", ".pdf"];

    /// <summary>For the window that asks for a file: "*.png;*.jpg;…".</summary>
    public static string Pattern => string.Join(";", Endings.Select(e => "*" + e));

    /// <summary>The pictures among what was dropped or chosen; of a folder those directly in it, of a PDF every page.</summary>
    public static List<string> Among(IEnumerable<string> paths) => paths
        .SelectMany(p => Directory.Exists(p) ? In(p) : [p])
        .Where(p => Endings.Contains(Path.GetExtension(p), StringComparer.OrdinalIgnoreCase))
        .Distinct(StringComparer.OrdinalIgnoreCase)
        .SelectMany(p => PdfImport.IsPdf(p) ? PdfImport.Pages(p) : [p]).ToList();

    /// <summary>What a picture is called on the screen.</summary>
    public static string NameOf(string picture)
    {
        var (file, page) = PdfImport.Split(picture);
        return Path.GetFileName(file) + (file == picture ? "" : $", page {page}");
    }

    /// <summary>What a drawing of it is called, without an ending.</summary>
    public static string DrawingOf(string picture)
    {
        var (file, page) = PdfImport.Split(picture);
        return Path.GetFileNameWithoutExtension(file) + (file == picture ? "" : $" page {page}");
    }

    static IEnumerable<string> In(string folder)
    {
        try
        {
            return Directory.GetFiles(folder).OrderBy(f => f, StringComparer.CurrentCultureIgnoreCase);
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException)
        {
            return [];
        }
    }

    // not by its address: WPF would show a picture that was changed meanwhile as it was before, and would keep a file
    // open that it cannot read
    public static BitmapSource Bitmap(string path) => Bitmap(File.ReadAllBytes(path));

    public static BitmapSource Bitmap(byte[] bytes)
    {
        // Windows reads WebP only where the user has installed an extension for it
        if (bytes.AsSpan().StartsWith("RIFF"u8) && bytes.AsSpan(8).StartsWith("WEBP"u8)) return WebP(bytes);
        using var file = new MemoryStream(bytes);
        var bmp = new BitmapImage();
        bmp.BeginInit();
        bmp.CacheOption = BitmapCacheOption.OnLoad;
        bmp.StreamSource = file;
        bmp.EndInit();
        bmp.Freeze();
        int orientation = Upright.Orientation(bytes);
        return orientation == 1 ? bmp : ImageInterop.ToBitmapSource(Upright.Turn(ImageInterop.ToRaster(bmp), orientation));
    }

    /// <summary>
    /// A picture that browsers and drawing programs have copied as a PNG. The usual form on the clipboard has no
    /// transparency: a logo without a background would arrive on a black or white one.
    /// </summary>
    public static BitmapSource? Copied(IDataObject data)
    {
        try
        {
            return data.GetData("PNG") is MemoryStream png ? Bitmap(png.ToArray()) : null;
        }
        catch (Exception e) when (e is NotSupportedException or IOException or System.Runtime.InteropServices.COMException)
        {
            return null;
        }
    }

    static BitmapSource WebP(byte[] bytes)
    {
        using var data = SKData.CreateCopy(bytes);
        using var codec = SKCodec.Create(data) ?? throw new NotSupportedException("The picture is damaged.");
        var bitmap = new SKBitmap(new SKImageInfo(codec.Info.Width, codec.Info.Height, SKColorType.Bgra8888, SKAlphaType.Unpremul));
        using (bitmap)
        {
            if (codec.GetPixels(bitmap.Info, bitmap.GetPixels()) != SKCodecResult.Success) throw new NotSupportedException("The picture is damaged.");
            var picture = BitmapSource.Create(bitmap.Width, bitmap.Height, 96, 96, PixelFormats.Bgra32, null, bitmap.GetPixels(), bitmap.ByteCount, bitmap.RowBytes);
            picture.Freeze();
            return picture;
        }
    }

    /// <summary>For people: why a file could not be opened. What Windows says about pictures helps nobody.</summary>
    public static string WhyNot(Exception reason, string? file) => reason switch
    {
        InsufficientMemoryException or OutOfMemoryException or OverflowException or ArgumentOutOfRangeException => "This picture is too large for the memory of this computer.",
        PDFtoImage.Exceptions.PdfPasswordProtectedException => "This PDF is locked with a password.",
        FileNotFoundException or DirectoryNotFoundException => "This file is not there any more.",
        IOException or UnauthorizedAccessException => "This file cannot be opened. Is another program using it?",
        _ when Path.GetExtension(file) is ".svg" or ".SVG" => "This file is a drawing already. Vecto makes drawings from pictures.",
        _ when file != null && !Endings.Contains(Path.GetExtension(file), StringComparer.OrdinalIgnoreCase) =>
            "Vecto cannot read this kind of file. It reads PNG, JPG, WebP, BMP, GIF, TIFF and PDF.",
        _ => "This picture is damaged, or it is of a kind that Vecto cannot read.",
    };

    /// <summary>The pixels of a picture, or of a page of a PDF.</summary>
    public static RasterImage Read(string picture) => PdfImport.IsPdf(picture) ? PdfImport.Load(picture) : ImageInterop.ToRaster(Bitmap(picture));

    /// <param name="format">SVG, PNG, PDF, EPS or DXF.</param>
    /// <param name="closed">No light lines between the shapes (<see cref="Seams"/>); SVG, PDF and EPS.</param>
    public static void Save(VectorDocument doc, string format, string file, bool closed)
    {
        switch (format)
        {
            case "PNG":
                var encoder = new PngBitmapEncoder();
                var (width, height, dpi) = Sizing.Picture(doc);
                encoder.Frames.Add(BitmapFrame.Create(VectorRendering.ToBitmapSource(Rasterizer.Render(doc, width, height), dpi)));
                using (var stream = File.Create(file)) encoder.Save(stream);
                break;
            case "PDF": PdfWriter.Write(doc, file, closed); break;
            case "EPS": EpsWriter.Write(doc, file, closed); break;
            case "DXF": DxfWriter.Write(doc, file); break;
            default: File.WriteAllText(file, SvgWriter.Write(doc, closed)); break;
        }
    }

    static readonly string Dragged = Path.Combine(Path.GetTempPath(), "Vecto-dragged");

    /// <summary>A file to be dragged into another program. It stays until Vecto starts the next time: the other one may read it later.</summary>
    public static string ForDragging(VectorDocument doc, string format, string name, bool closed)
    {
        var folder = Directory.CreateDirectory(Path.Combine(Dragged, Path.GetRandomFileName())).FullName;
        var file = Path.Combine(folder, Path.ChangeExtension(name, "." + format.ToLowerInvariant()));
        Save(doc, format, file, closed);
        return file;
    }

    public static void ForgetDragged()
    {
        try
        {
            if (Directory.Exists(Dragged)) Directory.Delete(Dragged, recursive: true);
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException)
        {
            // still read by another program; then the next time
        }
    }

    /// <summary>A name in the folder that is not taken: logo.svg, then logo (2).svg.</summary>
    public static string FreeName(string folder, string picture, string format)
    {
        string name = DrawingOf(picture), ending = "." + format.ToLowerInvariant();
        for (int n = 1; ; n++)
        {
            var file = Path.Combine(folder, n == 1 ? name + ending : $"{name} ({n}){ending}");
            if (!File.Exists(file)) return file;
        }
    }
}
