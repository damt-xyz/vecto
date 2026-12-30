using System.Windows;
using System.Windows.Controls;
using Vecto.Core;

namespace Vecto.App;

/// <summary>The steps of the tour, and everything as it was when it is over.</summary>
public partial class MainWindow
{
    sealed record Before(bool Own, int Kind, int Detail, bool AutoColors, double ColorCount, bool NoBackground, bool InsideToo, bool Trim,
        (LengthUnit, double?, bool) Size, bool? Closed, ViewMode Mode, int Format, IReadOnlyList<ColorChange> Changes, string? Picture);

    Before? _before;

    /// <summary>What the user does anywhere in the window can be what the tour is waiting for.</summary>
    void PrepareTour()
    {
        View.Pulled += () => Guide.Did("compare");
        Colors.Tried += _ => Guide.Did("colors");
        ViewModel.PropertyChanged += (_, e) =>
        {
            switch (e.PropertyName)
            {
                case nameof(MainViewModel.HasResult) when ViewModel.HasResult: Guide.Did("pick"); break;
                case nameof(MainViewModel.StyleIndex) or nameof(MainViewModel.DetailIndex): Guide.Did("kind"); break;
                case nameof(MainViewModel.NoBackground): Guide.Did("ground"); break;
                case nameof(MainViewModel.UnitIndex): Guide.Did("size"); break;
            }
        };
        ViewModel.SizeTyped += () => Guide.Did("size");
        foreach (RadioButton mode in Modes.Children) mode.Checked += (_, _) => Guide.Did("views");
        foreach (RadioButton format in Formats.Children) format.Checked += (_, _) => Guide.Did("export");
        Colors.Opened += (_, _) => Guide.Follow();
        Colors.Closed += (_, _) => Guide.Follow();
        Guide.Ended += EndTour;
    }

    internal void Press(Panel bar, int button) => ((RadioButton)bar.Children[button]).IsChecked = true;
    static int Pressed(Panel bar) => bar.Children.Cast<RadioButton>().ToList().FindIndex(b => b.IsChecked == true);

    /// <summary>For the self-test: another colour for the first one of the drawing, as from the colour panel.</summary>
    internal void TryColor() => Colors.Try(ViewModel.Swatches[0].Average, new Rgba32(200, 30, 90, 255));

    internal void StartTour()
    {
        bool own = ViewModel.HasImage && !ViewModel.IsExample;
        if (!own) ViewModel.Unload();
        _before = new(own, ViewModel.StyleIndex, ViewModel.DetailIndex, ViewModel.AutoColors, ViewModel.ColorCount, ViewModel.NoBackground, ViewModel.InsideToo, ViewModel.Trim,
            ViewModel.Size, ViewModel.ClosedChoice, View.Mode, Pressed(Formats), ViewModel.Changes, ViewModel.Picture);
        Guide.Open(
        [
            new("pick", Tries) { When = () => !own, Enter = () => { if (ViewModel.IsExample) ViewModel.Unload(); }, Skip = () => ViewModel.LoadExample("logo"), Moves = true },
            new("compare", View)
            {
                Enter = () =>
                {
                    Press(Modes, (int)ViewMode.Compare);
                    View.Fit();
                    View.Sway(forever: false);
                },
            },
            new("views", ModesPart) { Also = View, Enter = () => Press(Modes, (int)ViewMode.Compare), Skip = () => Press(Modes, (int)ViewMode.Outlines) },
            new("kind", KindPart) { Also = View, Enter = () => Press(Modes, (int)ViewMode.Compare) },
            new("colors", ColorsPart) { Also = View, Aside = () => Colors.IsOpen },
            new("ground", GroundPart) { Also = View, When = () => ViewModel.HasBackground || !ViewModel.HasResult },
            new("size", SizePart) { Also = View },
            new("export", ExportPart) { Also = View },
            new("done", Openers) { Last = true },
        ]);
    }

    /// <summary>What was tried on the way must not stay: the next picture is the user's own.</summary>
    void EndTour(bool finished)
    {
        if (_before is not { } b) return;
        _before = null;
        View.Sway(forever: false, stop: true);
        bool example = ViewModel.IsExample;
        // another picture than before: its colours are its own
        if (b.Own && ViewModel.Picture == b.Picture) ViewModel.Changes = b.Changes;
        else if (example) ViewModel.OriginalColors();
        (ViewModel.StyleIndex, ViewModel.DetailIndex) = (b.Kind, b.Detail);
        (ViewModel.AutoColors, ViewModel.ColorCount) = (b.AutoColors, b.ColorCount);
        (ViewModel.NoBackground, ViewModel.InsideToo, ViewModel.Trim) = (b.NoBackground, b.InsideToo, b.Trim);
        ViewModel.Size = b.Size;
        ViewModel.ClosedChoice = b.Closed;
        Press(Formats, b.Format);
        Press(Modes, (int)b.Mode);
        if (finished && example) ViewModel.Unload();
        if (finished) OnOpen(this, new RoutedEventArgs());
    }
}
