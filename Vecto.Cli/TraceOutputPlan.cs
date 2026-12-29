using System.Globalization;

namespace Vecto.Cli;

/// <summary>How two path spellings that differ only by letter case are judged.</summary>
public enum CaseRule
{
    /// <summary>Same file (Windows, macOS default volumes).</summary>
    Insensitive,
    /// <summary>Different files (typical Linux filesystems).</summary>
    Sensitive,
    /// <summary>Ask the filesystem (default on every host); when it cannot tell, treat them as the same file.</summary>
    Probe,
}

/// <summary>
/// The little of the filesystem <see cref="PathIdentity"/> asks about, so tests can stand
/// in a filesystem with any case policy and any links on any host.
/// </summary>
public interface IFileSystemView
{
    /// <summary>Whether a file or folder exists at the path (links followed).</summary>
    bool Exists(string path);

    /// <summary>Names in a folder (links followed), or null when it cannot be listed.</summary>
    IReadOnlyCollection<string>? Entries(string dir);

    /// <summary>
    /// Where the path itself points when it is a symbolic link (the last component is not
    /// followed), absolute or relative to the link's folder; null when it is not a link.
    /// </summary>
    string? LinkTarget(string path);
}

/// <summary>The real filesystem, through the base library.</summary>
public sealed class RealFileSystemView : IFileSystemView
{
    public static readonly RealFileSystemView Instance = new();

    public bool Exists(string path) => File.Exists(path) || Directory.Exists(path);

    public IReadOnlyCollection<string>? Entries(string dir)
    {
        try { return Directory.GetFileSystemEntries(dir).Select(e => Path.GetFileName(e)).ToHashSet(StringComparer.Ordinal); }
        catch (IOException) { return null; }
        catch (UnauthorizedAccessException) { return null; }
    }

    public string? LinkTarget(string path)
    {
        try
        {
            FileSystemInfo info = Directory.Exists(path) ? new DirectoryInfo(path) : new FileInfo(path);
            if (info.LinkTarget == null) return null;
            // Windows reports junction and symlink targets in device forms; the base library
            // turns the immediate target into a plain full path there
            return OperatingSystem.IsWindows() ? info.ResolveLinkTarget(false)?.FullName : info.LinkTarget;
        }
        catch (IOException) { return null; }
        catch (UnauthorizedAccessException) { return null; }
    }
}

/// <summary>
/// Decides whether two path spellings name the same file: full path, trailing separators
/// dropped, every symbolic link along the path resolved (also those met inside a link's
/// target), letter case judged by a <see cref="CaseRule"/>. Hard links cannot be seen with
/// the BCL and are not detected.
/// </summary>
public sealed class PathIdentity(CaseRule rule, IFileSystemView? fileSystem = null)
{
    /// <summary>Most links followed while resolving one path, as on Linux.</summary>
    public const int MaxLinkHops = 40;

    readonly IFileSystemView fs = fileSystem ?? RealFileSystemView.Instance;
    readonly Dictionary<string, string> canonical = new(StringComparer.Ordinal);
    readonly Dictionary<string, bool> folds = new(StringComparer.Ordinal);
    readonly Dictionary<string, string?> links = new(StringComparer.Ordinal);

    public CaseRule Rule { get; } = rule;

    /// <summary>
    /// Probed on every host: a Windows process may be reading a case-sensitive WSL tree,
    /// and a Linux one a case-folding drive mount.
    /// </summary>
    public static PathIdentity ForHost() => new(CaseRule.Probe);

    /// <summary>
    /// Full path, no trailing separator, every symbolic link resolved; computed once per
    /// spelling. Throws <see cref="ArgumentException"/> on a link loop or more than
    /// <see cref="MaxLinkHops"/> links.
    /// </summary>
    public string Canonical(string path)
    {
        if (!canonical.TryGetValue(path, out var c))
            canonical[path] = c = Resolve(path, Path.TrimEndingDirectorySeparator(Path.GetFullPath(path)));
        return c;
    }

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

    static (string Root, List<string> Parts) Split(string full)
    {
        var root = Path.GetPathRoot(full) ?? "";
        var parts = full[root.Length..]
            .Split([Path.DirectorySeparatorChar, Path.AltDirectorySeparatorChar], StringSplitOptions.RemoveEmptyEntries)
            .ToList();
        return (root, parts);
    }

    /// <summary>
    /// Walks the path one component at a time like realpath: a link's target replaces the
    /// link, relative targets continue from the already resolved folder, and `..` after a
    /// resolved folder leaves that real folder.
    /// </summary>
    string Resolve(string spelling, string full)
    {
        var (root, rest) = Split(full);
        var pending = new LinkedList<string>(rest);
        var current = root;
        int hops = 0;
        while (pending.First is { } node)
        {
            var part = node.Value;
            pending.RemoveFirst();
            if (part == ".") continue;
            if (part == "..")
            {
                current = Path.GetDirectoryName(current) ?? current;
                continue;
            }
            var candidate = Path.Combine(current, part);
            if (!links.TryGetValue(candidate, out var target))
                links[candidate] = target = fs.LinkTarget(candidate);
            if (target == null)
            {
                current = candidate;
                continue;
            }
            if (++hops > MaxLinkHops)
                throw new ArgumentException($"'{spelling}' has too many levels of symbolic links");
            string[] targetParts;
            if (Path.IsPathRooted(target))
            {
                var (targetRoot, parts) = Split(target);
                // a Windows target like \dir keeps the drive of the folder it was met in
                current = OperatingSystem.IsWindows() && targetRoot.Length == 1 ? Path.GetPathRoot(current) ?? root : targetRoot;
                targetParts = [.. parts];
            }
            else
            {
                targetParts = target.Split([Path.DirectorySeparatorChar, Path.AltDirectorySeparatorChar], StringSplitOptions.RemoveEmptyEntries);
            }
            for (int i = targetParts.Length - 1; i >= 0; i--) pending.AddFirst(targetParts[i]);
        }
        return Path.TrimEndingDirectorySeparator(current);
    }

    /// <summary>
    /// Two canonical spellings that differ only by case, compared component by component.
    /// At the first component that differs, its folder decides: both names listed there,
    /// or only one of them present, means different files; both present but listed once
    /// means the folder folds case and the walk goes on inside that one folder; neither
    /// present asks the nearest existing folder's own case policy. When that cannot be
    /// learned they count as one file (refuse rather than risk an overwrite).
    /// </summary>
    bool ProbeSame(string a, string b)
    {
        var (rootA, partsA) = Split(a);
        var (_, partsB) = Split(b);
        if (partsA.Count != partsB.Count) return false;
        var folder = rootA;
        for (int i = 0; i < partsA.Count; i++)
        {
            string pa = partsA[i], pb = partsB[i];
            if (!string.Equals(pa, pb, StringComparison.Ordinal))
            {
                if (fs.Entries(folder) is { } names && names.Contains(pa) && names.Contains(pb)) return false;
                bool ea = fs.Exists(Path.Combine(folder, pa)), eb = fs.Exists(Path.Combine(folder, pb));
                if (ea != eb) return false;
                if (!ea && !FoldsCase(NearestExisting(folder))) return false;
            }
            folder = Path.Combine(folder, pa);
        }
        return true;
    }

    string? NearestExisting(string dir)
    {
        string? probe = dir;
        while (probe != null && !fs.Exists(probe)) probe = Path.GetDirectoryName(probe);
        return probe;
    }

    /// <summary>
    /// Whether a folder folds case, learned only from its own entries spelled with flipped
    /// case (a mount point or a per-folder setting may differ from its parent). Nothing is
    /// created to find out; an empty or unreadable folder stays undecidable (true).
    /// </summary>
    bool FoldsCase(string? dir)
    {
        if (dir == null) return true;
        if (folds.TryGetValue(dir, out var known)) return known;
        bool result = true;   // undecidable: refuse
        if (fs.Entries(dir) is { } names)
            foreach (var name in names)
            {
                var flipped = new string(name.Select(ch => char.IsUpper(ch) ? char.ToLowerInvariant(ch) : char.ToUpperInvariant(ch)).ToArray());
                if (flipped == name || names.Contains(flipped)) continue;   // no letters, or a real other entry
                if (!fs.Exists(Path.Combine(dir, name))) continue;           // e.g. a dangling link: no answer
                result = fs.Exists(Path.Combine(dir, flipped));
                break;
            }
        folds[dir] = result;
        return result;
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

        bool Repeat(Destination d) => d.Input >= 0 && root[d.Input] != d.Input;

        for (int i = 0; i < plan.Count; i++)
            for (int k = 0; k < inputs.Count && !Repeat(plan[i]); k++)
                if (root[k] == k && paths.Same(plan[i].Path, inputs[k]))
                {
                    Add(plan[i].Writer is not ("-o" or "--seg-png") && root[plan[i].Input] == k
                            ? $"{plan[i].Writer} would overwrite itself with its output"
                            : $"{plan[i].Writer} would overwrite the input {Quote(inputs[k])}",
                        plan[i].Writer is "-o" or "--seg-png"
                            ? $"choose another {plan[i].Writer} file name"
                            : "rename the input or use --out-dir");
                    break;
                }

        var taken = new bool[plan.Count];
        for (int i = 0; i < plan.Count; i++)
        {
            if (taken[i] || Repeat(plan[i])) continue;
            for (int j = i + 1; j < plan.Count; j++)
            {
                if (taken[j] || Repeat(plan[j]) || !paths.Same(plan[i].Path, plan[j].Path)) continue;
                taken[j] = true;
                if (plan[i].Writer == "-o" && plan[j].Writer == "--seg-png")
                    Add($"-o and --seg-png both name {Quote(plan[i].Path)}", "give them different file names");
                else
                    Add($"{plan[i].Writer} and {plan[j].Writer} would both write {Quote(plan[i].Path)}",
                        plan[i].Writer == "--seg-png" || plan[j].Writer == "--seg-png"
                            ? "choose another --seg-png file name" : "rename one input or run them separately");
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
