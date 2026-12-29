using System.Windows;

namespace Vecto.App;

/// <summary>The free edition: no shop, no limit, no code that asks for anything.</summary>
internal static class Shop
{
    public static IShop? Open(Window window) => null;
}
