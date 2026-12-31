using System.Runtime.CompilerServices;
using System.Text.Json;
using System.Text.RegularExpressions;
using Xunit;

namespace Vecto.Tests;

/// <summary>The texts of the app: every language has all of them, and each can be filled in and counted like the English one.</summary>
public class TextsTests
{
    static readonly string App = Path.GetFullPath(Path.Combine(Path.GetDirectoryName(Here())!, "..", "Vecto.App"));
    static string Here([CallerFilePath] string file = "") => file;

    static Dictionary<string, string> Read(string tag) =>
        JsonSerializer.Deserialize<Dictionary<string, string>>(File.ReadAllText(Path.Combine(App, "Texts", tag + ".json")))!;

    static readonly Dictionary<string, string> English = Read("en");

    /// <summary>Key combinations: the name of the key is translated, the rest is the same everywhere.</summary>
    static readonly string[] Everywhere = ["app.open.tip", "app.paste.tip", "colors.undo.tip"];

    public static IEnumerable<object[]> Languages =>
        Directory.GetFiles(Path.Combine(App, "Texts"), "*.json").Select(f => new object[] { Path.GetFileNameWithoutExtension(f) });

    /// <summary>How many forms a number has, for whole numbers (Unicode CLDR). Turkish and the languages of East Asia use one after a number.</summary>
    static int Forms(string tag) => tag switch
    {
        "ja" or "zh" or "ko" or "tr" => 1,
        "pl" or "cs" or "sk" or "ru" or "uk" or "sr" or "hr" or "ro" => 3,
        "sl" => 4,
        "ar" => 6,
        _ => 2,
    };

    static string[] Blanks(string text) => Regex.Matches(text, @"\{\w+\}").Select(m => m.Value).Distinct().Order(StringComparer.Ordinal).ToArray();

    [Theory]
    [MemberData(nameof(Languages))]
    public void EveryLanguage_SaysEverythingAndNothingElse(string tag)
    {
        var texts = Read(tag);
        Assert.Equal(English.Keys.Where(k => tag == "en" || !Everywhere.Contains(k)).Order(StringComparer.Ordinal), texts.Keys.Order(StringComparer.Ordinal));
        foreach (var (key, text) in texts)
        {
            Assert.True(text.Length > 0 && text == text.Trim(), $"{tag} {key}: \"{text}\"");
            Assert.True(Blanks(English[key]).SequenceEqual(Blanks(text)), $"{tag} {key}: other blanks than in English: {text}");
            int forms = text.Split('|').Length;
            Assert.True(forms == (English[key].Contains('|') ? Forms(tag) : 1), $"{tag} {key}: {forms} forms");
            Assert.False(Regex.IsMatch(text, @"\p{IsCyrillic}[a-zA-Z]|[a-zA-Z]\p{IsCyrillic}|\p{IsGreek}[a-zA-Z]|[a-zA-Z]\p{IsGreek}"), $"{tag} {key}: letters of two alphabets in one word: {text}");
        }
    }

    [Fact]
    public void TheListOfLanguages_FitsTheFilesAndThePackage()
    {
        var files = Languages.Select(l => (string)l[0]).Order(StringComparer.Ordinal).ToArray();
        var listed = Regex.Matches(File.ReadAllText(Path.Combine(App, "Words.cs")), @"new\(""(\w+)"", ""[^""]+""").Select(m => m.Groups[1].Value);
        Assert.Equal(files, listed.Order(StringComparer.Ordinal));
        // the Store shows the languages that the package names; some of them only with a country or a script
        var package = Regex.Matches(File.ReadAllText(Path.Combine(App, "..", "AppxManifest.xml")), @"<Resource Language=""(\w+)[-\w]*""").Select(m => m.Groups[1].Value);
        Assert.Equal(files, package.Order(StringComparer.Ordinal));
    }

    /// <summary>docs/store/listing: a page for every language of the app, within what the Microsoft Store allows.</summary>
    [Theory]
    [MemberData(nameof(Languages))]
    public void EveryLanguage_HasItsStorePage(string tag)
    {
        var page = File.ReadAllText(Path.Combine(App, "..", "docs", "store", "listing", tag + ".md")).ReplaceLineEndings("\n");
        string Part(string name) => page.Split("## " + name + "\n")[1].Split("\n## ")[0].Trim();
        string[] Lines(string name) => Part(name).Split('\n').Where(l => l.StartsWith("- ", StringComparison.Ordinal)).Select(l => l[2..]).ToArray();
        Assert.InRange(Part("Short description").Length, 60, 270);
        Assert.InRange(Part("Description").Length, 500, 10_000);
        Assert.InRange(Part("What's new").Length, 100, 1500);
        Assert.InRange(Lines("Features").Length, 5, 20);
        Assert.All(Lines("Features"), f => Assert.InRange(f.Length, 1, 200));
        Assert.Equal(7, Lines("Search terms").Length);
        Assert.All(Lines("Search terms"), t => Assert.InRange(t.Length, 1, 40));
        Assert.InRange(string.Join(' ', Lines("Search terms")).Split(' ').Length, 7, 21);
        var pictures = Part("Pictures").Split('\n');
        Assert.Equal(8, pictures.Length);
        Assert.All(pictures, p => Assert.Equal(2, p.Split(" | ").Length));
        Assert.DoesNotContain("github", page, StringComparison.OrdinalIgnoreCase);
        // what is free is said four times, and it is the number in the app
        var free = Regex.Match(File.ReadAllText(Path.Combine(App, "DailyLimit.cs")), @"const int Free = (\d+);").Groups[1].Value;
        Assert.Equal(4, Regex.Count(page.Split("## Pictures")[0], $@"(?<![\d.,]){free}(?![\d.,])"));
    }

    [Fact]
    public void EveryTextThatIsUsed_IsThere_AndTheOtherWayRound()
    {
        var code = string.Join('\n', Directory.GetFiles(App, "*.*", SearchOption.AllDirectories)
            .Where(f => (f.EndsWith(".cs", StringComparison.Ordinal) || f.EndsWith(".xaml", StringComparison.Ordinal)) && !Regex.IsMatch(f, @"[\\/](obj|bin)[\\/]"))
            .Select(File.ReadAllText));
        foreach (Match used in Regex.Matches(code, @"\{DynamicResource T\.([\w.]+)\}")) Assert.True(English.ContainsKey(used.Groups[1].Value), used.Value);
        // the tour puts its keys together from the names of its steps
        foreach (Match step in Regex.Matches(code, @"new\(""(\w+)"", \w+\)")) Assert.True(English.ContainsKey("tour." + step.Groups[1].Value), step.Value);
        foreach (var key in English.Keys.Where(k => !Regex.IsMatch(k, @"^tour\.\w+(\.(body|do))?$")))
            Assert.True(code.Contains("T." + key + "}") || code.Contains("\"" + key + "\"") || code.Contains("\"T." + key + "\""), key + " is not used");
    }
}
