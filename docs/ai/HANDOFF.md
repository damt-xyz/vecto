# Handoff — 2026-12-07

Current state for the next person or AI agent. Newer than the status claims in `START_HERE.md` and `STATUS.md`, which are stale and due for a refresh.

## State

- `dev` at `32ba8da` before this note. `main` and releases untouched; the last release is v0.4.4.
- Merged since the CAD baseline `698096f`: licence/docs/website sync (#2), command-line output safety (#3), CAD diagnostic tool (#4).
- Gate on `32ba8da`: Release build 0 warnings / 0 errors, 429 .NET tests, 75 Python tests (one skips without local evidence files). Not run: packaging, the CAD quality matrix, performance.

## What changed for users

`vecto trace` now refuses, before writing anything, to overwrite an input or to let two results land on one file. Nothing in the app's screen or in tracing quality has changed yet.

## Decisions

- The free trial is **15 days**. How the app enforces it is not designed yet.
- Work goes through pull requests into `dev`, merged with a merge commit once CI passes. `main` and releases only on the maintainer's explicit request.

## Priorities (maintainer, 2026-12-07)

**First: the main tracer's quality.**

1. **Better small text in JPEGs** — done 2026-12-27 (`SmallText.cs`, see ALGORITHM_INDEX 5a and DECISIONS).
2. **Real gradient fills** — done 2026-12-27 (`GradientFinder.cs`, see ALGORITHM_INDEX 2c and DECISIONS). The store
   listing, website and README still say gradients become bands: update them with the release that ships this.

**CAD / line-art work is on the back burner.** It has taken a lot of resources for a long time without a clear
result for users. Do not start the arc-end trim, the CAD drawing corpus, vector-PDF import or further CAD tooling
unless the maintainer asks. What is already on `dev` stays.

Measure tracing changes on real JPEG inputs before and after, and show the pictures side by side.

## Other work (after the two above, or when the maintainer asks)

- Small docs refresh: `STATUS.md` and the command-line guide (new error messages).
- v0.4.5 must-haves: first-run onboarding, and one running window that receives files.
- App export consistency. Suspected from the code, not reproduced: exporting while a new image is tracing may save
  the previous drawing under the new name.
- Trial enforcement (15 days) for the Store build.
- Before a release: input size limits, and the move to .NET 10 (.NET 8 is out of support since November 2026).

Open question for the maintainer: when the next release happens, do the CAD, PDF and DXF features already on `dev`
ship (marked experimental) or stay hidden?

## Evidence limits

The CAD figures (25/27 lines present, 15/27 strict two-anchor, 1/1 circle, 3/3 arcs) come from **one** computer-generated reference. They are not a success rate.

## Known issues from review (not filed yet)

- `vecto render x.svg -o x.svg` and `vecto bench` can overwrite their own input.
- A `--seg-png` clash with an auto-named output suggests renaming an input instead of choosing another `--seg-png` name.
- A folder holding only case-inverted names (`a.png`, `A.PNG`) is refused (fails safe).
- `tools/cad_reference/diagnostics.py`: rows with no stroke count as grader disagreements; a possible Markdown formatting crash when viewport disagreement is missing; "straightness" listed for every multi-segment stroke; "best covering" may name a stroke with zero coverage.

## Traps

- Run Windows tools from WSL as `timeout 900 dotnet.exe … > log 2>&1 < /dev/null`; an agent shell once stalled on `dotnet.exe`.
- The Windows .NET runtime cannot follow Linux symlinks. To test Linux behaviour (symlinks, case-sensitive folders), publish with `-r linux-x64 --self-contained true` and run the binary natively, keeping the whole output folder (it carries the native PDF library).
- See `GOTCHAS.md` for build, licensing and push notes.
