# Handoff — 2026-12-29

Current state for the next person or AI agent.

## State

- **The tracing engine is Rust now.** Branch `feat/rust-engine`, not merged. It lives in `engine/`; C# keeps the app, the
  command line, the picture and drawing types, the SVG/PDF/DXF writers and `NativeEngine.cs`, the door to the engine.
  The C# engine is deleted.
- `dev` is at `f34de47`. Pull requests #7 (licence), #8 (small text), #9 (export fix) and #10 (gradients) are open;
  `feat/rust-engine` contains all four. `main` and releases untouched; the last release is v0.4.4.
- Checks on the branch: Release build 0 warnings / 0 errors, 415 .NET tests, 31 Rust tests, clippy, the app's
  self-test, and `packaging/windows/build.ps1 -SkipMsix`, which now runs every program alone from an empty folder.
  An independent review on 2026-12-28 found ten problems; all are fixed except 1 px wide diagonal lines (below).
  CI runs the tests on Windows, Linux and macOS and compares the drawings. Not run: the store package, the CAD quality
  matrix, the Python CAD tools' tests, the site build.

- **Open pull requests, in this order:** #11 `feat/rust-engine` → `dev` (contains #7-#10); on top of it, independent of
  each other: #13 `feat/cleaner-shapes` (new curve fitter, junctions, colour search), #14 `feat/one-window` (one window,
  welcome pages), `feat/line-drawings` (on #13), #12 `feat/web-engine` (the engine in a web page, experiment). All of them together were merged locally on
  2026-12-29 without conflicts, and the tests passed.

## What changed for users (all unreleased, see CHANGELOG)

Colours come out as they are in the picture, up to 32 of them on automatic; thin lines no longer vanish; logos with
smoothed edges get fewer shapes; large pictures trace two to three times faster than in
0.4.4, small ones about as fast (the often quoted 7.7 s for 12 megapixels was the C# engine of `feat/gradient-fills`,
not a release); small text and gradients from the open pull
requests. A slow PDF no longer replaces a newer picture, and `vecto render` / `vecto bench` refuse to write over their
input.

## Decisions

- **The engine moves to Rust**, chosen by the maintainer on 2026-12-28; improvements go into the Rust engine. See
  DECISIONS.
- **3 free pictures a day** in the Store version, unlimited for $3.99 a month or $29 (later $49) once (maintainer,
  2026-12-29). Replaces the 15-day trial. Built (`DailyLimit.cs`, `Shops/`, `OfferPanel`), not yet tried with the real Store;
  the steps are in `docs/store/SUBMISSION.md` section 4. The texts on the website and in the README go live with `main`: merge
  them there only when the Store has changed.
- Work goes through pull requests into `dev`, merged with a merge commit once CI passes. `main` and releases only on the maintainer's explicit request.

## Priorities (maintainer, 2026-12-07)

**First: the main tracer's quality.**

1. **Better small text in JPEGs** — done 2026-12-27 (`smalltext.rs`, see ALGORITHM_INDEX 5a and DECISIONS).
2. **Real gradient fills** — done 2026-12-27 (`fades.rs`, see ALGORITHM_INDEX 2c and DECISIONS). The store
   listing, website and README still say gradients become bands: update them with the release that ships this.
3. **Truer colours** — done 2026-12-28 (`palette.rs`, see ALGORITHM_INDEX 3 and DECISIONS).

Known weak spots, none scheduled:

- lines 1 px wide at 45 degrees disappear;
- other lines 1 px wide can lose their width: both sides are drawn in the same place, so the shape is there but paints
  nothing (in 20 of 116 pictures, together about 3,100 px);
- a gradient under film grain or dithering (about 2 levels of noise and more) is taken for a photo and comes out as bands;
- the last crumbs of memory: when a thread's stack cannot grow, the system still ends the program. Seen only within a
  few megabytes of the limit, and rarely;
- a screenshot in front of a grainy gradient gets many small shapes;
- soft shadows, cone-shaped and layered fades, gradient lettering in JPEGs come out as bands;
- text under about 12 px, tilted text and text on photos; a word can still break in strongly compressed JPEGs;
- viewers and browsers show a hair-thin light line where two shapes meet, because both edges are softened over the
  page behind them. The shapes do touch. Painting larger shapes under smaller ones would hide it, at the price of
  overlapping shapes; that is a decision for the maintainer.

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
