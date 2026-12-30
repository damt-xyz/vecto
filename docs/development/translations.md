# Languages of the app

The texts are in `Vecto.App/Texts/<language>.json`, one file for each language. English is the source.

## Improve a text

Change it in the file of your language and open a pull request. That is all. Good to know:

- Write as you would say it to a friend: short, everyday words, no slogans. The English texts follow the same rule.
- `{0}`, `{1}` are filled in by the app and have to stay. `{ctrl}` becomes the name of the Ctrl key.
- `|` separates the forms of a number: `{0} shape|{0} shapes`. How many forms a language has is in `Words.Form`.
- A text on a button has to fit. The self-test says so when it does not (below).

## Change or add a text

1. Change it in `en.json`, then in every other file.
2. In XAML it is `{DynamicResource T.key}`, in code `T("key")`.
3. `dotnet test Vecto.Tests --filter TextsTests` finds what is missing, left over or cannot be filled in.

## Add a language

1. Copy `en.json` without the three keys that end in `.tip` and only name keys (see `TextsTests.Everywhere`), and translate it.
2. Add it to `Words.All`, its number forms to `Words.Form` and `TextsTests.Forms`, and the language to `AppxManifest.xml`.
3. Look at it:

   ```powershell
   $env:VECTO_LANGUAGES = "de,ar"        # only these
   $env:VECTO_PICTURES = "C:\some\folder"  # a picture of every step of the tour
   Vecto.exe --smoke
   ```

`Vecto.exe --smoke` without these walks through the whole window in every language, in the usual and in the smallest size, and
fails when a text is cut off.
