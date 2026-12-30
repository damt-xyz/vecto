namespace Vecto.Tests;

/// <summary>A folder of this test run alone, so that two runs side by side do not write to the same file. Gone when the run ends.</summary>
static class TestFolder
{
    static readonly Lazy<string> Made = new(() =>
    {
        var folder = Directory.CreateTempSubdirectory("vecto-tests-").FullName;
        AppDomain.CurrentDomain.ProcessExit += (_, _) =>
        {
            try { Directory.Delete(folder, recursive: true); }
            catch (IOException) { }
            catch (UnauthorizedAccessException) { }
        };
        return folder;
    });

    public static string Sub(string name) => Directory.CreateDirectory(Path.Combine(Made.Value, name)).FullName;
}
