using System.Globalization;
using System.Runtime.InteropServices;
using System.Windows;
using System.Windows.Data;
using System.Windows.Interop;
using System.Windows.Media;
using Microsoft.Win32;

namespace Vecto.App;

/// <summary>Light or dark. Without a choice of the user it is what Windows uses for programs.</summary>
internal static class Look
{
    public static bool IsLight { get; private set; }

    public static void Use(bool? light)
    {
        IsLight = light ?? SystemIsLight();
        var colors = new ResourceDictionary { Source = new Uri($"pack://application:,,,/Themes/{(IsLight ? "Light" : "Dark")}.xaml") };
        Application.Current.Resources.MergedDictionaries[0] = colors;
        foreach (Window window in Application.Current.Windows) Frame(window);
    }

    static bool SystemIsLight()
    {
        try
        {
            return Registry.GetValue(@"HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize", "AppsUseLightTheme", 1) is not 0;
        }
        catch (Exception e) when (e is System.IO.IOException or System.Security.SecurityException)
        {
            return false;
        }
    }

    /// <summary>The title bar in the colour of the bar below it (Windows 11; Windows 10 only knows light and dark).</summary>
    public static void Frame(Window window)
    {
        var handle = new WindowInteropHelper(window).Handle;
        if (handle == 0) return;
        int dark = IsLight ? 0 : 1;
        _ = DwmSetWindowAttribute(handle, 20, ref dark, sizeof(int));
        var c = ((SolidColorBrush)Application.Current.FindResource("VSurface")).Color;
        int color = c.R | c.G << 8 | c.B << 16;
        _ = DwmSetWindowAttribute(handle, 35, ref color, sizeof(int));
    }

    [DllImport("dwmapi.dll")]
    static extern int DwmSetWindowAttribute(IntPtr hwnd, int attribute, ref int value, int size);
}

/// <summary>True when the bound number is the one in the parameter: for buttons of which one is pressed.</summary>
public sealed class IsNumber : IValueConverter
{
    static int Number(object? v) => System.Convert.ToInt32(v, CultureInfo.InvariantCulture);
    public object Convert(object value, Type target, object parameter, CultureInfo culture) => Number(value) == Number(parameter);
    public object ConvertBack(object value, Type target, object parameter, CultureInfo culture) => value is true ? Number(parameter) : Binding.DoNothing;
}
