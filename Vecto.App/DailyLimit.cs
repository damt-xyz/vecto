using System.IO;
using System.Text.Json;

namespace Vecto.App;

/// <summary>A way to lift the limit, with the price as the shop writes it in the user's country.</summary>
internal sealed record Offer(string Id, bool Monthly, string Price);

internal enum Purchase { Done, Cancelled, Failed }

/// <summary>The shop this copy of Vecto came from. The free edition has none, and therefore no limit.</summary>
internal interface IShop
{
    /// <summary>Has the user paid? Null when the shop cannot tell.</summary>
    Task<bool?> Paid();
    Task<IReadOnlyList<Offer>> Offers();
    Task<Purchase> Buy(Offer offer);
    /// <summary>Something was bought or ran out while Vecto is open. May come on any thread.</summary>
    event Action? Changed;
}

/// <summary>
/// Without paying, ten pictures a day can be exported. Tracing and looking are never limited, and a picture counts
/// once a day, in however many formats and settings it is exported.
/// Someone who has paid must never be held up: nothing is refused until the shop has clearly said "not paid".
/// The note of today's pictures is a plain file. It is no lock; the free edition is one download away.
/// </summary>
internal sealed class DailyLimit
{
    // some languages have to agree with this number ("offer.some" in Texts, docs/store/listing): change it there, too
    public const int Free = 10;

    sealed class Note
    {
        public string Day { get; set; } = "";
        public List<string> Pictures { get; set; } = new();
    }

    readonly IShop _shop;
    readonly string _file;
    readonly Func<DateOnly> _today;
    Note _note;
    bool _bought;

    public DailyLimit(IShop shop, string file, Func<DateOnly>? today = null)
    {
        _shop = shop;
        _file = file;
        _today = today ?? (() => DateOnly.FromDateTime(DateTime.Now));
        _note = Read();
        _shop.Changed += () => _ = Ask();
    }

    /// <summary>The shop has said that the user has not paid.</summary>
    public bool Applies { get; private set; }

    /// <summary>What is left, or whether there is a limit at all. May come on any thread.</summary>
    public event Action? Changed;

    public IShop Shop => _shop;

    public async Task Ask()
    {
        bool? paid;
        try
        {
            paid = await _shop.Paid();
        }
        catch (Exception)
        {
            paid = null;   // a shop that fails is a shop that cannot tell
        }
        Applies = paid == false && !_bought;
        Changed?.Invoke();
    }

    /// <summary>Paid while Vecto is open: that counts, also if the shop's own books take a moment longer.</summary>
    public void Lift()
    {
        _bought = true;
        Applies = false;
        Changed?.Invoke();
    }

    List<string> Today()
    {
        var day = _today().ToString("yyyy-MM-dd", System.Globalization.CultureInfo.InvariantCulture);
        if (_note.Day != day) _note = new() { Day = day };
        return _note.Pictures;
    }

    public int Left => Math.Max(0, Free - Today().Count);

    /// <param name="picture">What identifies the picture, or null for one that never counts.</param>
    public bool Allows(string? picture) => !Applies || picture == null || Left > 0 || Today().Contains(picture);

    public void Count(string? picture)
    {
        if (!Applies || picture == null || Today().Contains(picture)) return;
        Today().Add(picture);
        try
        {
            Directory.CreateDirectory(Path.GetDirectoryName(_file)!);
            File.WriteAllText(_file, JsonSerializer.Serialize(_note));
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException)
        {
            // then it is remembered until Vecto is closed
        }
        Changed?.Invoke();
    }

    Note Read()
    {
        try
        {
            if (File.Exists(_file) && JsonSerializer.Deserialize<Note>(File.ReadAllText(_file)) is { Day: not null, Pictures: not null } note) return note;
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException or JsonException)
        {
            // a damaged note is an empty one
        }
        return new();
    }
}
