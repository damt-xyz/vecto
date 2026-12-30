using System.IO;
using System.Windows.Media.Imaging;
using Vecto.Core;

namespace Vecto.App;

/// <summary>Pictures come in from files, and drawings go out into files.</summary>
internal static class PictureFiles
{
    static readonly string[] Endings = [".png", ".jpg", ".jpeg", ".bmp", ".gif", ".pdf"];

    /// <summary>The pictures among what was dropped or chosen; of a folder those directly in it.</summary>
    public static List<string> Among(IEnumerable<string> paths) => paths
        .SelectMany(p => Directory.Exists(p) ? In(p) : [p])
        .Where(p => Endings.Contains(Path.GetExtension(p), StringComparer.OrdinalIgnoreCase))
        .Distinct(StringComparer.OrdinalIgnoreCase).ToList();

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

    /// <summary>The pixels of a picture, or of the first page of a PDF, and how many pages there are.</summary>
    public static PdfImport.FirstPage Read(string path) =>
        PdfImport.IsPdf(path) ? PdfImport.LoadFirstPage(path) : new(ImageInterop.ToRaster(Bitmap(path)), 1);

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

    /// <summary>A name in the folder that is not taken: logo.svg, then logo (2).svg.</summary>
    public static string FreeName(string folder, string picture, string format)
    {
        string name = Path.GetFileNameWithoutExtension(picture), ending = "." + format.ToLowerInvariant();
        for (int n = 1; ; n++)
        {
            var file = Path.Combine(folder, n == 1 ? name + ending : $"{name} ({n}){ending}");
            if (!File.Exists(file)) return file;
        }
    }
}
