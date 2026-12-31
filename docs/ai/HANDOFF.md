# Handoff: read this first

Written on 2026-12-31 for whoever continues, a person or an AI of any make. Everything you need to start is on this page;
links lead to details. When you finish a piece of work, bring this page up to date.

## 1. What Vecto is

A Windows app that turns a picture (PNG, JPG, PDF …) into a drawing made of shapes (SVG, PDF, EPS, DXF, large PNG). Two
neighbouring shapes always share exactly the same border, so there are no gaps. There is also a command-line tool.

| Folder | What it is |
|---|---|
| `engine/` | The tracing engine, Rust, no foreign packages. Everything that decides how a drawing looks. |
| `Vecto.Core/` | Picture and drawing types, the SVG/PDF/EPS/DXF writers, sizes, colour changes, the door to the engine (`NativeEngine.cs`). C#. |
| `Vecto.App/` | The Windows app (WPF). Texts in 25 languages in `Texts/`, the tour in `Tour.xaml` and `MainWindow.Tour.cs`, the daily limit in `DailyLimit.cs`, the shops in `Shops/`. |
| `Vecto.Cli/` | The command line, `vecto`. |
| `Vecto.Tests/` | The .NET tests. |
| `site/` | The website https://vecto.damt.xyz/. It publishes itself from the branch `main`. |
| `docs/store/` | Everything for the Microsoft Store: texts and pictures in 25 languages, every field of the form. |

## 2. Where things stand

- **Released:** v0.4.4 (2026-10-15), on GitHub and in the Microsoft Store. Users have only this one.
- **Finished, but not released:** everything in the branch `dev`. All of it is tested and merged; no pull request waits except
  #12, an experiment with Vecto in a web page. The full list is "Unreleased" in the [changelog](../../CHANGELOG.md). In short:
  a new, faster engine; true colours, gradients, fine lines and small text; a new look; 25 languages; a tour; changing and
  removing colours; transparent background; real sizes in mm; many pictures at once; technical drawings; EPS, WebP, TIFF.
- **`main`** is still the old state. That is on purpose: see the rules.

## 3. What to do next: the release

The maintainer agreed that this comes next. In this order; **you** is the AI, **maintainer** is the person who owns Vecto.

1. **Maintainer:** use the app for a while, and read the texts in the languages they speak. They were written by an AI, and no
   native speaker has read them. Corrections go into `Vecto.App/Texts/<language>.json` and `docs/store/listing/<language>.md`.
2. **You:** move from .NET 8 to .NET 10, in a pull request of its own. .NET 8 has had no security updates since November 2026.
   Places: the four `.csproj` files, `global.json`, `.github/workflows/ci.yml`, `tools/dev/check.sh`, and `net8.0` in the docs.
   The drawings must stay byte-identical (CI compares them). The .NET 10 SDK has to be installed first.
3. **You:** look at what happens with huge or broken pictures (20,000 pixels on a side, a damaged PDF, little memory). The app
   should say what is wrong in plain words and never close. Fix what does not.
4. **You:** prepare version 0.4.5: the number in `Directory.Build.props`, `engine/Cargo.toml` and `engine/Cargo.lock`; the
   changelog's "Unreleased" becomes "v0.4.5" with a date and is shortened to what users notice; new pictures of the app in
   `assets/readme/` (see "Pictures of the app" below).
5. **You:** build the packages, in Windows PowerShell: `packaging\windows\build.ps1` for the free downloads, and again with
   `-Store` for the Store. The three names it asks for are in [SUBMISSION.md](../store/SUBMISSION.md), "Product identity".
   The command line for Linux and macOS comes from the workflow "Command-line builds" on GitHub.
6. **Maintainer, with your help:** the Microsoft Store. [SUBMISSION.md, section 4](../store/SUBMISSION.md#4-pricing-and-availability)
   has every step: first the monthly subscription as an add-on, then a test with a *package flight*, then the real submission
   with new package, prices and texts together. **The buying has never been tried with the real Store.** All 25 Store pages can
   be imported at once: [LISTING.md](../store/LISTING.md). The page that is live now promises a command-line tool that the
   Store version does not have; the new texts correct that.
7. **When the Store shows the new version, and the maintainer says yes:** merge `dev` into `main` (this publishes the website),
   tag `v0.4.5`, and make the GitHub release with the files of step 5. Not earlier: the website already names the new prices.

After that, in no fixed order: the website in more languages; an answer to issue #1 (technical drawings) once the release is
out; the web version (#12), for which the maintainer has not decided anything; the weak spots in section 7.

## 4. Decisions of the maintainer

- **Price:** 10 different pictures a day free, for ever. Unlimited for $3.99 a month or $29.99 once. Looking and trying settings
  never count. Whoever bought Vecto before stays unlimited. The version on GitHub is free and has no limit.
- **The number 10 is in many places:** `DailyLimit.Free`, all guides, the website, 25 Store pages. Eight languages also change the
  words after it. `TextsTests` finds Store pages that were forgotten.
- **Languages:** the 15 big ones, the Balkan languages, Czech and Slovak. Serbian in Latin letters only; Bosnian Windows gets
  Croatian. No flags: a language is not a country. How to change or add one: [translations.md](../development/translations.md).
- **Words:** plain and true, as if for a five-year-old. A *picture* goes in, a *drawing* comes out. No GitHub addresses and no
  names of competitors in the Store.
- **Licence:** AGPL-3.0-only. The reasons for everything technical are in [DECISIONS.md](DECISIONS.md).

## 5. How to work with the maintainer

- They are not a programmer. Write short messages in plain words. Say what changed for users, not which files.
- Show things: before-and-after pictures, a program to try. Say honestly what was not tested.
- **Never without a clear yes:** merge a pull request, touch `main`, release, change the Store or the website, spend money, write
  to other people. Never sign the contributor agreement (CLA) for them.
- Everything new goes through a pull request into `dev`, merged with a merge commit when all checks are green.
- Commits are made as `damt.xyz and contributors <dev@damt.xyz>` (`git config user.email` in the clone). An AI adds a
  `Co-Authored-By:` line of its own.

## 6. Build, test, look

You need Windows, the .NET SDK, Rust 1.88+ and Git Bash. `cargo` may be installed without being found: it is in `~/.cargo/bin`.

```bash
dotnet build -c Release            # everything, the engine too; must end with 0 warnings
bash tools/dev/check.sh            # build and ALL tests; must end with "ALL GOOD" (1.5 minutes; the first time 4)
Vecto.App/bin/Release/net8.0-windows/Vecto.exe                                  # the app
Vecto.Cli/bin/Release/net8.0/vecto.exe trace picture.png -o drawing.svg --check   # the command line
```

- **To try the daily limit and the purchase window:** `dotnet run --project Vecto.App -c Release -p:Shop=Pretend`. A made-up shop,
  nothing is sold.
- **One file to hand to the maintainer:** `dotnet publish Vecto.App -c Release -r win-x64 --self-contained true
  -p:PublishSingleFile=true -p:IncludeNativeLibrariesForSelfExtract=true -p:EnableCompressionInSingleFile=true -o some/folder`
- **Pictures of the app:** set the environment variables `VECTO_LANGUAGES=en,de` and `VECTO_PICTURES=C:\some\folder`, then start
  `Vecto.exe --smoke`. It saves every step of the tour, and `en-app-light.png` and `en-app-dark.png` in double size.
- **After every change of the engine:** `python tools/dev/compare.py <old vecto.exe> <new vecto.exe> <folder> <pictures>` on at
  least thirty different pictures, JPEGs among them, and look at the pictures it makes. For line drawings also
  [`tools/line_drawings`](../../tools/line_drawings/README.md): 712 of 714 lines found is the mark to keep.

**Rules the code lives by**

- The same picture gives the same bytes on every system and with any number of threads. In the engine: only `+ - * /` and
  `sqrt`, everything else from `math.rs`; never the order of a hash map. CI compares Windows, Linux and both Macs.
- Zero warnings. No new package without a very good reason; the engine has none at all.
- A text people can see is never written into the code. It goes into `Texts/en.json` and into the 24 other languages.
- Every change gets a line in the changelog, in the words of a user.

**Traps that cost time**

- A build that failed leaves the old programs in place, and the tests then check those. Test only after a good build.
- `Vecto.exe` has no console. `--smoke` answers with its exit code (0 is good) and writes the reason to
  `%TEMP%\vecto-smoke-error.log`. Two self-tests at the same time need different `TEMP` folders.
- A Mac check on GitHub that "failed" after 20 minutes without a log never ran: there was no free Mac. `gh run rerun <run> --failed`.
- `vecto render` does not draw stroked lines. For a picture of a line drawing use `vecto trace … -o picture.png`.
- More in [GOTCHAS.md](GOTCHAS.md).

## 7. What is not known or not good yet

**Never tried:** buying in the real Store; importing the Store pages; the EPS in Illustrator; a real cutting machine; dragging a
picture out of a real browser by hand (the self-test plays the browser); touch, screen readers, several monitors, Windows 10.

**Known weak spots of the drawings:**

- soft shadows, cone-shaped fades and fades with film grain come out as bands of colour;
- text under about 12 pixels, tilted text and text on photos can lose its shape;
- lines without soft edges on a slope come out a little thin and waver;
- line drawings: ellipses become several arcs, dashed circles stay single dashes, thick short lines at a solid can stay filled,
  pages full of text take 3 to 5 seconds;
- when Windows has almost no memory left (a few megabytes), the program can still close.

## 8. Where to read more

| Question | Page |
|---|---|
| How does the engine work, step by step? | [ALGORITHM_INDEX.md](ALGORITHM_INDEX.md) |
| Why is it built this way? | [DECISIONS.md](DECISIONS.md) |
| What can go wrong when building? | [GOTCHAS.md](GOTCHAS.md) |
| What is planned? | [ROADMAP.md](../../ROADMAP.md) |
| Old release and CAD facts | [STATUS.md](STATUS.md), history only |
