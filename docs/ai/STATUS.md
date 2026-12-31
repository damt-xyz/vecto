> **History.** The current state is in [HANDOFF.md](HANDOFF.md).

# STATUS — Vecto (release, Store and CAD facts; snapshot 2026-11-04, engine and CAD notes updated 2026-12-28)

Release, Store and packaging facts, and the CAD measurements. The current state of the code is in
[`HANDOFF.md`](HANDOFF.md), orientation in `START_HERE.md`. Dated entries below are history unless
marked otherwise.

**Since the snapshot:** the tracing engine moved from C# to Rust (`engine/`, 2026-12-28, branch
`feat/rust-engine`). CAD work is on the back burner by the owner's decision of 2026-12-07; VEC-143
(hatch recovery) was delivered to `dev` before that. The 15-day trial was replaced on 2026-12-29 by 10 free pictures a day
(see DECISIONS).

## Shipped / live
- **v0.4.4 — last locally verified release (as of 2026-11-04)**: released 2026-10-15
  (navy app icon, in-app tips, light tints kept, AGPL-3.0 relicense — see CHANGELOG).
  v0.4.3 (tracing quality round) was the previous release. GitHub Releases carry app +
  CLI + MSIX + cross-platform CLI binaries. This is a dated last-verified claim; no
  release beyond v0.4.4 was known or claimed here as of 2026-11-04, and the existence
  or non-existence of any newer release was not independently re-verified.
- **Microsoft Store listing**: https://apps.microsoft.com/detail/9PM61P4NC8J2 (Store ID
  `9PM61P4NC8J2`) — the owner reported the v0.4.4 update submitted to the Store, and
  **$7.99** one-time is the price last locally verified (v0.4.3 era). Nothing newer about
  Store price/approval is asserted here.
- Also **free and open source (AGPL-3.0-only from v0.4.4; v0.4.3 and earlier MIT)** — the same app is downloadable free from GitHub Releases, and the source builds it. The Store purchase buys convenience: one-click, auto-updating, signed install, and it supports development.
- **Product site is Store-first**, live at https://vecto.damt.xyz/ (deploys from `main` via `.github/workflows/deploy.yml`). The site is the **github.io** URL — `vecto.app` is an unrelated parking page, not this project.
- **Dev-only shipped stages (merged to `dev`, NOT released; accepted `dev` base is
  394ebf6, 2026-11-04: Codex lead gate on the merged VEC-140 attached-line tree — the
  Codex lead integrated and reviewed the Claude-authored VEC-140 implementation, with an
  independent Antigravity review of the current tree and the recorded build/tests)**:
  the whole CAD/PDF/DXF arc — Line art scan mode (Sauvola), CAD centerline strokes
  (Stage 2), clean primitives + angle rationalization (Stage 3), source-supported arc
  continuation and attached-line recovery (VEC-134/140), huge-sheet scaling, PDF input
  (CLI + app), PDF export, and DXF R12 export. Lead-verified gate on this tree: Windows
  Release build 0 warnings / 0 errors, 379/379 .NET tests, 52/52 Python `cad_reference`
  checks, CodeGraph synced. See CHANGELOG "Unreleased" and
  `docs/ai/reviews/2026-10-19-cad-pdf-handoff.md`; the VEC-140 lead assessment is
  recorded in the external Unio coordination workspace as
  `coord/reports/VEC-140-LEAD-ASSESSMENT-2026-11-04.md` — an external workspace path,
  not a repo-relative link (no sibling `coord/` directory exists inside the repo,
  so a plain `coord/reports/…` link would not resolve from `docs/ai/`).
  **All of it is unreleased.**

## Next
- **Modern CAD line/hatch gap — on the back burner since 2026-12-07 (issue #1 stays OPEN as a
  whole goal)**: the quality gate is now the controlled **vector-original CAD references** rendered
  at controlled DPI (see DECISIONS.md, 2026-11-04). Measured state on the primary clean600
  reference: **23/27 measured lines present, 14/27 clean two-anchor strokes, 1/1 exact
  circle, 3/3 analytic arcs in DXF**, with text and solid marks staying filled. These are
  measured counts on one controlled case, not a general success rate. The remaining gap:
  hatch grids and dense connected ink still trace as fill (roughly half the lines are still
  not clean two-anchor). Later work on `dev` brought the reference to 25/27 lines present and
  15/27 two-anchor (CHANGELOG "Unreleased"). VEC-140 (2026-11-04, merged
  in 52e78fe) recovered the attached line beside a continued arc on a separate fixture while
  leaving clean600 counts byte-identical. For history: the 1913 pump sheet (a non-CAD-style
  sample, not the CAD gate) measured 369 strokes vs 7,079 filled paths, 4.95% by the original
  7,448-path denominator — a 2026-10 conservatism measurement, not a current rate.
- **In-app "rate on the Store" prompt** — link `ms-windows-store://review/?productid=9PM61P4NC8J2`, shown once after a couple of successful traces (never on first launch). Highest-leverage post-launch item; not built yet.
- Engine: sub-pixel junction relaxation (see ROADMAP); Phase 4 UX (palette editor, tracing wizard).

## Owner decisions pending / in flight
- **`TraceDiagnostics.StrokeCount` in CLI `--stats` — shipped to `dev`** (VEC-57, merged in
  558a0a7, in accepted dev 5ebe747): `--stats` now displays `strokes={StrokeCount}` alongside
  chains, regions, nodes and palette size. The original diagnostic property is now displayed;
  no held or prepared state remains. Unreleased (dev-only, like the rest of the CAD arc).
- **Secure TIFF**: scope requested and delivered; the actual hardening (decode bounds,
  first-page limits, preflight, allocator caps) has **not shipped**. No claim of general
  security or no-vulnerabilities is warranted.
- **`Centerline.Enabled`** (a test-only switch) went away with the C# engine on 2026-12-28.
- **OCR / editable text recognition**: remains proposed work (see ROADMAP), not shipped —
  current CAD output keeps glyphs as filled geometry; no text-to-string feature is claimed.
- **TIFF today**: the CLI already decodes TIFF via the pinned ImageSharp 4.1.3
  (`ImageIo.Load` → `Image.Load`); any "TIFF is disabled" claim is stale. The CLI
  (ImageSharp) and the app (WPF WIC codecs) are separate decode paths; proposed CLI
  hardening does not describe the app.

## Known issues
- The **2026-10-07 build break** (five unpatched ImageSharp 3.1.x advisories via a floating version) is **resolved** (2026-10-12, VEC-01): the CLI pins ImageSharp 4.1.3 with the free community key committed at `Vecto.Cli/sixlabors.lic`; the weekly CI audit catches future advisories.
- The **v0.4.1** portable ZIP on GitHub Releases is broken: a case-insensitive filename collision shipped the CLI (`vecto.exe`) in place of the app. Fixed in **v0.4.2** (CLI now lives in `cli\`). The v0.4.1 release asset itself is unchanged.
- Engine limits (ROADMAP): junctions where 3+ regions meet still pin to the pixel lattice.
- **CAD line/hatch gap**: hatch grids and dense connected scans still trace as filled
  regions (15/27 two-anchor on the clean600 gate is the current bar to beat), the main
  remaining quality gap of the CAD arc.
- **Bench/validation trap**: `SvgReader` skips `fill="none"` stroked paths, so round trips
  through it are unreliable for stroke fidelity — use `Rasterizer.Render` directly or a
  faithful independent SVG renderer (details in ALGORITHM_INDEX.md).

## App-owned 24-hour trial enforcement (backlog need, owner-reported 2026-10-19)
*(Superseded on 2026-12-29: no trial period any more, but 10 free pictures a day, see DECISIONS.)*
The owner reports that the Store-configured one-day trial still allows use after 24 hours.
This is an owner observation, not an independently diagnosed Store-platform defect. The app
must enforce the intended trial period itself: check expiry at launch, during a session that
crosses the deadline, and on resume from sleep, while preserving legitimate paid/commercial
entitlements. A scoped design is still needed — trial start event, authoritative time
source, persisted state scope, offline policy, clock rollback/timezone changes, reinstall
and state-reset handling, and practical (not unbreakable) tamper limits. No hosted service,
deployment or account collection is assumed; nothing is implemented or released, and no
current Store policy/price/status is asserted beyond the owner report.

## Store packaging (for future updates)
- `packaging/windows/build.ps1 -Store` builds the unsigned Store MSIX (the Store signs it). Identity values live in `docs/store/SUBMISSION.md` (public — they are embedded in every published package).
- Listing copy: `docs/store/LISTING.md`. Config / requirements: `docs/store/SUBMISSION.md`.
- Reserved listing name: **"Vecto - Image to Vector"** ("Vecto - Image to SVG" is also reserved on the same product).
- The site's free-vs-paid presentation is gated by `const storeLive` in `site/src/pages/index.astro` — currently `true` (Store-first). Set `false` to revert to the free-download-first layout.

## Release mechanics (see also GOTCHAS.md + CHANGELOG.md)
- Version lives in `Directory.Build.props` — bump it there; `build.ps1` reads it. Bump `engine/Cargo.toml` (and `Cargo.lock`) to match. Run `build.ps1` from **Windows PowerShell, not WSL**. The command line for Linux and macOS needs the engine library built on that system, or passed with `-p:EnginePath=<file>`; a plain `dotnet publish Vecto.Cli -r <rid>` from Windows is no longer enough.
- A "failed" Pages deploy is often a job **cancelled while queued** for a runner (empty step list) — just re-run: `gh workflow run deploy.yml --repo danielmevit/vecto --ref main`. Verify the live flip by page content, not HTTP status.
