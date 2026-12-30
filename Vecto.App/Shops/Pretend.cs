using System.Windows;

namespace Vecto.App;

/// <summary>For trying the limit and the purchase window without the Store: nothing is sold, nothing is remembered.</summary>
internal static class Shop
{
    public static IShop? Open(Window window) => new PretendShop();
}

internal sealed class PretendShop : IShop
{
    bool _paid;

    public event Action? Changed;

    public Task<bool?> Paid() => Task.FromResult<bool?>(_paid);

    public async Task<IReadOnlyList<Offer>> Offers()
    {
        await Task.Delay(600);
        return [new("lifetime", false, "$29.99"), new("monthly", true, "$3.99")];
    }

    public async Task<Purchase> Buy(Offer offer)
    {
        var answer = MessageBox.Show($"The Microsoft Store would now ask for {offer.Price}.\n\nPretend to pay?", "Trying it out: nothing is sold",
            MessageBoxButton.YesNo);
        await Task.Delay(400);
        if (answer != MessageBoxResult.Yes) return Purchase.Cancelled;
        _paid = true;
        Changed?.Invoke();
        return Purchase.Done;
    }
}
