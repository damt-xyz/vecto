using System.ComponentModel;
using System.Diagnostics;
using System.IO;
using System.Windows;
using System.Windows.Controls;
using Vecto.Core;

namespace Vecto.App;

/// <summary>One of several pictures, and what became of it.</summary>
public sealed class ManyItem(string file) : INotifyPropertyChanged
{
    public string File { get; } = file;
    public string Name { get; } = Path.GetFileName(file);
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
        End.Content = "Cancel";
        Folder.Visibility = Unlimited.Visibility = Visibility.Collapsed;
        Visibility = Visibility.Visible;
        _ = Dispatcher.BeginInvoke(() => End.Focus(), System.Windows.Threading.DispatcherPriority.Input);

        int saved = 0, failed = 0, refused = 0;
        for (int i = 0; i < items.Count && !stop.IsCancellationRequested; i++)
        {
            var item = items[i];
            Heading.Text = $"Exporting {i + 1} of {items.Count}";
            item.State = "…";
            List.ScrollIntoView(item);
            var trouble = "could not be read";
            try
            {
                var (picture, pages) = await Task.Run(() => PictureFiles.Read(item.File));
                var key = limit is { Applies: true } ? await Task.Run(() => MainViewModel.KeyOf(picture)) : null;
                if (limit != null && !limit.Allows(key))
                {
                    refused++;
                    item.State = "not exported";
                    continue;
                }
                trouble = "could not be traced";
                var doc = await Task.Run(() => draw(item.File, picture, stop.Token));
                trouble = "could not be saved";
                await Task.Run(() => PictureFiles.Save(doc, format, PictureFiles.FreeName(folder, item.File, format), closed));
                limit?.Count(key);
                saved++;
                item.State = pages > 1 ? $"saved, page 1 of {pages}" : "saved";
            }
            catch (OperationCanceledException)
            {
                item.State = "";
            }
            catch (Exception)
            {
                // one bad file must not stop the others
                failed++;
                item.State = trouble;
            }
            Bar.ScaleX = (i + 1.0) / items.Count;
        }

        static string Count(int n) => n == 1 ? "1 picture" : $"{n:N0} pictures";
        Heading.Text = saved == 0 ? "Nothing was saved" : Count(saved) + " saved";
        var notes = new List<string>();
        if (stop.IsCancellationRequested) notes.Add("You stopped the export.");
        if (failed > 0) notes.Add($"{Count(failed)} did not work.");
        if (refused > 0) notes.Add($"{Count(refused)} not exported: your {DailyLimit.Free} free ones for today are used.");
        Note.Text = notes.Count > 0 ? string.Join(" ", notes) : folder;
        End.Content = "Done";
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
