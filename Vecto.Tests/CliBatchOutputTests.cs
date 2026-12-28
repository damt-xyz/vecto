using System.Security.Cryptography;
using System.Text;
using Vecto.Cli;
using Xunit;
using Xunit.Abstractions;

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
    readonly ITestOutputHelper output;

    public CliBatchOutputTests(ITestOutputHelper output)
    {
        this.output = output;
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

    // ---- IMPROVE-01 fix 1: links inside link targets, per-folder case policy, case per component ----

    static string F(params string[] parts) => Path.Combine([FakeFileSystem.Root, .. parts]);

    [Fact]
    public void FolderLinkInsideALinkTarget_IsResolved()
    {
        var fs = new FakeFileSystem(folds: false);
        fs.File(F("real", "in.png"));
        fs.Link(F("alias"), "real");
        fs.Link(F("out.svg"), Path.Combine("alias", "in.png"));
        fs.Link(F("abs.svg"), F("alias", "in.png"));
        var paths = new PathIdentity(CaseRule.Probe, fs);
        Assert.Equal(F("real", "in.png"), paths.Canonical(F("out.svg")));
        Assert.Equal(F("real", "in.png"), paths.Canonical(F("abs.svg")));
        Assert.Equal(F("real", "in.png"), paths.Canonical(F("alias", "in.png")));

        string[] inputs = [F("real", "in.png")];
        var ex = Assert.Throws<ArgumentException>(() => TraceOutputPlan.Check(inputs,
            TraceOutputPlan.Build(inputs, F("out.svg"), null, null, _ => [1]), paths));
        Assert.Equal($"-o would overwrite the input '{F("real", "in.png")}'; choose another -o file name", ex.Message);
    }

    [Fact]
    public void DotDotInALinkTarget_LeavesTheRealFolder()
    {
        var fs = new FakeFileSystem(folds: false);
        fs.File(F("deep", "x.png"));
        fs.Dir(F("deep", "sub"));
        fs.Link(F("up"), Path.Combine("deep", "sub"));
        fs.Link(F("t.png"), Path.Combine("up", "..", "x.png"));   // up/.. is deep, not the root
        Assert.Equal(F("deep", "x.png"), new PathIdentity(CaseRule.Probe, fs).Canonical(F("t.png")));
    }

    [Fact]
    public void LinkLoop_IsRefusedWithOneClearLine()
    {
        var fs = new FakeFileSystem(folds: false);
        fs.Link(F("l1"), "l2");
        fs.Link(F("l2"), "l1");
        var ex = Assert.Throws<ArgumentException>(() => new PathIdentity(CaseRule.Probe, fs).Canonical(F("l1", "x.svg")));
        Assert.Equal($"'{F("l1", "x.svg")}' has too many levels of symbolic links", ex.Message);
    }

    [Fact]
    public void LinkChains_AreFollowedUpToTheHopLimit()
    {
        static FakeFileSystem Chain(int links)
        {
            var fs = new FakeFileSystem(folds: false);
            fs.File(F("end.png"));
            for (int i = 0; i < links; i++) fs.Link(F($"c{i}"), i == links - 1 ? "end.png" : $"c{i + 1}");
            return fs;
        }
        Assert.Equal(F("end.png"), new PathIdentity(CaseRule.Probe, Chain(PathIdentity.MaxLinkHops)).Canonical(F("c0")));
        var ex = Assert.Throws<ArgumentException>(() =>
            new PathIdentity(CaseRule.Probe, Chain(PathIdentity.MaxLinkHops + 1)).Canonical(F("c0")));
        Assert.Contains("too many levels of symbolic links", ex.Message);
    }

    [Fact]
    public void EmptyFolder_CasePolicyIsUndecidable_NotTakenFromItsParent()
    {
        // a case-folding mount inside a case-sensitive tree: the old probe asked the parent
        // about the folder's own name, concluded "keeps case apart" and allowed the overwrite
        var fs = new FakeFileSystem(folds: false);
        fs.Dir(F("mnt"), folds: true);
        var paths = new PathIdentity(CaseRule.Probe, fs);
        Assert.True(paths.Same(F("mnt", "x.svg"), F("mnt", "X.svg")));

        // a folder with entries answers for itself, whatever its parent does
        fs.File(F("fold", "f.txt"), folds: true);
        fs.File(F("sens", "f.txt"), folds: false);
        Assert.True(paths.Same(F("fold", "x.svg"), F("fold", "X.svg")));
        Assert.False(paths.Same(F("sens", "x.svg"), F("sens", "X.svg")));

        var folding = new FakeFileSystem(folds: true);
        folding.File(F("sens", "f.txt"), folds: false);
        Assert.False(new PathIdentity(CaseRule.Probe, folding).Same(F("sens", "x.svg"), F("sens", "X.svg")));
    }

    [Fact]
    public void CaseDifferentFolders_AreJudgedWhereTheyDiffer()
    {
        // case-sensitive tree: A/ and a/ are two folders, so their in.png are two files
        var sensitive = new FakeFileSystem(folds: false);
        sensitive.File(F("A", "in.png"));
        sensitive.File(F("a", "in.png"));
        var paths = new PathIdentity(CaseRule.Probe, sensitive);
        Assert.False(paths.Same(F("A", "in.png"), F("a", "in.png")));
        string[] inputs = [F("A", "in.png"), F("a", "in.png")];
        TraceOutputPlan.Check(inputs, TraceOutputPlan.Build(inputs, null, null, null, _ => [1]), paths);
        // only A/ exists: a/ is another (new) folder
        sensitive.File(F("B", "in.png"));
        Assert.False(paths.Same(F("B", "in.svg"), F("b", "in.svg")));

        // case-folding tree: A/ and a/ are one folder, and the walk goes on inside it
        var folding = new FakeFileSystem(folds: true);
        folding.File(F("A", "in.png"));
        var foldPaths = new PathIdentity(CaseRule.Probe, folding);
        Assert.True(foldPaths.Same(F("A", "in.png"), F("a", "in.png")));
        Assert.True(foldPaths.Same(F("A", "in.png"), F("a", "IN.PNG")));
        Assert.True(foldPaths.Same(F("A", "new.svg"), F("a", "NEW.svg")));
        var ex = Assert.Throws<ArgumentException>(() =>
            TraceOutputPlan.Check(inputs, TraceOutputPlan.Build(inputs, null, null, null, _ => [1]), foldPaths));
        Assert.Contains("are the same file", ex.Message);
    }

    [Fact]
    public void CaseDifferentFolders_OnACaseSensitiveTempFolder_AreTracedBoth()
    {
        Directory.CreateDirectory(P("Up"));
        if (Directory.Exists(P("up")))
        {
            output.WriteLine($"not run: the temporary folder '{dir}' folds case, so 'Up' and 'up' are one folder here; FakeFileSystem tests cover this case");
            return;
        }
        Directory.CreateDirectory(P("up"));
        File.Copy(P("a.png"), P("Up", "in.png"));
        File.Copy(P("b.png"), P("up", "in.png"));
        var (exit, _, stderr) = Run("trace", P("Up", "in.png"), P("up", "in.png"));
        Assert.Equal("", stderr);
        Assert.Equal(0, exit);
        Assert.True(File.Exists(P("Up", "in.svg")));
        Assert.True(File.Exists(P("up", "in.svg")));
        output.WriteLine("ran on a case-sensitive temporary folder: both outputs written");
    }

    /// <summary>
    /// An in-memory filesystem: folders with their own case policy, files, and symbolic
    /// links holding their target text. Lookups follow links like a real one.
    /// </summary>
    sealed class FakeFileSystem(bool folds) : IFileSystemView
    {
        readonly bool defaultFolds = folds;
        public static readonly string Root = Path.GetFullPath(Path.Combine(Path.GetTempPath(), "vecto-fake-fs"));

        sealed class Node
        {
            public string? Target;
            public List<(string Name, Node Node)>? Children;
            public bool Folds;
        }

        readonly Dictionary<string, Node> roots = new(StringComparer.OrdinalIgnoreCase);

        Node RootNode(string root)
        {
            if (!roots.TryGetValue(root, out var n)) roots[root] = n = new Node { Children = [], Folds = defaultFolds };
            return n;
        }

        static string[] Parts(string s) => s.Split([Path.DirectorySeparatorChar, Path.AltDirectorySeparatorChar], StringSplitOptions.RemoveEmptyEntries);

        static Node? Child(Node d, string name) => d.Children?.FirstOrDefault(c =>
            string.Equals(c.Name, name, d.Folds ? StringComparison.OrdinalIgnoreCase : StringComparison.Ordinal)).Node;

        Node Add(string path, Node leaf, bool? parentFolds)
        {
            var root = Path.GetPathRoot(path)!;
            var parts = Parts(path[root.Length..]);
            var d = RootNode(root);
            for (int i = 0; i < parts.Length; i++)
            {
                var c = Child(d, parts[i]);
                if (c == null)
                {
                    c = i == parts.Length - 1 ? leaf : new Node { Children = [], Folds = defaultFolds };
                    d.Children!.Add((parts[i], c));
                }
                if (i == parts.Length - 2 && parentFolds is { } f) c.Folds = f;
                d = c;
            }
            return d;
        }

        public void Dir(string path, bool? folds = null)
        {
            var n = Add(path, new Node { Children = [], Folds = folds ?? defaultFolds }, null);
            if (folds is { } f) n.Folds = f;
        }

        public void File(string path, bool? folds = null) => Add(path, new Node(), folds);

        public void Link(string path, string target) => Add(path, new Node { Target = target }, null);

        Node? Walk(string path, bool followLast)
        {
            var root = Path.GetPathRoot(path)!;
            var pending = new LinkedList<string>(Parts(path[root.Length..]));
            var stack = new List<Node> { RootNode(root) };
            int hops = 0;
            while (pending.First is { } first)
            {
                var part = first.Value;
                pending.RemoveFirst();
                if (part == ".") continue;
                if (part == "..")
                {
                    if (stack.Count > 1) stack.RemoveAt(stack.Count - 1);
                    continue;
                }
                var c = Child(stack[^1], part);
                if (c == null) return null;
                if (c.Target != null && (pending.Count > 0 || followLast))
                {
                    if (++hops > 40) return null;
                    var t = c.Target;
                    if (Path.IsPathRooted(t))
                    {
                        var tr = Path.GetPathRoot(t)!;
                        stack = [RootNode(tr)];
                        t = t[tr.Length..];
                    }
                    var tp = Parts(t);
                    for (int i = tp.Length - 1; i >= 0; i--) pending.AddFirst(tp[i]);
                    continue;
                }
                stack.Add(c);
            }
            return stack[^1];
        }

        public bool Exists(string path) => Walk(path, true) is { Target: null };

        public IReadOnlyCollection<string>? Entries(string dir) =>
            Walk(dir, true) is { Children: { } c } ? c.Select(e => e.Name).ToHashSet(StringComparer.Ordinal) : null;

        public string? LinkTarget(string path) => Walk(path, false)?.Target;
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

    [Fact]
    public void RenderAndBenchRefuseToOverwriteTheirInput()
    {
        File.WriteAllText(P("v.svg"), Vecto.Core.SvgWriter.Write(Vecto.Core.Tracer.Trace(SampleGen.Crisp(), new()).Document));
        File.Copy(P("v.svg"), P("v-x1.out.svg"));
        var before = Snapshot();
        foreach (var args in new[] { new[] { "render", P("v.svg"), "-o", P("v.svg") }, ["bench", P("v.svg"), P("v-x1.out.svg")] })
        {
            var (exit, _, stderr) = Run(args);
            Assert.Equal(1, exit);
            Assert.StartsWith("error: ", stderr);
            Assert.Equal(before, Snapshot());
        }
        Assert.Equal(0, Run("render", P("v.svg")).Exit);
        Assert.True(File.Exists(P("v.png")));
        Assert.Equal(0, Run("bench", P("v.svg"), "--out-dir", P("bench")).Exit);
        Assert.True(File.Exists(P("bench", "v-x1.out.svg")));
    }

    [Fact]
    public void ClashWithTheSegmentationNamesTheOptionToChange()
    {
        var msg = AssertRefused(P("a.png"), "--seg-png", P("a.svg"));
        Assert.EndsWith("choose another --seg-png file name", msg);
    }
}
