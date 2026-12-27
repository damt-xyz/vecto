# START HERE — Vecto

**Read [`HANDOFF.md`](HANDOFF.md) first** (2026-12-07): it is newer than the status below. Starting a new
agent session: [`NEXT_AGENT.md`](NEXT_AGENT.md).

**What this is:** a Windows desktop bitmap-to-vector tracer in the fashion of Vector Magic
(the Qt app in `C:\Program Files\Vector Magic`): full-color planar vectorization — every
boundary is fitted once and shared by both adjacent regions, so the output has no gaps and
no overlaps between shapes. C# / .NET 8 / WPF.

**Current status:** v0.4.4 released 2026-10-15 — the last locally verified release
(GitHub; the owner reported the Store update submitted); v0.4.3 was the previous release
($7.99 one-time was the price last locally verified,
https://apps.microsoft.com/detail/9PM61P4NC8J2) and free/open-source on GitHub Releases;
product site is Store-first at https://vecto.damt.xyz/ (`site/`, deploys from
`main`). Beyond the release, `dev` carries the unreleased CAD/PDF/DXF arc (Line art mode,
centerline strokes, clean primitives, source-supported arc/attached-line recovery, PDF
in/out, DXF R12) — see CHANGELOG "Unreleased". The accepted `dev` checkpoint is 394ebf6
(2026-11-04): Windows Release 0 warnings / 0 errors, 379/379 .NET + 52/52 Python CAD
reference checks. Full snapshot in `STATUS.md`.
**Current priority** (owner, 2026-12-07, see ROADMAP): (1) better small text in JPEGs — done 2026-12-27,
see `SmallText` in ALGORITHM_INDEX; (2) real gradient fills — done 2026-12-27, see `GradientFinder` there.
**CAD / line-art work is on the back burner** — do not schedule it unless the owner asks (issue #1 stays open).
The v0.4.5 must-haves in ROADMAP still apply to that release.

## Solution layout (structure beyond this → CodeGraph)
- `Vecto.Core` — the engine, zero dependencies. Pipeline lives in `Tracer.Trace`.
- `Vecto.Cli` — headless front-end (`vecto`), also generates procedural test images.
- `Vecto.App` — WPF UI (assembly `Vecto`), thin layer over Core.
- `Vecto.Tests` — xUnit; geometric invariants, not snapshots.

**Fresh clone?** Run `codegraph init` once in the repo root — the CodeGraph index is a
local build artifact (gitignored by design, see the setup playbook); it rebuilds in seconds.

## Build / test / run (from WSL — always `dotnet.exe`, see GOTCHAS)
```
dotnet.exe build -c Release          # must be 0 warnings / 0 errors
dotnet.exe test Vecto.Tests -c Release
./Vecto.Cli/bin/Release/net8.0/vecto.exe trace in.png -o out.svg --stats --check
./Vecto.Cli/bin/Release/net8.0/vecto.exe samples _bench    # writes test PNGs
"./Vecto.App/bin/Release/net8.0-windows/Vecto.exe" [image] # the app (or --smoke)
```

## Where to read next
- Where things stand right now (live status, store, next steps) → `STATUS.md`
- How the pipeline works, stage by stage, with parameters → `ALGORITHM_INDEX.md`
- Why it's built this way (planar graph, WPF, no VTracer, …) → `DECISIONS.md`
- Environment traps (WSL, ImageSharp license, culture) → `GOTCHAS.md`
- What shipped when → `../../CHANGELOG.md`; what's next → `../../ROADMAP.md`

## Benchmarking against Vector Magic
`_bench/` (gitignored) holds traces of Vector Magic's own sample logos — VM's reference
output lives in `C:\Program Files\Vector Magic\Samples\Sample Output`. Current parity on
"Logo With Blending Small": identical palette (#1404ab/#ffffff), 8 paths vs 8,
96 nodes vs 96, planarity deviation 0.00%. Never commit VM's sample images.

**Brand:** name, logo vs app icon, colours and type live in `docs/brand/BRAND.md` (app icon = white V on navy #0F1F45; shared accent #0C8CE9).
