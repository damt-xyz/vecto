# Handoff — 2026-12-29

Current state for the next person or AI agent.

## State

- **The tracing engine is Rust now** and merged into `dev`. It lives in `engine/`; C# keeps the app, the command line, the
  picture and drawing types, the SVG/PDF/DXF writers and `NativeEngine.cs`, the door to the engine. The C# engine is deleted.
- **Merged into `dev` on 2026-12-29** with the maintainer's yes: pull requests #7 to #11 and #13 to #19. `main` and releases
  are untouched; the last release is v0.4.4.
- **Open:** only #12 `feat/web-engine` (the engine in a web page), an experiment without a decision.
- Checks on the merged state: Release build 0 warnings / 0 errors, 441 .NET tests, the app's self-test. Windows and Linux
  passed in CI for #18 and #19. The Mac checks did not all run there (GitHub had no Mac free): look at the run on `dev`.
  Not run: the CAD quality matrix, the Python CAD tools' tests.
  Not tried: the real Store (licence, prices, purchases), touch, screen readers, several monitors, Windows 10.

## What changed for users (all unreleased, see CHANGELOG)

Colours come out as they are in the picture, up to 32 of them on automatic; thin lines no longer vanish; logos with
smoothed edges get fewer shapes; large pictures trace two to three times faster than in
0.4.4, small ones about as fast (the often quoted 7.7 s for 12 megapixels was the C# engine of `feat/gradient-fills`,
not a release); small text is readable and gradients are real gradients. In the app: a new look, one window, change, join
or remove colours, transparent background, several pictures at once, phone photos upright, line drawings.
A slow PDF no longer replaces a newer picture, and `vecto render` / `vecto bench` refuse to write over their
input.

## Decisions

- **The engine moves to Rust**, chosen by the maintainer on 2026-12-28; improvements go into the Rust engine. See
  DECISIONS.
- **10 free pictures a day** in the Store version, unlimited for $3.99 a month or $29.99 once (maintainer,
  2026-12-30). Replaces the 15-day trial. Built (`DailyLimit.cs`, `Shops/`, `OfferPanel`), not yet tried with the real Store;
  the steps are in `docs/store/SUBMISSION.md` section 4. The texts on the website and in the README go live with `main`: merge
  them there only when the Store has changed.
- Work goes through pull requests into `dev`, merged with a merge commit once CI passes. `main` and releases only on the maintainer's explicit request.

- **25 languages** (maintainer, 2026-12-30: "top 15 + Balkan + Czech and Slovak"): wave 1 of the roadmap and Arabic. Bosnian Windows
  gets Croatian, traditional Chinese gets English. Texts are written by AI and not yet read by native speakers.
- **The Store page** is built like Eqho's (maintainer, 2026-12-30): texts and pictures in 25 languages, `docs/store/LISTING.md`. To be
  imported with `docs/store/fill.py`; not tried with the real Partner Center.
- **The tour runs in the real window** (maintainer, 2026-12-30: "interactive, not a static click through"). See DECISIONS.

## Next (maintainer, 2026-12-29)

"Make the app better, add features, make the engine cleaner and faster" (2026-12-30). Real sizes are done (`Sizing.cs`). The web
version waits; the maintainer chose the app first. More languages: ROADMAP v0.4.6.

## Priorities (maintainer, 2026-12-07)

**First: the main tracer's quality.**

1. **Better small text in JPEGs** — done 2026-12-27 (`smalltext.rs`, see ALGORITHM_INDEX 5a and DECISIONS).
2. **Real gradient fills** — done 2026-12-27 (`fades.rs`, see ALGORITHM_INDEX 2c and DECISIONS). The store
   listing, website and README still say gradients become bands: update them with the release that ships this.
3. **Truer colours** — done 2026-12-28 (`palette.rs`, see ALGORITHM_INDEX 3 and DECISIONS).

Known weak spots, none scheduled:

- hard pixel lines (no soft edges) keep their place, but on a slope they are thinner than they look, and waver a little;
- a gradient under film grain or dithering (about 2 levels of noise and more) is taken for a photo and comes out as bands;
- the last crumbs of memory: when a thread's stack cannot grow, the system still ends the program. Seen only within a
  few megabytes of the limit, and rarely;
- a screenshot in front of a grainy gradient gets many small shapes;
- soft shadows, cone-shaped and layered fades, gradient lettering in JPEGs come out as bands;
- text under about 12 px, tilted text and text on photos; a word can still break in strongly compressed JPEGs;
- thin light lines between shapes are closed with lines underneath (`Seams.cs`, 2026-12-30), on by default for the screen and
  off for real sizes, because cutting machines follow every line. Programs that do not know `non-scaling-stroke` can still
  show some light when the drawing is much reduced.

**Technical drawings** are wanted again (maintainer, 2026-12-29). `feat/line-drawings` finds lines, arcs, circles and
dashes in the grey picture first. Known weak spots there: ellipses and free curves become several arcs; dashed circles
stay single dashes; a thick line under about eight widths long beside a solid can stay filled; pages full of text take
3 to 5 seconds for 10 megapixels. Measure with `tools/line_drawings` and look at real scans, not only at the numbers.

Measure tracing changes on real JPEG inputs before and after, and show the pictures side by side.

## Other work (when the maintainer asks)

- v0.4.5 must-haves: first-run onboarding, and one running window that receives files.
- Test the Store edition in a package flight, then change over (`docs/store/SUBMISSION.md`).
- Release builds: run `packaging/windows/build.ps1` for Windows and the "Command-line builds" workflow for the
  command line on all systems.
- Before a release: input size limits, and the move to .NET 10 (.NET 8 is out of support since November 2026).

Open question for the maintainer: when the next release happens, do the CAD, PDF and DXF features already on `dev`
ship (marked experimental) or stay hidden?

## Evidence limits

The figures for technical drawings (99 % found, 98 % as one clean stroke) come from three drawings made by a program, each clean and with scan noise. On real scans the result was only looked at, not measured.

## Known issues from review (not filed yet)

- A folder holding only case-inverted names (`a.png`, `A.PNG`) is refused (fails safe).
- `tools/cad_reference/diagnostics.py`: rows with no stroke count as grader disagreements; a possible Markdown formatting crash when viewport disagreement is missing; "straightness" listed for every multi-segment stroke; "best covering" may name a stroke with zero coverage.

## Traps

- Run Windows tools from WSL as `timeout 900 dotnet.exe … > log 2>&1 < /dev/null`; an agent shell once stalled on `dotnet.exe`.
- The Windows .NET runtime cannot follow Linux symlinks. To test Linux behaviour (symlinks, case-sensitive folders), publish with `-r linux-x64 --self-contained true` and run the binary natively, keeping the whole output folder (it carries the native PDF library).
- To compare two versions of the engine on many pictures, use `engine/examples/parity.rs`: it runs a list of raw
  pictures and prints counts and a fingerprint per trace. The scripts and pictures used for the figures here
  (`vecto-bench`) are on the maintainer's computer, not in the repository.
- See `GOTCHAS.md` for build, Rust, licensing and push notes.
