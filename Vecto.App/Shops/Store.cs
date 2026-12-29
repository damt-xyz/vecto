using System.Windows;
using System.Windows.Interop;
using Windows.Services.Store;

namespace Vecto.App;

/// <summary>
/// The edition in the Microsoft Store. The app itself has a price and a free trial without an end: the trial is the free
/// version, and buying the app is the lifetime purchase. Whoever has bought Vecto before therefore has it already.
/// Every subscription that belongs to the app lifts the limit as well.
/// Windows answers from its own records, also without a connection; only prices and purchases need the internet.
/// </summary>
internal static class Shop
{
    public static IShop? Open(Window window) => new MicrosoftStore(window);
}

internal sealed class MicrosoftStore : IShop
{
    readonly StoreContext _store;

    public event Action? Changed;

    public MicrosoftStore(Window window)
    {
        _store = StoreContext.GetDefault();
        // the Store's own windows need to know which one they belong to
        WinRT.Interop.InitializeWithWindow.Initialize(_store, new WindowInteropHelper(window).Handle);
        _store.OfflineLicensesChanged += (_, _) => Changed?.Invoke();
    }

    public async Task<bool?> Paid()
    {
        var license = await _store.GetAppLicenseAsync();
        if (license == null) return null;
        // valid subscriptions only: the Store takes the others off this list
        if (license.AddOnLicenses.Values.Any(l => l.IsActive)) return true;
        if (license.IsTrial) return false;
        // neither bought nor a trial: not started from the Store
        return license.IsActive ? true : null;
    }

    public async Task<IReadOnlyList<Offer>> Offers()
    {
        var offers = new List<Offer>();
        var app = await _store.GetStoreProductForCurrentAppAsync();
        if (app.Product is { } vecto) offers.Add(new(vecto.StoreId, false, vecto.Price.FormattedPrice));
        var more = await _store.GetAssociatedStoreProductsAsync(["Durable"]);   // subscriptions are durable, too
        foreach (var product in more.Products?.Values ?? [])
            if (product.Skus.Any(s => s.IsSubscription)) offers.Add(new(product.StoreId, true, product.Price.FormattedPrice));
        return offers;
    }

    public async Task<Purchase> Buy(Offer offer) => (await _store.RequestPurchaseAsync(offer.Id)).Status switch
    {
        StorePurchaseStatus.Succeeded or StorePurchaseStatus.AlreadyPurchased => Purchase.Done,
        StorePurchaseStatus.NotPurchased => Purchase.Cancelled,
        _ => Purchase.Failed,
    };
}
