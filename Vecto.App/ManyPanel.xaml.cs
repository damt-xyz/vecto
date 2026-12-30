using System.ComponentModel;
using System.Diagnostics;
using System.IO;
using System.Windows;
using System.Windows.Controls;
using Vecto.Core;
using static Vecto.App.Words;

namespace Vecto.App;

/// <summary>One of several pictures, and what became of it.</summary>
public sealed class ManyItem(string file) : INotifyPropertyChanged
{
    public string File { get; } = file;
    public string Name { get; } = PictureFiles.NameOf(file);
    string _state = "";
    public string State
    {
        get => _state;
        set { _state = value; PropertyChanged?.Invoke(this, new(nameof(State))); }
    }
    public event PropertyChangedEventHandler? PropertyChanged;
}

/// <summary>Exports several pictures one after the other, and says about each what became of it. Never writes over a file.</summary>
public partial class ManyPanel : UserControl
{
    CancellationTokenSource? _stop;
    string _folder = "";

    /// <summary>The user wants to see the way to unlimited exports.</summary>
    public event Action? UnlimitedWanted;

    public ManyPanel()
    {
        InitializeComponent();
        Visibility = Visibility.Collapsed;
    }

    public bool IsOpen => Visibility == Visibility.Visible;

    /// <param name="closed">No light lines between the shapes.</param>
    /// <param name="draw">Makes the drawing of a picture with the settings of the moment the export began.</param>
    internal async Task Run(IReadOnlyList<string> files, string folder, string format, Func<string, RasterImage, CancellationToken, VectorDocument> draw, bool closed, DailyLimit? limit)
    {
        var items = files.Select(f => new ManyItem(f)).ToList();
        _folder = folder;
        using var stop = _stop = new CancellationTokenSource();
        List.ItemsSource = items;
        Bar.ScaleX = 0;
        Note.Text = folder;
        End.Content = T("many.cancel");
        Folder.Visibility = Unlimited.Visibility = Visibility.Collapsed;
        Visibility = Visibility.Visible;
        _ = Dispatcher.BeginInvoke(() => End.Focus(), System.Windows.Threading.DispatcherPriority.Input);

        int saved = 0, failed = 0, refused = 0;
        for (int i = 0; i < items.Count && !stop.IsCancellationRequested; i++)
        {
            var item = items[i];
            Heading.Text = T("many.running", (i + 1).ToString("N0"), items.Count.ToString("N0"));
            item.State = "…";
            List.ScrollIntoView(item);
            var trouble = "many.is.unread";
            try
            {
                var picture = await Task.Run(() => PictureFiles.Read(item.File));
                var key = limit is { Applies: true } ? await Task.Run(() => MainViewModel.KeyOf(picture)) : null;
                if (limit != null && !limit.Allows(key))
                {
                    refused++;
                    item.State = T("many.is.refused");
                    continue;
                }
                trouble = "many.is.untraced";
                var doc = await Task.Run(() => draw(item.File, picture, stop.Token));
                trouble = "many.is.unsaved";
                await Task.Run(() => PictureFiles.Save(doc, format, PictureFiles.FreeName(folder, item.File, format), closed));
                limit?.Count(key);
                saved++;
                item.State = T("many.is.saved");
            }
            catch (OperationCanceledException)
            {
                item.State = "";
            }
            catch (Exception)
            {
                // one bad file must not stop the others
                failed++;
                item.State = T(trouble);
            }
            Bar.ScaleX = (i + 1.0) / items.Count;
        }

        Heading.Text = saved == 0 ? T("many.none") : Count("many.saved", saved);
        var notes = new List<string>();
        if (stop.IsCancellationRequested) notes.Add(T("many.stopped"));
        if (failed > 0) notes.Add(Count("many.failed", failed));
        if (refused > 0) notes.Add(T("many.refused", refused.ToString("N0")));
        Note.Text = notes.Count > 0 ? string.Join(" ", notes) : folder;
        End.Content = T("many.done");
        Folder.Visibility = saved > 0 ? Visibility.Visible : Visibility.Collapsed;
        Unlimited.Visibility = refused > 0 ? Visibility.Visible : Visibility.Collapsed;
        _stop = null;
    }

    /// <summary>Stops a running export after the picture it is at, or closes the finished list.</summary>
    public void OnEnd(object? sender, RoutedEventArgs? e)
    {
        if (_stop is { } running) running.Cancel();
        else Visibility = Visibility.Collapsed;
    }

    void OnFolder(object sender, RoutedEventArgs e)
    {
        try
        {
            Process.Start(new ProcessStartInfo(_folder) { UseShellExecute = true })?.Dispose();
        }
        catch (Win32Exception)
        {
            Note.Text = _folder;
        }
    }

    void OnUnlimited(object sender, RoutedEventArgs e)
    {
        Visibility = Visibility.Collapsed;
        UnlimitedWanted?.Invoke();
    }
}
