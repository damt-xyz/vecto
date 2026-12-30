using System.Diagnostics;
using System.IO;
using System.Runtime.InteropServices;
using System.Runtime.InteropServices.ComTypes;
using System.Windows.Media.Imaging;
using System.Windows.Threading;
using Vecto.Core;

namespace Vecto.App;

/// <summary>
/// Drives the real view model without a window: what can be exported must always belong to the
/// image whose name is suggested, also in the moment after a new image is opened.
/// </summary>
internal static class ExportSmoke
{
    internal static readonly Rgba32 Red = new(200, 30, 30, 255);
    internal static readonly Rgba32 Blue = new(20, 60, 200, 255);

    internal static void Run()
    {
        var folder = Path.Combine(Path.GetTempPath(), "vecto-export-smoke");
        Directory.CreateDirectory(folder);
        var first = SaveDisc(folder, "first.png", Red);
        var second = SaveDisc(folder, "second.png", Blue);

        var vm = new MainViewModel();
        int resultChanges = 0;
        vm.PropertyChanged += (_, e) => resultChanges += e.PropertyName == nameof(vm.HasResult) ? 1 : 0;

        vm.LoadFile(first);
        WaitForResult(vm);
        Require(vm.SuggestedName == "first.svg" && Shows(vm, Red), "first image is exportable under its own name");
        var picture = vm.Picture;

        // no dispatcher turn between these two lines: the second trace cannot have finished yet
        resultChanges = 0;
        vm.LoadFile(second);
        Require(vm.SuggestedName == "second.svg", "the new image's name is suggested at once");
        Require(!vm.HasResult && vm.Document == null, "the previous drawing is not exportable under the new name");
        Require(resultChanges > 0, "the export buttons are told to switch off");
        Require(vm.Draw(1.0) == null && vm.DrawOutlines(1) == null && vm.Swatches.Count == 0 && vm.Facts == "",
            "nothing of the previous drawing stays on screen");

        WaitForResult(vm);
        Require(Shows(vm, Blue) && !Shows(vm, Red), "the second image's own drawing is exportable");
        Require(vm.Draw(1.0) != null && vm.DrawOutlines(1) != null, "the new drawing is shown");
        Require(picture != null && vm.Picture != null && vm.Picture != picture, "another picture is told from the first");

        // the user's own changes: exported, taken back one by one, and gone with the picture
        var white = new Rgba32(255, 255, 255, 255);
        var green = new Rgba32(20, 160, 60, 255);
        string traced = vm.BuildSvg();
        vm.NoBackground = true;
        Require(vm.HasBackground && !Shows(vm, white) && Shows(vm, Blue), "the background goes");
        vm.NoBackground = false;
        Require(vm.BuildSvg() == traced && !vm.CanUndo, "and comes back");
        vm.Try(new ColorChange(Blue, Red));
        vm.Try(new ColorChange(Blue, green));
        vm.Keep();
        Require(Shows(vm, green) && !Shows(vm, Blue) && !Shows(vm, Red) && vm.Swatches.Count == 2, "only the last colour that was tried stays");
        vm.Try(new ColorChange(white, null));
        vm.Keep();
        Require(!Shows(vm, white) && Shows(vm, green), "a colour is removed");
        vm.Undo();
        Require(Shows(vm, white) && Shows(vm, green) && vm.CanUndo, "one step back");
        vm.DetailIndex = 0;
        vm.Retrace(immediate: true);
        PumpUntil(() => vm.Work == null, "the drawing was traced again");
        Require(Shows(vm, green) && !Shows(vm, Blue), "a change is kept when the picture is traced again");
        vm.Undo();
        vm.Undo();
        Require(Shows(vm, Blue) && !vm.CanUndo, "back at the original colours");
        vm.Try(new ColorChange(Blue, green));

        // changing a setting keeps the drawing of the same image available while it is traced again
        vm.DetailIndex = 2;
        vm.Retrace(immediate: true);
        Require(vm.HasResult && Shows(vm, green), "a retrace of the same image keeps its drawing");
        vm.OriginalColors();

        Sizes(vm, folder);
        Kinds(folder, first);
        Dragged(first);

        // a PDF page takes longer to open than a picture: the picture opened after it stays
        var pdf = Path.Combine(folder, "slow.pdf");
        File.WriteAllBytes(pdf, PdfWriter.Write(vm.Document!));
        var opening = vm.LoadPdf(pdf);
        vm.LoadFile(first);
        PumpUntil(() => opening.IsCompleted, "the PDF was read");
        WaitForResult(vm);
        Require(vm.SuggestedName == "first.svg" && Shows(vm, Red), "a late PDF does not replace the newer picture");
        Require(!vm.CanUndo, "changes belong to their picture");
        Require(vm.Picture == picture, "the same picture is recognised when it is opened again");
        vm.LoadExample("heart");
        Require(vm.Picture == null, "a picture that comes with Vecto never counts");
        opening = vm.LoadPdf(pdf);
        PumpUntil(() => opening.IsCompleted, "the PDF was read again");
        WaitForResult(vm);
        Require(vm.SuggestedName == "slow.svg" && Shows(vm, Blue), "a PDF opened last is shown");
    }

    /// <summary>The same picture in every kind of file, and copied by a program that keeps its transparency.</summary>
    static void Kinds(string folder, string png)
    {
        var picture = PictureFiles.Bitmap(png);
        var expected = ImageInterop.ToRaster(picture);
        var tiff = new TiffBitmapEncoder();
        tiff.Frames.Add(BitmapFrame.Create(picture));
        using (var file = File.Create(Path.Combine(folder, "disc.tif"))) tiff.Save(file);
        using (var drawn = SkiaSharp.SKBitmap.Decode(png))
        using (var data = SkiaSharp.SKImage.FromBitmap(drawn).Encode(SkiaSharp.SKEncodedImageFormat.Webp, 100))
            File.WriteAllBytes(Path.Combine(folder, "disc.webp"), data.ToArray());
        foreach (var name in new[] { "disc.tif", "disc.webp" })
        {
            var read = ImageInterop.ToRaster(PictureFiles.Bitmap(Path.Combine(folder, name)));
            Require(PictureFiles.Among([Path.Combine(folder, name)]).Count == 1 && read.Width == expected.Width
                && read.Pixels.Zip(expected.Pixels).All(p => Math.Abs(p.First - p.Second) <= 6), name + " is read");
        }
        File.WriteAllText(Path.Combine(folder, "damaged.webp"), "RIFF\0\0\0\0WEBPVP8 nothing");
        bool refused = false;
        try { PictureFiles.Bitmap(Path.Combine(folder, "damaged.webp")); }
        catch (NotSupportedException) { refused = true; }
        Require(refused, "a damaged one is refused");

        Said(folder);

        var clear = new RasterImage(2, 1);
        clear.SetPixel(1, 0, Red);
        var encoder = new PngBitmapEncoder();
        encoder.Frames.Add(BitmapFrame.Create(ImageInterop.ToBitmapSource(clear)));
        var copied = new MemoryStream();
        encoder.Save(copied);
        var clipboard = new System.Windows.DataObject();
        clipboard.SetData("PNG", copied);
        var pasted = ImageInterop.ToRaster(PictureFiles.Copied(clipboard)!);
        Require(pasted.Pixels[3] == 0 && pasted.Pixels[7] == 255 && pasted.Pixels[4] == Red.R, "a copied picture keeps its transparency");
        Require(PictureFiles.Copied(new System.Windows.DataObject("text")) == null, "text is no picture");
    }

    /// <summary>Each trouble with a file has its own words.</summary>
    static void Said(string folder)
    {
        string Why(string name, string? content = null)
        {
            var file = Path.Combine(folder, name);
            if (content != null) File.WriteAllText(file, content);
            try { PictureFiles.Read(file); }
            catch (Exception e) { return PictureFiles.WhyNot(e, file); }
            return "read";
        }
        string[] all = [Why("gone.png"), Why("drawing.svg", "<svg/>"), Why("letter.docx", "PK"), Why("damaged.png", "nothing")];
        Require(all.Distinct().Count() == 4 && all[1].Contains("drawing already") && all[2].Contains("WebP"), "why not: " + string.Join(" | ", all));
        using (File.Open(Path.Combine(folder, "damaged.png"), FileMode.Open, FileAccess.Read, FileShare.None))
            Require(Why("damaged.png").Contains("another program"), "a file in use: " + Why("damaged.png"));
    }

    /// <summary>What a browser hands over when a picture is dragged out of it.</summary>
    sealed class Browser(string name, byte[] content) : System.Runtime.InteropServices.ComTypes.IDataObject
    {
        static short Format(string of) => unchecked((short)System.Windows.DataFormats.GetDataFormat(of).Id);

        public void GetData(ref FORMATETC wanted, out STGMEDIUM medium)
        {
            bool names = wanted.cfFormat == Format("FileGroupDescriptorW");
            if (!names && (wanted.cfFormat != Format("FileContents") || wanted.lindex != 0)) throw new COMException("no", unchecked((int)0x80040064));
            var bytes = names ? new byte[4 + 592] : content;
            if (names)
            {
                bytes[0] = 1;
                System.Text.Encoding.Unicode.GetBytes(name).CopyTo(bytes, 4 + 72);
            }
            nint memory = Marshal.AllocHGlobal(bytes.Length);
            Marshal.Copy(bytes, 0, memory, bytes.Length);
            medium = new() { tymed = TYMED.TYMED_HGLOBAL, unionmember = memory };
        }

        public int QueryGetData(ref FORMATETC format) => format.cfFormat == Format("FileGroupDescriptorW") || format.cfFormat == Format("FileContents") ? 0 : unchecked((int)0x80040064);
        public IEnumFORMATETC EnumFormatEtc(DATADIR direction) => throw new NotImplementedException();
        public void GetDataHere(ref FORMATETC format, ref STGMEDIUM medium) => throw new NotImplementedException();
        public int GetCanonicalFormatEtc(ref FORMATETC from, out FORMATETC to) => throw new NotImplementedException();
        public void SetData(ref FORMATETC format, ref STGMEDIUM medium, bool release) => throw new NotImplementedException();
        public int DAdvise(ref FORMATETC format, ADVF how, IAdviseSink sink, out int connection) => throw new NotImplementedException();
        public void DUnadvise(int connection) => throw new NotImplementedException();
        public int EnumDAdvise(out IEnumSTATDATA? all) => throw new NotImplementedException();
    }

    static void Dragged(string png)
    {
        var bytes = File.ReadAllBytes(png);
        var data = new System.Windows.DataObject(new Browser("logo.png", bytes));
        Require(PromisedFile.In(data) && PromisedFile.Take(data) is ("logo.png", { } content) && content.AsSpan(0, bytes.Length).SequenceEqual(bytes), "a picture out of a browser");
        Require(PromisedFile.Take(new System.Windows.DataObject("text")) == null, "nothing was promised");
    }

    /// <summary>A blue disc 60 pixels wide in a picture of 96.</summary>
    static void Sizes(MainViewModel vm, string folder)
    {
        string Svg() => vm.BuildSvg();
        Require(vm.WidthText == "96" && vm.HeightText == "96" && Svg().Contains("width=\"96\"") && !vm.HasEmptyEdge, "at first as large as the picture");
        Require(vm.Closed && Svg().Contains("under-the-edges"), "for the screen without light lines");
        vm.UnitIndex = 1;
        Require(!vm.Closed && !Svg().Contains("under-the-edges"), "for a cutter without lines it would follow");
        vm.Closed = true;
        vm.UnitIndex = 2;
        Require(vm.Closed && Svg().Contains("under-the-edges"), "the user's own choice stays");
        vm.UnitIndex = 1;
        Require(vm.WidthText == 25.4.ToString() && Svg().Contains("width=\"25.4mm\""), "96 pixels are an inch: " + vm.WidthText);
        vm.WidthText = "1";
        vm.WidthText = "10";
        vm.WidthText = "100";
        Require(vm.WidthText == "100" && vm.HeightText == "100" && Svg().Contains("width=\"100mm\""), "the height follows while the width is typed");
        vm.HeightText = "50,5";
        Require(vm.HeightText == "50,5" && vm.WidthText == 50.5.ToString() && Svg().Contains("height=\"50.5mm\""), "and the other way round, with a comma or a point");
        vm.WidthText = "5x";
        Require(Svg().Contains("height=\"50.5mm\""), "what is no number changes nothing");
        vm.TidySize();
        Require(vm.WidthText == 50.5.ToString() && vm.HeightText == 50.5.ToString(), "and is replaced by what is used");

        vm.NoBackground = true;
        Require(vm.HasEmptyEdge, "without its background the disc has room around it");
        vm.Trim = true;
        vm.WidthText = "30";
        var disc = vm.Finished!;
        Require(Svg().Contains("width=\"30mm\"") && Math.Abs(disc.Width - 60) < 1.5 && vm.Document!.Width == 96, "the disc itself is 30 mm wide: " + disc.Width);
        var png = Path.Combine(folder, "sized.png");
        PictureFiles.Save(disc, "PNG", png, vm.Closed);
        var saved = PictureFiles.Bitmap(png);
        Require(saved.PixelWidth == 354 && Math.Abs(saved.DpiX - 300) < 0.1, $"30 mm at 300 dots per inch: {saved.PixelWidth} at {saved.DpiX}");

        // another picture: 30 mm stay, a number of pixels does not
        vm.Files = [];
        Require(vm.Size.Length == 30 && Svg().Contains("width=\"30mm\""), "a real size stays");
        vm.Closed = false;
        vm.UnitIndex = 0;
        Require(vm.Closed, "back to pixels, back to the usual");
        vm.WidthText = "1000";
        Require(Svg().Contains("width=\"1000\""), "a thousand pixels");
        vm.WidthText = "";
        vm.TidySize();
        Require(vm.Size.Length == null && vm.WidthText == disc.Width.ToString("0"), "an empty box is the picture's own size again");
        vm.WidthText = "1000";
        vm.Files = [];
        Require(vm.Size.Length == null, "pixels are for one picture");
        vm.Trim = vm.NoBackground = false;
        Require(Svg().Contains("width=\"96\""), "back at the beginning");
    }

    internal static bool Shows(MainViewModel vm, Rgba32 color) => vm.Document!.Palette.Any(p =>
        Math.Abs(p.Color.R - color.R) < 12 && Math.Abs(p.Color.G - color.G) < 12 && Math.Abs(p.Color.B - color.B) < 12);

    internal static string SaveDisc(string folder, string name, Rgba32 color)
    {
        var img = new RasterImage(96, 96);
        for (int y = 0; y < 96; y++)
        {
            for (int x = 0; x < 96; x++)
            {
                bool inside = (x - 48) * (x - 48) + (y - 48) * (y - 48) < 900;
                img.SetPixel(x, y, inside ? color : new Rgba32(255, 255, 255, 255));
            }
        }
        var path = Path.Combine(folder, name);
        var encoder = new PngBitmapEncoder();
        encoder.Frames.Add(BitmapFrame.Create(ImageInterop.ToBitmapSource(img)));
        using var file = File.Create(path);
        encoder.Save(file);
        return path;
    }

    /// <summary>Runs the dispatcher, as the app does, until the trace has landed in the view model.</summary>
    internal static void WaitForResult(MainViewModel vm) =>
        PumpUntil(() => vm.HasResult && vm.Work == null, "the trace finished", () => vm.Work ?? "");

    internal static void PumpUntil(Func<bool> done, string what, Func<string>? status = null)
    {
        var clock = Stopwatch.StartNew();
        while (!done())
        {
            Require(clock.Elapsed.TotalSeconds < 30, $"{what} in time {status?.Invoke()}");
            var frame = new DispatcherFrame();
            var timer = new DispatcherTimer { Interval = TimeSpan.FromMilliseconds(10) };
            timer.Tick += (_, _) => { timer.Stop(); frame.Continue = false; };
            timer.Start();
            Dispatcher.PushFrame(frame);
        }
    }

    internal static void Require(bool condition, string message)
    {
        if (!condition) throw new InvalidOperationException("Export smoke: " + message);
    }
}
