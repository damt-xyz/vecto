using System.Globalization;

namespace Vecto.Cli;

/// <summary>How two path spellings that differ only by letter case are judged.</summary>
public enum CaseRule
{
    /// <summary>Same file (Windows, macOS default volumes).</summary>
    Insensitive,
    /// <summary>Different files (typical Linux filesystems).</summary>
    Sensitive,
    /// <summary>Ask the filesystem; when it cannot tell, treat them as the same file.</summary>
    Probe,
}

/// <summary>
/// Decides whether two path spellings name the same file: full path, trailing separators
/// dropped, existing symlinks resolved, letter case judged by a <see cref="CaseRule"/>.
/// Hard links cannot be seen with the BCL and are not detected.
/// </summary>
public sealed class PathIdentity(CaseRule rule)
{
    public CaseRule Rule { get; } = rule;

    /// <summary>Windows and macOS fold case; Linux is probed (WSL drive mounts fold case, ext4 does not).</summary>
    public static PathIdentity ForHost() => new(
        OperatingSystem.IsWindows() || OperatingSystem.IsMacOS() ? CaseRule.Insensitive : CaseRule.Probe);

    public string Canonical(string path) =>
        Resolve(Path.TrimEndingDirectorySeparator(Path.GetFullPath(path)));

    public bool Same(string a, string b)
    {
        string ca = Canonical(a), cb = Canonical(b);
        if (string.Equals(ca, cb, StringComparison.Ordinal)) return true;
        if (!string.Equals(ca, cb, StringComparison.OrdinalIgnoreCase)) return false;
        return Rule switch
        {
            CaseRule.Insensitive => true,
            CaseRule.Sensitive => false,
            _ => ProbeSame(ca, cb),
        };
    }

    /// <summary>
    /// Two spellings differing only by case: if only one exists the directory keeps case
    /// apart; if both exist, they are distinct only when the folder lists both names.
    /// Neither existing cannot be decided, so it counts as the same file (refuse rather
    /// than risk an overwrite).
    /// </summary>
    static bool ProbeSame(string a, string b)
    {
        bool ea = File.Exists(a) || Directory.Exists(a), eb = File.Exists(b) || Directory.Exists(b);
        if (ea != eb) return false;
        if (!ea) return true;
        var dir = Path.GetDirectoryName(a);
        if (dir != null && string.Equals(dir, Path.GetDirectoryName(b), StringComparison.Ordinal))
        {
            try
            {
                var names = Directory.GetFileSystemEntries(dir).Select(Path.GetFileName).ToHashSet(StringComparer.Ordinal);
                if (names.Contains(Path.GetFileName(a)) && names.Contains(Path.GetFileName(b))) return false;
            }
            catch (IOException) { }
            catch (UnauthorizedAccessException) { }
        }
        return true;
    }

    static string Resolve(string full)
    {
        var dir = Path.GetDirectoryName(full);
        var path = dir == null ? full : Path.Combine(Resolve(dir), Path.GetFileName(full));
        try
        {
            FileSystemInfo info = Directory.Exists(path) ? new DirectoryInfo(path) : new FileInfo(path);
            if (info.Exists && info.LinkTarget != null && info.ResolveLinkTarget(true) is { } target)
                return Path.TrimEndingDirectorySeparator(target.FullName);
        }
        catch (IOException) { }
        catch (UnauthorizedAccessException) { }
        return path;
    }
}

/// <summary>
/// Plans every file one `vecto trace` invocation would write — every input, every
/// selected PDF page, -o and --seg-png — and refuses the invocation before anything is
/// written when two of them share a destination, when one would overwrite any input,
/// or when an input is listed twice.
/// </summary>
public static class TraceOutputPlan
{
    const int MaxListed = 5;

    /// <summary>One planned write: the file and who writes it, as shown in messages.</summary>
    public sealed record Destination(string Path, string Writer, int Input = -1);

    /// <summary>The output file for one page; the trace loop uses this same function.</summary>
    public static string OutputPath(string input, string? output, string? outDir, int pageCount, int pageNumber)
    {
        if (output != null) return output;
        var basePath = outDir == null ? input : System.IO.Path.Combine(outDir, System.IO.Path.GetFileName(input));
        string baseNoExt = System.IO.Path.Combine(
            System.IO.Path.GetDirectoryName(basePath) ?? "",
            System.IO.Path.GetFileNameWithoutExtension(basePath));
        return pageCount > 1
            ? baseNoExt + FormattableString.Invariant($"-{pageNumber}.svg")
            : baseNoExt + ".svg";
    }

    /// <summary>
    /// Lists the planned writes. <paramref name="pagesOf"/> returns the selected 1-based
    /// page numbers of a PDF input (never called for raster inputs).
    /// </summary>
    public static List<Destination> Build(
        IReadOnlyList<string> inputs, string? output, string? outDir, string? segPng,
        Func<string, IReadOnlyList<int>> pagesOf)
    {
        var plan = new List<Destination>();
        for (int index = 0; index < inputs.Count; index++)
        {
            var input = inputs[index];
            IReadOnlyList<int> pages = PdfInput.IsPdf(input) ? pagesOf(input) : [1];
            // same messages and order as the trace loop's own guards
            if (pages.Count > 1 && output != null)
                throw new ArgumentException("-o is for a single page; use --out-dir for multi-page PDFs");
            if (pages.Count > 1 && segPng != null)
                throw new ArgumentException("--seg-png is for a single page");
            foreach (var n in pages)
            {
                string writer = output != null ? "-o"
                    : pages.Count > 1 ? Quote(input) + string.Create(CultureInfo.InvariantCulture, $" page {n}")
                    : Quote(input);
                plan.Add(new Destination(OutputPath(input, output, outDir, pages.Count, n), writer, index));
            }
        }
        if (segPng != null) plan.Add(new Destination(segPng, "--seg-png"));
        return plan;
    }

    /// <summary>Throws one <see cref="ArgumentException"/> naming the conflicts, or returns.</summary>
    public static void Check(IReadOnlyList<string> inputs, IReadOnlyList<Destination> plan, PathIdentity paths)
    {
        var conflicts = new List<string>();
        string? remedy = null;
        void Add(string text, string fix)
        {
            conflicts.Add(text);
            remedy ??= fix;
        }

        var root = Enumerable.Range(0, inputs.Count).ToArray();
        for (int i = 0; i < inputs.Count; i++)
            for (int j = i + 1; j < inputs.Count; j++)
                if (root[j] == j && root[i] == i && paths.Same(inputs[i], inputs[j]))
                {
                    root[j] = i;
                    Add(inputs[i] == inputs[j]
                            ? $"{Quote(inputs[i])} is listed twice"
                            : $"{Quote(inputs[i])} and {Quote(inputs[j])} are the same file",
                        "list each input once");
                }

        for (int i = 0; i < plan.Count; i++)
            foreach (var input in inputs)
                if (paths.Same(plan[i].Path, input))
                {
                    Add($"{plan[i].Writer} would overwrite the input {Quote(input)}",
                        plan[i].Writer is "-o" or "--seg-png"
                            ? $"choose another {plan[i].Writer} file name"
                            : "rename the input or use --out-dir");
                    break;
                }

        var taken = new bool[plan.Count];
        for (int i = 0; i < plan.Count; i++)
        {
            if (taken[i]) continue;
            for (int j = i + 1; j < plan.Count; j++)
            {
                if (taken[j] || !paths.Same(plan[i].Path, plan[j].Path)) continue;
                taken[j] = true;
                if (plan[i].Input >= 0 && plan[j].Input >= 0 && root[plan[i].Input] == root[plan[j].Input])
                    continue; // a repeated input, already reported
                if (plan[i].Writer == "-o" && plan[j].Writer == "--seg-png")
                    Add($"-o and --seg-png both name {Quote(plan[i].Path)}", "give them different file names");
                else
                    Add($"{plan[i].Writer} and {plan[j].Writer} would both write {Quote(plan[i].Path)}",
                        "rename one input or run them separately");
            }
        }

        if (conflicts.Count == 0) return;
        var listed = string.Join("; ", conflicts.Take(MaxListed));
        if (conflicts.Count > MaxListed)
            listed += string.Create(CultureInfo.InvariantCulture, $"; and {conflicts.Count - MaxListed} more");
        throw new ArgumentException(conflicts.Count == 1
            ? $"{listed}; {remedy}"
            : $"{listed}; nothing was written: rename inputs, use --out-dir or run them separately");
    }

    static string Quote(string path) => "'" + path + "'";
}
