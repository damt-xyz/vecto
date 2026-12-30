using System.IO;
using System.Windows;

namespace Vecto.App;

/// <summary>Part of <c>Vecto.exe --smoke</c>: the free pictures of a day and the way to unlimited ones, with a shop made up here.</summary>
internal static class LimitSmoke
{
    internal sealed class TestShop : IShop
    {
        public bool? Knows = false;
        public bool Breaks;
        public Purchase Answer = Purchase.Cancelled;
        public string? Bought;
        public event Action? Changed;
        public void Tell() => Changed?.Invoke();
        public Task<bool?> Paid() => Breaks ? throw new InvalidOperationException("no shop") : Task.FromResult(Knows);
        public Task<IReadOnlyList<Offer>> Offers() => Breaks ? throw new InvalidOperationException("no shop")
            : Task.FromResult<IReadOnlyList<Offer>>([new("life", false, "29 €"), new("month", true, "4 €")]);
        public Task<Purchase> Buy(Offer offer)
        {
            Bought = offer.Id;
            return Task.FromResult(Answer);
        }
    }

    internal static void Run()
    {
        var file = Path.Combine(Path.GetTempPath(), "vecto-limit-smoke", "today.json");
        if (File.Exists(file)) File.Delete(file);
        var day = new DateOnly(2027, 1, 31);
        var shop = new TestShop();
        DailyLimit Start()
        {
            var limit = new DailyLimit(shop, file, () => day);
            Now(limit.Ask());
            return limit;
        }

        var l = Start();
        const int free = DailyLimit.Free;
        Require(l.Applies && l.Left == free && l.Allows("a"), "a new day starts with all of them");
        l.Count("a");
        l.Count("a");
        l.Count(null);
        Require(l.Left == free - 1, "a picture counts once, an example never");
        for (int i = 2; i < free; i++) l.Count("picture " + i);
        Require(l.Left == 1 && l.Allows("c"), "the last one is still free");
        l.Count("c");
        Require(l.Left == 0 && !l.Allows("d") && l.Allows("a") && l.Allows(null), "one more is refused, those already counted are not");
        l = Start();
        Require(l.Left == 0 && !l.Allows("d") && l.Allows("c"), "the day is remembered after a new start");
        day = day.AddDays(1);
        Require(l.Left == free && l.Allows("d"), "midnight brings new ones, also while Vecto is open");
        l.Count("d");
        Require(Start().Left == free - 1, "the new day replaces the old one");

        // nobody who has paid is held up: not by a shop that knows, that cannot tell or that fails
        foreach (var (knows, breaks) in new (bool?, bool)[] { (true, false), (null, false), (false, true) })
        {
            (shop.Knows, shop.Breaks) = (knows, breaks);
            l = Start();
            foreach (var p in "efghi") l.Count(p.ToString());
            Require(!l.Applies && l.Allows("z") && l.Left == free - 1, $"no limit when the shop says {knows}, broken {breaks}");
        }

        // bought or run out while Vecto is open
        (shop.Knows, shop.Breaks) = (false, false);
        l = Start();
        shop.Knows = true;
        shop.Tell();
        Require(!l.Applies, "a purchase made elsewhere counts at once");
        shop.Knows = false;
        shop.Tell();
        Require(l.Applies, "a subscription that has ended ends");

        foreach (var damaged in new[] { "", "{", "null", "[]", "{\"Day\":null,\"Pictures\":null}" })
        {
            File.WriteAllText(file, damaged);
            Require(Start().Left == free, "a damaged note is an empty one: " + damaged);
        }

        Panel(shop, Start);
    }

    static void Panel(TestShop shop, Func<DailyLimit> start)
    {
        var limit = start();
        var panel = new OfferPanel();
        var said = new List<string>();
        panel.Said += said.Add;

        panel.Open(limit);
        Require(panel.IsOpen && panel.LifetimePrice.Text == "29 €" && panel.MonthlyPrice.Text == "4 €", "the prices are the shop's");
        shop.Answer = Purchase.Cancelled;
        Now(panel.Buy((Offer)panel.Monthly.Tag));
        Require(shop.Bought == "month" && panel.IsOpen && limit.Applies && panel.Choices.IsEnabled && said.Count == 0, "a cancelled purchase changes nothing");
        shop.Answer = Purchase.Failed;
        Now(panel.Buy((Offer)panel.Lifetime.Tag));
        Require(shop.Bought == "life" && panel.IsOpen && limit.Applies && panel.Status.Visibility == Visibility.Visible, "a failed one says so");
        shop.Answer = Purchase.Done;
        Now(panel.Buy((Offer)panel.Lifetime.Tag));
        Require(!panel.IsOpen && !limit.Applies && said.Count == 1, "a purchase lifts the limit");
        shop.Tell();   // its own books still say "not paid"
        Require(!limit.Applies, "and it stays lifted");

        limit = start();
        shop.Breaks = true;
        panel.Open(limit);
        Require(panel.IsOpen && panel.Status.Text != "" && panel.Lifetime.Visibility == Visibility.Collapsed && panel.Monthly.Visibility == Visibility.Collapsed,
            "a shop out of reach shows a message and no empty offers");
        shop.Breaks = false;
        panel.Close();
    }

    /// <summary>Everything here answers at once; a task still running would be a mistake.</summary>
    internal static void Now(Task task)
    {
        Require(task.IsCompleted, "answered at once");
        task.GetAwaiter().GetResult();
    }

    static void Require(bool condition, string message)
    {
        if (!condition) throw new InvalidOperationException("Limit smoke: " + message);
    }
}
