using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;
using System.Windows.Input;
using System.Windows.Markup;

namespace Vecto.App;

/// <summary>The languages Vecto speaks. A click changes the whole window at once.</summary>
public partial class LanguagePanel : Popup
{
    public event Action<string>? Chosen;

    bool _opening;

    public LanguagePanel()
    {
        InitializeComponent();
        foreach (var language in Words.All)
        {
            var name = new RadioButton
            {
                Content = language.Name, Tag = language.Tag, GroupName = "Language", MinWidth = 118, Margin = new Thickness(1),
                HorizontalContentAlignment = HorizontalAlignment.Left, Language = XmlLanguage.GetLanguage(language.Tag == "zh" ? "zh-Hans" : language.Tag),
            };
            name.SetResourceReference(StyleProperty, "ListPart");
            AutomationProperties.SetName(name, language.Name);
            // not Click: a screen reader chooses without one
            name.Checked += (_, _) =>
            {
                if (_opening) return;
                IsOpen = false;
                Chosen?.Invoke(language.Tag);
            };
            Names.Children.Add(name);
        }
    }

    public void Open(UIElement at, PlacementMode where)
    {
        PlacementTarget = at;
        Placement = where;
        // under a button at the right end of the window, it ends where the button ends
        HorizontalOffset = where == PlacementMode.Bottom && !Words.Current.RightToLeft ? -345 : 0;
        var current = Names.Children.OfType<RadioButton>().First(b => (string)b.Tag == Words.Current.Tag);
        _opening = true;
        current.IsChecked = true;
        _opening = false;
        IsOpen = true;
        Dispatcher.BeginInvoke(() => current.Focus(), System.Windows.Threading.DispatcherPriority.Input);
    }

    void OnKey(object sender, KeyEventArgs e)
    {
        if (e.Key != Key.Escape) return;
        IsOpen = false;
        e.Handled = true;
    }
}
