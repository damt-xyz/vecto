using System.Globalization;
using System.IO;
using System.Text.Json;
using System.Windows;
using System.Windows.Markup;

namespace Vecto.App;

/// <param name="Name">What its speakers call it. No flags: a language is not a country.</param>
public sealed record Language(string Tag, string Name, bool RightToLeft = false);

/// <summary>
/// The texts of the app in every language it speaks, from <c>Texts/*.json</c>. XAML takes them as
/// <c>DynamicResource T.…</c> and code as <c>T("key")</c>; both change at once when another language is chosen.
/// A text that a language lacks is shown in English.
/// </summary>
internal static class Words
{
    public static readonly IReadOnlyList<Language> All =
    [
        new("en", "English"), new("de", "Deutsch"), new("es", "Español"), new("fr", "Français"), new("it", "Italiano"),
        new("pt", "Português"), new("nl", "Nederlands"), new("pl", "Polski"), new("cs", "Čeština"), new("sk", "Slovenčina"),
        new("sr", "Srpski"), new("hr", "Hrvatski"), new("sl", "Slovenščina"), new("mk", "Македонски"), new("bg", "Български"),
        new("sq", "Shqip"), new("ro", "Română"), new("el", "Ελληνικά"), new("tr", "Türkçe"), new("ru", "Русский"),
        new("uk", "Українська"), new("ar", "العربية", RightToLeft: true), new("ja", "日本語"), new("zh", "简体中文"), new("ko", "한국어"),
    ];

    /// <summary>Languages of Windows that one of ours serves well.</summary>
    static readonly Dictionary<string, string> Neighbours = new() { ["bs"] = "hr", ["mo"] = "ro", ["sh"] = "sr" };

    public static Language Current { get; private set; } = All[0];
    static readonly Dictionary<string, string> English = Read("en");
    static Dictionary<string, string> _texts = English;

    public static event Action? Changed;

    /// <param name="tag">The user's own choice; without one it is the language of Windows.</param>
    public static void Use(string? tag)
    {
        Current = All.FirstOrDefault(l => l.Tag == tag) ?? For(CultureInfo.CurrentUICulture);
        _texts = new(English);
        foreach (var (key, text) in Current.Tag == "en" ? [] : Read(Current.Tag)) _texts[key] = text;
        foreach (var key in _texts.Keys.ToList()) _texts[key] = _texts[key].Replace("{ctrl}", _texts["key.ctrl"], StringComparison.Ordinal);
        var texts = new ResourceDictionary();
        foreach (var (key, text) in _texts) texts["T." + key] = text;
        Application.Current.Resources.MergedDictionaries[1] = texts;
        foreach (Window window in Application.Current.Windows) Dress(window);
        Changed?.Invoke();
    }

    /// <summary>Reading direction, and the language that decides which letters Windows takes for Chinese and Japanese.</summary>
    public static void Dress(FrameworkElement window)
    {
        window.FlowDirection = Current.RightToLeft ? FlowDirection.RightToLeft : FlowDirection.LeftToRight;
        window.Language = XmlLanguage.GetLanguage(Current.Tag == "zh" ? "zh-Hans" : Current.Tag);
    }

    internal static Language For(CultureInfo culture)
    {
        // traditional Chinese is another script, not another accent
        if (culture.Name is "zh-TW" or "zh-HK" or "zh-MO" || culture.Name.StartsWith("zh-Hant", StringComparison.Ordinal)) return All[0];
        var tag = culture.TwoLetterISOLanguageName;
        tag = Neighbours.GetValueOrDefault(tag, tag);
        return All.FirstOrDefault(l => l.Tag == tag) ?? All[0];
    }

    public static string T(string key) => _texts[key];
    public static string T(string key, params object[] values) => string.Format(CultureInfo.CurrentCulture, _texts[key], values);

    /// <summary>A number and what is counted: "1 shape", "5 shapes". The forms are separated by "|", in the order of <see cref="Form"/>.</summary>
    public static string Count(string key, long n)
    {
        var forms = _texts[key].Split('|');
        return string.Format(CultureInfo.CurrentCulture, forms[Math.Min(Form(Current.Tag, n), forms.Length - 1)], n.ToString("N0", CultureInfo.CurrentCulture));
    }

    /// <summary>Which form a number takes (Unicode CLDR, whole numbers).</summary>
    internal static int Form(string language, long n)
    {
        long ten = n % 10, hundred = n % 100;
        return language switch
        {
            "ja" or "zh" or "ko" => 0,
            "fr" or "pt" => n <= 1 ? 0 : 1,
            "cs" or "sk" => n == 1 ? 0 : n is >= 2 and <= 4 ? 1 : 2,
            "pl" => n == 1 ? 0 : ten is >= 2 and <= 4 && hundred is not (>= 12 and <= 14) ? 1 : 2,
            "ru" or "uk" or "sr" or "hr" => ten == 1 && hundred != 11 ? 0 : ten is >= 2 and <= 4 && hundred is not (>= 12 and <= 14) ? 1 : 2,
            "mk" => ten == 1 && hundred != 11 ? 0 : 1,
            "sl" => hundred switch { 1 => 0, 2 => 1, 3 or 4 => 2, _ => 3 },
            "ro" => n == 1 ? 0 : n == 0 || hundred is >= 1 and <= 19 ? 1 : 2,
            "ar" => n is >= 0 and <= 2 ? (int)n : hundred switch { >= 3 and <= 10 => 3, >= 11 => 4, _ => 5 },
            _ => n == 1 ? 0 : 1,
        };
    }

    static Dictionary<string, string> Read(string tag)
    {
        using var file = typeof(Words).Assembly.GetManifestResourceStream($"Texts.{tag}.json")
            ?? throw new FileNotFoundException("Texts." + tag);
        return JsonSerializer.Deserialize<Dictionary<string, string>>(file)!;
    }
}
