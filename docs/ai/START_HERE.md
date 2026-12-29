# START HERE — Vecto

**Read [`HANDOFF.md`](HANDOFF.md) first** (2026-12-28): it has the current state. Starting a new
agent session: [`NEXT_AGENT.md`](NEXT_AGENT.md).

**What this is:** a Windows desktop bitmap-to-vector tracer in the fashion of Vector Magic
(the Qt app in `C:\Program Files\Vector Magic`): full-color planar vectorization — every
boundary is fitted once and shared by both adjacent regions, so the output has no gaps and
no overlaps between shapes. The engine is Rust, the app and the command line are C# / .NET 8 / WPF.

**Current status:** v0.4.4 released 2026-10-15 — the last locally verified release
(GitHub; the owner reported the Store update submitted); v0.4.3 was the previous release
($7.99 one-time was the price last locally verified,
https://apps.microsoft.com/detail/9PM61P4NC8J2) and free/open-source on GitHub Releases;
product site is Store-first at https://vecto.damt.xyz/ (`site/`, deploys from
`main`). Beyond the release, `dev` carries the unreleased CAD/PDF/DXF arc (Line art mode,
centerline strokes, clean primitives, source-supported arc/attached-line recovery, PDF
in/out, DXF R12) — see CHANGELOG "Unreleased". The Rust engine, truer colours, small text, gradients and
the new app are merged into `dev`, not released, see `HANDOFF.md`. Release and Store details in `STATUS.md`.
**Current priority** (owner, 2026-12-07, see ROADMAP): (1) better small text in JPEGs — done 2026-12-27;
(2) real gradient fills — done 2026-12-27. The owner then chose to rewrite the engine in Rust (2026-12-28), with
truer colours and speed on top — done. Next: real sizes in millimetres (2026-12-29), see `HANDOFF.md`.
**CAD / line-art work is on the back burner** — do not schedule it unless the owner asks (issue #1 stays open).
The v0.4.5 must-haves in ROADMAP still apply to that release.

## Solution layout (structure beyond this → CodeGraph)
- `engine/` — the tracing engine, a Rust library without dependencies. Pipeline lives in `src/tracer.rs`.
- `Vecto.Core` — picture and drawing types, the SVG, PDF and DXF writers, the preview renderer, and
  `NativeEngine.cs`, the door to the engine. `Tracer.Trace` is what everything calls. Zero packages.
- `Vecto.Cli` — headless front-end (`vecto`), also generates procedural test images.
- `Vecto.App` — WPF UI (assembly `Vecto`), thin layer over Core.
- `Vecto.Tests` — xUnit; geometric invariants, not snapshots, through `Tracer.Trace`. Tests of single engine
  stages are Rust tests in `engine/src`.

**Fresh clone?** Run `codegraph init` once in the repo root — the CodeGraph index is a
local build artifact (gitignored by design, see the setup playbook); it rebuilds in seconds.

## Build / test / run (from WSL — always `dotnet.exe`, see GOTCHAS)
```
dotnet.exe build -c Release          # builds the Rust engine too; must be 0 warnings / 0 errors
dotnet.exe test Vecto.Tests -c Release
cargo test --release                 # in engine/; needs Rust 1.88+, see GOTCHAS if cargo is not found
./Vecto.Cli/bin/Release/net8.0/vecto.exe trace in.png -o out.svg --stats --check
./Vecto.Cli/bin/Release/net8.0/vecto.exe samples _bench    # writes test PNGs
"./Vecto.App/bin/Release/net8.0-windows/Vecto.exe" [image] # the app (or --smoke)
```

## Where to read next
- Where things stand right now (live status, store, next steps) → `STATUS.md`
- How the pipeline works, stage by stage, with parameters → `ALGORITHM_INDEX.md`
- Why it's built this way (planar graph, Rust engine, WPF, no VTracer, …) → `DECISIONS.md`
- Environment traps (WSL, Rust, stale builds, same bytes everywhere, ImageSharp license) → `GOTCHAS.md`
- What shipped when → `../../CHANGELOG.md`; what's next → `../../ROADMAP.md`

## Benchmarking against Vector Magic
`_bench/` (gitignored) holds traces of Vector Magic's own sample logos — VM's reference
output lives in `C:\Program Files\Vector Magic\Samples\Sample Output`. Current parity on
"Logo With Blending Small": identical palette (#1404ab/#ffffff), 8 paths vs 8,
96 nodes vs 96, planarity deviation 0.00%. Never commit VM's sample images.

**Brand:** name, logo vs app icon, colours and type live in `docs/brand/BRAND.md` (app icon = white V on navy #0F1F45; shared accent #0C8CE9).
