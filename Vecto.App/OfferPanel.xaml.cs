using System.Windows;
using System.Windows.Controls;

namespace Vecto.App;

/// <summary>What unlimited exports cost, and the way to them. The prices are always the shop's own.</summary>
public partial class OfferPanel : UserControl
{
    DailyLimit? _limit;
    int _visit;   // an answer of the shop may arrive after the panel was closed, or opened again

    /// <summary>Something to tell the user once.</summary>
    public event Action<string>? Said;

    public OfferPanel()
    {
        InitializeComponent();
        Visibility = Visibility.Collapsed;
    }

    public bool IsOpen => Visibility == Visibility.Visible;

    internal void Open(DailyLimit limit)
    {
        _limit = limit;
        bool some = limit.Left > 0;
        Heading.Text = some ? "Unlimited Vecto" : $"Your {DailyLimit.Free} free pictures for today are used";
        Body.Text = some
            ? $"You can export {DailyLimit.Free} different pictures a day for free. With unlimited Vecto, as many as you like."
            : $"Tomorrow there are {DailyLimit.Free} new ones. With unlimited Vecto you can export as many as you like, starting now.";
        Visibility = Visibility.Visible;
        Dispatcher.BeginInvoke(() => Later.Focus(), System.Windows.Threading.DispatcherPriority.Input);
        _ = Ask();
    }

    public void Close()
    {
        _visit++;
        Visibility = Visibility.Collapsed;
    }

    void Show(Border card, System.Windows.Documents.Run price, Offer? offer)
    {
        card.Tag = offer;
        price.Text = offer?.Price ?? "";
        card.Visibility = offer == null ? Visibility.Collapsed : Visibility.Visible;
    }

    void Tell(string text)
    {
        Status.Text = text;
        Status.Visibility = text == "" ? Visibility.Collapsed : Visibility.Visible;
    }

    internal async Task Ask()
    {
        int visit = ++_visit;
        Show(Lifetime, LifetimePrice, null);
        Show(Monthly, MonthlyPrice, null);
        Tell("Asking the Microsoft Store for the prices …");
        IReadOnlyList<Offer> offers;
        try
        {
            offers = await _limit!.Shop.Offers();
        }
        catch (Exception)
        {
            offers = [];
        }
        if (visit != _visit) return;
        Show(Lifetime, LifetimePrice, offers.FirstOrDefault(o => !o.Monthly));
        Show(Monthly, MonthlyPrice, offers.FirstOrDefault(o => o.Monthly));
        Tell(offers.Count > 0 ? "" : "The Microsoft Store does not answer. Is this computer online?");
    }

    async void OnBuy(object sender, RoutedEventArgs e)
    {
        var card = ReferenceEquals(((FrameworkElement)((FrameworkElement)sender).Parent).Parent, Lifetime) ? Lifetime : Monthly;
        if (card.Tag is Offer offer) await Buy(offer);
    }

    internal async Task Buy(Offer offer)
    {
        Choices.IsEnabled = false;
        Tell("");
        Purchase done;
        try
        {
            done = await _limit!.Shop.Buy(offer);
        }
        catch (Exception)
        {
            done = Purchase.Failed;
        }
        Choices.IsEnabled = true;
        if (done == Purchase.Failed) Tell("That did not work. Please try again later.");
        if (done != Purchase.Done) return;
        _limit!.Lift();
        Close();
        Said?.Invoke("Thank you! You can now export as many pictures as you like.");
    }

    async void OnAgain(object sender, RoutedEventArgs e)
    {
        Again.IsEnabled = false;
        await _limit!.Ask();
        Again.IsEnabled = true;
        if (_limit.Applies) Tell("The Microsoft Store does not know of a purchase. Is it open with the account you bought Vecto with?");
        else
        {
            Close();
            Said?.Invoke("Found it. You can export as many pictures as you like.");
        }
    }

    void OnLater(object sender, RoutedEventArgs e) => Close();
}
