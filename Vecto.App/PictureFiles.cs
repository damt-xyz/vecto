using System.IO;
using System.Windows.Media.Imaging;
using Vecto.Core;

namespace Vecto.App;

/// <summary>Pictures come in from files, and drawings go out into files.</summary>
internal static class PictureFiles
{
    static readonly string[] Endings = [".png", ".jpg", ".jpeg", ".bmp", ".gif", ".pdf"];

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

    public static BitmapSource Bitmap(string path)
    {
        // not by its address: WPF would show a picture that was changed meanwhile as it was before, and would keep a file
        // open that it cannot read
        var bytes = File.ReadAllBytes(path);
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

    /// <summary>The pixels of a picture, or of a page of a PDF.</summary>
    public static RasterImage Read(string picture) => PdfImport.IsPdf(picture) ? PdfImport.Load(picture) : ImageInterop.ToRaster(Bitmap(picture));

    /// <param name="format">SVG, PNG, PDF or DXF.</param>
    /// <param name="closed">No light lines between the shapes (<see cref="Seams"/>); SVG and PDF.</param>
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
