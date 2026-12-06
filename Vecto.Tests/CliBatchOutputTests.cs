using System.Security.Cryptography;
using System.Text;
using Vecto.Cli;
using Xunit;

namespace Vecto.Tests;

// Program.Main swaps Console.Out/Error and some cases rasterize PDFs (PDFium is not
// thread-safe), so this class runs alone, never in parallel with other collections
[CollectionDefinition(nameof(CliBatchOutputTests), DisableParallelization = true)]
public sealed class CliBatchOutputCollection;

/// <summary>
/// IMPROVE-01: `vecto trace` refuses, before writing anything, any invocation in which two
/// outputs share a destination or an output would overwrite an input. Valid invocations
/// keep their output names and console lines.
/// </summary>
[Collection(nameof(CliBatchOutputTests))]
public sealed class CliBatchOutputTests : IDisposable
{
    readonly string dir = Path.Combine(Path.GetTempPath(), "vecto-cli-dest-" + Guid.NewGuid().ToString("N"));

    public CliBatchOutputTests()
    {
        Directory.CreateDirectory(Path.Combine(dir, "d1"));
        Directory.CreateDirectory(Path.Combine(dir, "d2"));
        ImageIo.SavePng(SampleGen.Crisp(), P("a.png"));
        ImageIo.SavePng(SampleGen.Blended(), P("b.png"));
        File.Copy(P("a.png"), P("a.jpg"));          // content-sniffed: a PNG named .jpg still loads
        File.Copy(P("a.png"), P("d1", "x.png"));
        File.Copy(P("b.png"), P("d2", "x.png"));
        File.Copy(P("b.png"), P("k.svg"));          // an input whose name a generated output takes
        File.Copy(P("a.png"), P("k.png"));
        File.Copy(P("a.png"), P("two-1.png"));
        File.WriteAllBytes(P("two.pdf"), TwoPagePdf());
    }

    public void Dispose()
    {
        try { Directory.Delete(dir, true); } catch (IOException) { }
    }

    string P(params string[] parts) => Path.Combine([dir, .. parts]);

    static (int Exit, string Out, string Err) Run(params string[] args)
    {
        var (oldOut, oldErr) = (Console.Out, Console.Error);
        var (o, e) = (new StringWriter(), new StringWriter());
        Console.SetOut(o);
        Console.SetError(e);
        try { return (Program.Main(args), o.ToString(), e.ToString()); }
        finally
        {
            Console.SetOut(oldOut);
            Console.SetError(oldErr);
        }
    }

    Dictionary<string, string> Snapshot() => Directory
        .GetFileSystemEntries(dir, "*", SearchOption.AllDirectories)
        .ToDictionary(f => f, f => File.Exists(f) ? Convert.ToHexString(SHA256.HashData(File.ReadAllBytes(f))) : "dir");

    /// <summary>Refused: exit 1, one error line, not a file or folder created or changed.</summary>
    string AssertRefused(params string[] args)
    {
        var before = Snapshot();
        var (exit, stdout, stderr) = Run(["trace", .. args]);
        Assert.Equal(1, exit);
        Assert.Equal("", stdout);
        var lines = stderr.Split('\n', StringSplitOptions.RemoveEmptyEntries);
        Assert.Single(lines);
        Assert.StartsWith("error: ", lines[0]);
        Assert.Equal(before, Snapshot());
        return lines[0].TrimEnd('\r');
    }

    [Fact]
    public void PngAndJpgOfOneStem_AreRefused()
    {
        var msg = AssertRefused(P("a.png"), P("a.jpg"));
        Assert.Equal($"error: '{P("a.png")}' and '{P("a.jpg")}' would both write '{P("a.svg")}'; rename one input or run them separately", msg);
    }

    [Fact]
    public void SameNameFromTwoFolders_WithOutDir_IsRefusedAndNoFolderCreated()
    {
        var outDir = P("out");
        var msg = AssertRefused(P("d1", "x.png"), P("d2", "x.png"), "--out-dir", outDir);
        Assert.Contains($"would both write '{Path.Combine(outDir, "x.svg")}'", msg);
        Assert.False(Directory.Exists(outDir));
    }

    [Fact]
    public void RepeatedInput_IsRefused()
    {
        var msg = AssertRefused(P("a.png"), P("a.png"));
        Assert.Equal($"error: '{P("a.png")}' is listed twice; list each input once", msg);
    }

    [Fact]
    public void WildcardPlusLiteral_IsRefused()
    {
        var msg = AssertRefused(P("a.p*"), P("a.png"));
        Assert.Contains("is listed twice", msg);
    }

    [Fact]
    public void MultipagePdfPageName_ClashingWithAnotherInputsOutput_IsRefused()
    {
        var msg = AssertRefused("--pages", "1-2", P("two.pdf"), P("two-1.png"));
        Assert.Contains($"'{P("two.pdf")}' page 1 and '{P("two-1.png")}' would both write '{P("two-1.svg")}'", msg);
    }

    [Fact]
    public void SinglePagePdfAndPngOfOneStem_AreRefused()
    {
        File.Copy(P("two.pdf"), P("a.pdf"));
        var msg = AssertRefused(P("a.pdf"), P("a.png"));
        Assert.Contains($"would both write '{P("a.svg")}'", msg);
    }

    [Fact]
    public void OutputOntoItsOwnPngInput_IsRefused()
    {
        var msg = AssertRefused(P("a.png"), "-o", P("a.png"));
        Assert.Equal($"error: -o would overwrite the input '{P("a.png")}'; choose another -o file name", msg);
    }

    [Fact]
    public void OutputOntoItsOwnPdfInput_IsRefused()
    {
        var msg = AssertRefused(P("two.pdf"), "-o", P("two.pdf"));
        Assert.Contains("-o would overwrite the input", msg);
    }

    [Fact]
    public void SegPngOntoInput_IsRefused()
    {
        var msg = AssertRefused(P("a.png"), "--seg-png", P("a.png"));
        Assert.Equal($"error: --seg-png would overwrite the input '{P("a.png")}'; choose another --seg-png file name", msg);
    }

    [Fact]
    public void SegPngEqualToOutput_IsRefused()
    {
        var msg = AssertRefused(P("a.png"), "-o", P("z.png"), "--seg-png", P("z.png"));
        Assert.Equal($"error: -o and --seg-png both name '{P("z.png")}'; give them different file names", msg);
    }

    [Fact]
    public void GeneratedOutputEqualToAnotherInput_IsRefused()
    {
        var msg = AssertRefused(P("k.png"), P("k.svg"));
        Assert.Contains($"'{P("k.png")}' would overwrite the input '{P("k.svg")}'", msg);
    }

    [Fact]
    public void OtherSpellingsOfOnePath_AreRefused()
    {
        AssertRefused(P("a.png"), Path.Combine(dir, ".", "a.png"));
        AssertRefused(P("a.png"), Path.Combine(dir, "d1", "..", "a.png"));
        AssertRefused(P("d1", "x.png"), P("d2", "x.png"), "--out-dir", P("out") + Path.DirectorySeparatorChar);
    }

    [Fact]
    public void InputWritingOverItself_IsNamedOnce()
    {
        var msg = AssertRefused(P("k.svg"));
        Assert.Equal($"error: '{P("k.svg")}' would overwrite itself with its output; rename the input or use --out-dir", msg);
    }

    [Fact]
    public void RepeatedInput_IsReportedOnlyAsARepeat()
    {
        var msg = AssertRefused(P("a.p*"), P("a.png"), P("b.png"));
        Assert.Equal($"error: '{P("a.png")}' is listed twice; list each input once", msg);
    }

    [Fact]
    public void LongConflictLists_AreCapped()
    {
        var args = new List<string>();
        for (int i = 0; i < 7; i++)
        {
            File.Copy(P("a.png"), P($"m{i}.png"));
            File.Copy(P("a.png"), P($"m{i}.jpg"));
            args.Add(P($"m{i}.png"));
            args.Add(P($"m{i}.jpg"));
        }
        var msg = AssertRefused([.. args]);
        Assert.Contains("; and 2 more;", msg);
        Assert.Equal(5, msg.Split("would both write").Length - 1);
    }

    [Fact]
    public void ExistingArgumentErrors_KeepTheirMessagesAndComeFirst()
    {
        Assert.Equal("error: -o is for a single input; use --out-dir for batches",
            AssertRefused(P("a.png"), P("a.png"), "-o", P("z.svg")));
        Assert.Equal("error: --seg-png is for a single input",
            AssertRefused(P("a.png"), P("a.png"), "--seg-png", P("z.png")));
        Assert.Equal("error: -o is for a single page; use --out-dir for multi-page PDFs",
            AssertRefused("--pages", "1-2", P("two.pdf"), "-o", P("two.pdf")));
        Assert.Equal("error: --seg-png is for a single page",
            AssertRefused("--pages", "1-2", P("two.pdf"), "--seg-png", P("z.png")));
    }

    [Fact]
    public void ValidInvocations_StillWrite_AndMayOverwriteTheirOwnEarlierOutputs()
    {
        var outDir = P("out");
        for (int run = 0; run < 2; run++)   // a re-run overwrites its own previous outputs
        {
            var (exit, stdout, stderr) = Run("trace", P("a.png"), P("b.png"), "--pages", "1-2", P("two.pdf"), "--out-dir", outDir);
            Assert.Equal(0, exit);
            Assert.Equal("", stderr);
            var lines = stdout.Split('\n', StringSplitOptions.RemoveEmptyEntries);
            Assert.StartsWith($"a.png -> {Path.Combine(outDir, "a.svg")}  (", lines[0]);
            Assert.StartsWith($"b.png -> {Path.Combine(outDir, "b.svg")}  (", lines[1]);
            Assert.StartsWith($"two.pdf[1] -> {Path.Combine(outDir, "two-1.svg")}  (", lines[2]);
            Assert.StartsWith($"two.pdf[2] -> {Path.Combine(outDir, "two-2.svg")}  (", lines[3]);
        }

        // a single -o may still replace a separate existing file that is not an input
        File.WriteAllText(P("old.svg"), "old");
        var single = Run("trace", P("a.png"), "-o", P("old.svg"));
        Assert.Equal(0, single.Exit);
        Assert.Contains("<svg", File.ReadAllText(P("old.svg")));
    }

    [Fact]
    public void OutputPath_PageSuffixOnlyWhenSeveralPagesAreSelected()
    {
        var input = Path.Combine("in", "plan.pdf");
        Assert.Equal(Path.Combine("in", "plan.svg"), TraceOutputPlan.OutputPath(input, null, null, 1, 3));
        Assert.Equal(Path.Combine("in", "plan-3.svg"), TraceOutputPlan.OutputPath(input, null, null, 2, 3));
        Assert.Equal(Path.Combine("o", "plan-1.svg"), TraceOutputPlan.OutputPath(input, null, "o", 2, 1));
        Assert.Equal("x.dxf", TraceOutputPlan.OutputPath(input, "x.dxf", "o", 1, 1));
    }

    [Fact]
    public void CasePolicies_CanBeInjected()
    {
        var plan = TraceOutputPlan.Build([P("a.png"), P("A.jpg")], null, null, null, _ => [1]);
        var insensitive = Assert.Throws<ArgumentException>(() =>
            TraceOutputPlan.Check([P("a.png"), P("A.jpg")], plan, new PathIdentity(CaseRule.Insensitive)));
        Assert.Contains("would both write", insensitive.Message);
        TraceOutputPlan.Check([P("a.png"), P("A.jpg")], plan, new PathIdentity(CaseRule.Sensitive));

        Assert.True(new PathIdentity(CaseRule.Insensitive).Same(P("a.png"), P("A.PNG")));
        Assert.False(new PathIdentity(CaseRule.Sensitive).Same(P("a.png"), P("A.PNG")));
        Assert.True(new PathIdentity(CaseRule.Sensitive).Same(P("a.png"), Path.Combine(dir, ".", "a.png")));
    }

    [Fact]
    public void CaseProbe_FollowsWhatTheFilesystemReports()
    {
        var probe = new PathIdentity(CaseRule.Probe);
        bool folds = File.Exists(P("A.PNG"));   // this host's temp folder folds case or not
        Assert.Equal(folds, probe.Same(P("a.png"), P("A.PNG")));
        // neither exists: the folder itself is asked whether it folds case
        Assert.Equal(folds, probe.Same(P("nothing.svg"), P("NOTHING.svg")));
    }

    /// <summary>Minimal two-page PDF (60x40 pt pages, one filled rectangle each).</summary>
    static byte[] TwoPagePdf()
    {
        const string content = "0 g 10 10 30 20 re f";
        string[] objs =
        [
            "<< /Type /Catalog /Pages 2 0 R >>",
            "<< /Type /Pages /Kids [3 0 R 5 0 R] /Count 2 >>",
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 60 40] /Contents 4 0 R >>",
            $"<< /Length {content.Length} >>\nstream\n{content}\nendstream",
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 60 40] /Contents 6 0 R >>",
            $"<< /Length {content.Length} >>\nstream\n{content}\nendstream",
        ];
        var sb = new StringBuilder("%PDF-1.4\n");
        var offsets = new List<int>();
        for (int i = 0; i < objs.Length; i++)
        {
            offsets.Add(sb.Length);
            sb.Append($"{i + 1} 0 obj\n{objs[i]}\nendobj\n");
        }
        int xref = sb.Length;
        sb.Append($"xref\n0 {objs.Length + 1}\n0000000000 65535 f \n");
        foreach (var o in offsets) sb.Append($"{o:D10} 00000 n \n");
        sb.Append($"trailer\n<< /Size {objs.Length + 1} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n");
        return Encoding.ASCII.GetBytes(sb.ToString());
    }
}
