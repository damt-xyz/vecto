using System.IO;
using System.Windows;
using Vecto.Core;
using static Vecto.App.ExportSmoke;

namespace Vecto.App;

/// <summary>Part of <c>Vecto.exe --smoke</c>: several pictures, gone through and exported together.</summary>
internal static class ManySmoke
{
    internal static void Run()
    {
        var folder = Directory.CreateTempSubdirectory("vecto-many-").FullName;
        try
        {
            Test(folder);
        }
        finally
        {
            Directory.Delete(folder, recursive: true);
        }
    }

    /// <summary>A PDF of a red page and a blue one: two pictures.</summary>
    static void Pages(MainViewModel vm, string folder, string output)
    {
        var pdf = Path.Combine(folder, "two.pdf");
        static string Page(int id, string color) => $"{id} 0 obj<</Type/Page/Parent 2 0 R/MediaBox[0 0 12 12]/Contents {id + 2} 0 R>>endobj\n"
            + $"{id + 2} 0 obj<</Length {color.Length + 17}>>stream\n{color} rg 3 3 6 6 re f\nendstream endobj\n";
        File.WriteAllText(pdf, "%PDF-1.4\n1 0 obj<</Type/Catalog/Pages 2 0 R>>endobj\n2 0 obj<</Type/Pages/Kids[3 0 R 4 0 R]/Count 2>>endobj\n"
            + Page(3, "0.784 0.118 0.118") + Page(4, "0.078 0.235 0.784") + "trailer<</Root 1 0 R>>\n%%EOF\n");
        var pages = PictureFiles.Among([pdf]);
        Require(pages.Count == 2 && pages.All(PdfImport.IsPdf), "every page is a picture: " + string.Join(" ", pages));
        vm.Files = pages;
        var opening = vm.LoadPdf(pages[1]);
        PumpUntil(() => opening.IsCompleted, "the second page was read");
        WaitForResult(vm);
        Require(Shows(vm, Blue) && !Shows(vm, Red) && vm.PlaceText == "2 of 2", "the second page is shown: " + vm.PlaceText);
        Require(vm.SuggestedName == "two page 2.svg" && vm.WindowTitle.StartsWith("two.pdf, page 2", StringComparison.Ordinal), "and has a name of its own: " + vm.SuggestedName);
        var panel = new ManyPanel();
        var run = panel.Run(pages, output, "SVG", vm.Recipe(), vm.Closed, null);
        PumpUntil(() => run.IsCompleted, "both pages were exported", () => panel.Heading.Text);
        Require(File.ReadAllText(Path.Combine(output, "two page 1.svg")).Contains("#c81e1e") && File.Exists(Path.Combine(output, "two page 2.svg")), "one file for each page");
        Require(PdfImport.DpiFor(595, 842) == 600 && PdfImport.DpiFor(2384, 3370) is > 200 and < 300, "A4 in full, a plan on A0 with fewer dots");
        opening = vm.LoadPdf(pdf + "?3");
        PumpUntil(() => opening.IsCompleted, "a page that is not there was refused");
        Require(vm.SuggestedName == "two page 2.svg", "and the picture before it stays");
    }

    /// <summary>What other programs get when the drawing is copied or dragged.</summary>
    static void Leaving(MainViewModel vm)
    {
        var svg = vm.BuildSvg();
        var data = MainWindow.AsGraphic(svg);
        Require((string)data.GetData(System.Windows.DataFormats.UnicodeText) == svg, "text for drawing programs");
        Require(data.GetData("image/svg+xml") is MemoryStream m && System.Text.Encoding.UTF8.GetString(m.ToArray()) == svg, "a graphic for Office");
        var file = PictureFiles.ForDragging(vm.Finished!, "PDF", vm.SuggestedName, vm.Closed);
        Require(Path.GetFileName(file) == "two page 2.pdf" && new FileInfo(file).Length > 100, "a file to drag: " + file);
        Directory.Delete(Path.GetDirectoryName(file)!, recursive: true);
    }

    static void Test(string folder)
    {
        string Sub(string name) => Directory.CreateDirectory(Path.Combine(folder, name)).FullName;
        string pictures = Sub("in"), more = Sub("more"), broken = Path.Combine(pictures, "broken.png");
        string red = SaveDisc(pictures, "a.png", Red), blue = SaveDisc(more, "a.png", Blue), green = SaveDisc(pictures, "c.png", new(20, 160, 60, 255));
        File.WriteAllText(broken, "no picture");
        File.WriteAllText(Path.Combine(pictures, "notes.txt"), "no picture either");

        var files = PictureFiles.Among([pictures, blue, red]);
        Require(files.SequenceEqual([red, broken, green, blue]), "the pictures of a folder and single ones, each once: " + string.Join(" ", files));

        // going through them: each keeps its own colours
        var white = new Rgba32(255, 255, 255, 255);
        var black = new Rgba32(0, 0, 0, 255);
        var vm = new MainViewModel { Files = files };
        vm.LoadFile(red);
        WaitForResult(vm);
        Require(vm.HasMany && vm.PlaceText == "1 of 4", "the first of four");
        vm.Try(new ColorChange(Red, black));
        vm.LoadFile(blue);
        WaitForResult(vm);
        Require(vm.PlaceText == "4 of 4" && Shows(vm, Blue) && !vm.CanUndo, "the next one starts with its own colours");
        vm.LoadFile(red);
        WaitForResult(vm);
        Require(Shows(vm, black) && vm.CanUndo, "back at the first, its change is still there");
        vm.LoadFile(blue);
        WaitForResult(vm);
        vm.NoBackground = true;

        var output = Sub("out");
        var panel = new ManyPanel();
        void Export(string format, DailyLimit? limit = null)
        {
            var run = panel.Run(files, output, format, vm.Recipe(), vm.Closed, limit);
            PumpUntil(() => run.IsCompleted, "the pictures were exported", () => panel.Heading.Text);
            run.GetAwaiter().GetResult();
        }
        string[] Names() => Directory.GetFiles(output).Select(f => Path.GetFileName(f)!).Order(StringComparer.Ordinal).ToArray();

        Export("SVG");
        Require(Names().SequenceEqual(["a (2).svg", "a.svg", "c.svg"]), "one file each, none written over: " + string.Join(" ", Names()));
        Require(panel.Heading.Text == "3 pictures saved" && panel.Note.Text == "1 picture did not work." && panel.IsOpen, "and it says so: " + panel.Heading.Text + " " + panel.Note.Text);
        string first = File.ReadAllText(Path.Combine(output, "a.svg")), last = File.ReadAllText(Path.Combine(output, "a (2).svg"));
        Require(first.Contains("#000000") && !first.Contains("#ffffff"), "the first with its changed colour and without background");
        Require(!last.Contains("#000000") && last == vm.BuildSvg(), "the last exactly as it is on the screen");
        Export("PNG");
        Export("DXF");
        Export("PDF");
        Export("EPS");
        Require(Names().Length == 15, "every format: " + string.Join(" ", Names()));

        // without paying: so many a day, and those already counted again
        var note = Path.Combine(folder, "today.json");
        var limit = new DailyLimit(new LimitSmoke.TestShop(), note);
        LimitSmoke.Now(limit.Ask());
        for (int i = 1; i < DailyLimit.Free; i++) limit.Count("other " + i);
        Export("SVG", limit);
        Require(panel.Heading.Text == "1 picture saved" && panel.Unlimited.Visibility == Visibility.Visible && limit.Left == 0 && Names().Length == 16, "one was left: " + panel.Heading.Text);
        Export("SVG", limit);
        Require(panel.Heading.Text == "1 picture saved" && Names().Length == 17, "the one that was counted stays free");
        panel.OnEnd(null, null);
        Require(!panel.IsOpen, "closed");

        // stopped at once: nothing more is written, and it can be closed
        var stopped = panel.Run(files, output, "SVG", vm.Recipe(), vm.Closed, null);
        panel.OnEnd(null, null);
        PumpUntil(() => stopped.IsCompleted, "the export stopped");
        Require(Names().Length == 17 && panel.IsOpen && panel.Note.Text.StartsWith("You stopped", StringComparison.Ordinal), "stopped: " + panel.Heading.Text);
        panel.OnEnd(null, null);
        Require(!panel.IsOpen, "closed again");

        // a picture changed in another program is read again, and a file is free as soon as it was read
        vm.LoadFile(red);
        WaitForResult(vm);
        vm.OriginalColors();
        Require(Shows(vm, Red), "red at first");
        SaveDisc(pictures, "a.png", Blue);
        vm.LoadFile(red);
        WaitForResult(vm);
        Require(Shows(vm, Blue) && !Shows(vm, Red), "the changed picture is shown, not the old one");

        vm.Files = [red];
        Require(!vm.HasMany, "one picture is not several");

        Pages(vm, folder, Sub("pages"));
        Leaving(vm);
    }
}
