using System.IO;
using System.Text.Json;
using System.Text.Json.Serialization;
using Vecto.Core;

namespace Vecto.App;

/// <summary>Last-used options, persisted to %APPDATA%\Vecto\settings.json between runs.</summary>
public sealed class AppSettings
{
    public bool AutoColors { get; set; } = true;
    public int ColorCount { get; set; } = 12;
    public int StyleIndex { get; set; }
    public int DetailIndex { get; set; } = 1;
    public bool NoBackground { get; set; }
    public bool Trim { get; set; }
    public bool? Closed { get; set; }
    public LengthUnit Unit { get; set; }
    /// <summary>The width, or the height, in this unit; not kept for pixels.</summary>
    public double? Length { get; set; }
    public bool ByHeight { get; set; }
    public double WindowWidth { get; set; } = 1280;
    public double WindowHeight { get; set; } = 780;
    public bool WindowMaximized { get; set; }
    /// <summary>The user's own choice; without one Vecto follows Windows.</summary>
    public bool? Light { get; set; }
    /// <summary>The user's own choice; without one Vecto speaks the language of Windows.</summary>
    public string? Language { get; set; }
    /// <summary>Greet at the next start? A settings file from before there was a greeting belongs to someone who
    /// knows Vecto already.</summary>
    public bool? ShowWelcome { get; set; }

    /// <summary>A `portable.txt` beside the exe flips settings to live there too (the
    /// portable ZIP ships it); otherwise %APPDATA%\Vecto as usual.</summary>
    internal static string Folder =>
        File.Exists(Path.Combine(AppContext.BaseDirectory, "portable.txt"))
            ? AppContext.BaseDirectory
            : Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.ApplicationData), "Vecto");

    /// <summary>For the self-test: nothing of it reaches the user's own settings, or the shop.</summary>
    [JsonIgnore]
    public bool Temporary { get; init; }

    static string FilePath => Path.Combine(Folder, "settings.json");

    public static AppSettings Load()
    {
        AppSettings settings;
        try
        {
            settings = File.Exists(FilePath)
                ? JsonSerializer.Deserialize<AppSettings>(File.ReadAllText(FilePath)) ?? new()
                : new() { ShowWelcome = true };
        }
        catch
        {
            // corrupt or unreadable settings must never block startup
            return new();
        }
        settings.Sanitize();
        return settings;
    }

    /// <summary>Clamps every field to a valid range so a corrupt settings file can never
    /// break startup (e.g. a negative window size throwing in the MainWindow constructor).</summary>
    void Sanitize()
    {
        ColorCount = Math.Clamp(ColorCount, 2, 32);                       // matches the UI slider
        if (!Enum.IsDefined(typeof(ImageStyle), StyleIndex)) StyleIndex = 0;
        if (!Enum.IsDefined(typeof(DetailLevel), DetailIndex)) DetailIndex = 1;
        if (!Enum.IsDefined(Unit)) Unit = LengthUnit.Pixel;
        if (Unit == LengthUnit.Pixel || Length is not > 0 || !double.IsFinite(Length.Value)) Length = null;
        if (double.IsNaN(WindowWidth) || double.IsInfinity(WindowWidth)) WindowWidth = 1280;
        if (double.IsNaN(WindowHeight) || double.IsInfinity(WindowHeight)) WindowHeight = 780;
        WindowWidth = Math.Clamp(WindowWidth, 320, 16384);
        WindowHeight = Math.Clamp(WindowHeight, 240, 16384);
    }

    public void Save()
    {
        if (Temporary) return;
        try
        {
            Directory.CreateDirectory(Path.GetDirectoryName(FilePath)!);
            File.WriteAllText(FilePath, JsonSerializer.Serialize(this, new JsonSerializerOptions { WriteIndented = true }));
        }
        catch
        {
            // best-effort; a read-only profile must not crash shutdown
        }
    }
}
