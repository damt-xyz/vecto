using System.Collections.Concurrent;

namespace Vecto.App;

/// <summary>Part of <c>Vecto.exe --smoke</c>: a second start reaches the first one, or gives up in time.</summary>
static class OneWindowSmoke
{
    public static void Run()
    {
        string name = "damt.xyz.Vecto.smoke." + Guid.NewGuid().ToString("N");
        var seen = new BlockingCollection<string?>();
        using (var first = new OneWindow(name))
        {
            Check(first.IsFirst, "the first start is the first");
            first.Listen(picture => { seen.Add(picture); return picture != "C:\\refused.png"; });
            using var second = new OneWindow(name);
            Check(!second.IsFirst, "the second start is not");
            Check(second.HandOver(null) && Next() == null, "a start without a picture");
            // twice: the first one listens again after every visitor
            for (int i = 0; i < 2; i++)
                Check(second.HandOver("C:\\Bilder\\Žluťoučký kůň 馬.png") && Next() == "C:\\Bilder\\Žluťoučký kůň 馬.png", "a picture");
            Check(!second.HandOver("C:\\refused.png") && Next() != null, "the first one can refuse");
        }
        using var alone = new OneWindow(name);
        Check(alone.IsFirst, "the name is free again");
        Check(!alone.HandOver(null), "nobody answers");

        string? Next() => seen.TryTake(out var p, 5000) ? p : throw new InvalidOperationException("one window: nothing arrived");
        static void Check(bool ok, string what)
        {
            if (!ok) throw new InvalidOperationException("one window: " + what);
        }
    }
}
