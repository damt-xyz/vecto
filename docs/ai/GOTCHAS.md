# Gotchas — Vecto

## Environment (WSL working on /mnt/d)
- **Always build with `dotnet.exe`** (Windows .NET SDK via WSL interop), never the Linux
  `dotnet` — the WPF project (`net8.0-windows`) won't build on the Linux SDK. The Windows
  dotnet can't parse `/mnt/d/...` arguments, so run it from inside the repo with relative
  paths (`cd` first).
- **CodeGraph does not auto-sync here** — run `codegraph sync` after edits (live
  file-watching is unreliable on `/mnt` drives).
- **Push via `cmd.exe /c "git push origin dev"`** — git credentials live on the Windows side.
- `git config core.filemode false` is set — don't "fix" phantom mode diffs.

## Rust engine (`engine/`)
- **Building needs Rust 1.88 or newer.** `dotnet build` runs cargo through `Vecto.Core.csproj`. On Windows cargo also
  needs the Visual Studio C++ build tools (`link.exe`).
- **cargo may be installed but not on PATH** (it is on the maintainer's PC). The project file looks in `CARGO_HOME` and
  `~/.cargo/bin`; in a shell call `~/.cargo/bin/cargo` yourself or add that folder.
- **A failed build leaves the old programs in place.** `dotnet test --no-build` then tests the previous build and says
  "Passed". Always chain: test only when the build succeeded.
- **The native library must lie next to the program.** One per platform: `vecto_engine.dll`, `libvecto_engine.so`,
  `libvecto_engine.dylib`. Each is built on its own platform, or passed with `-p:EnginePath=<file>`. Publishing for
  another platform without it packs the library of the computer you are on, and the program cannot start tracing.
- **Changing what crosses the border** (`RawOptions` or `encode` in `ffi.rs`, `Options` or `Read` in `NativeEngine.cs`)
  means changing both sides and raising `FORMAT` / `Format`.
- **Same bytes on every platform and machine.** Rules that keep it so:
  - only `+ - * /` and `sqrt` on floats; roots and trigonometry come from `math.rs`, never `f64::sin`, `cbrt`, `powf`
    or `mul_add`, which differ by a last bit between systems;
  - parallel work goes through `par.rs`, which returns results in order; sums of floats are formed in blocks of a fixed
    size, never per thread;
  - never let the order of a `HashMap` or `HashSet` reach the output; break ties explicitly.
- **`netsort::sort_by` is not a normal sort on purpose.** It repeats the unstable sort of .NET, because in three places
  of the line-art code ties decide what comes out. Use Rust's own sort for new code, with a full tie-break. Replacing
  the old calls changes drawings, so measure it as an engine change.
- `number.rs` rounds like .NET does (15 digits first, then half away from zero, `-0.00` included). The SVG writers in
  C# and Rust must stay byte-identical.

## Licensing / dependencies
- **SixLabors.ImageSharp is pinned to exactly 4.1.3** in Vecto.Cli.csproj — no floating
  wildcard (a floating `3.1.*` is how five advisories landed with no commit). ImageSharp 4
  validates a licence at build time: a free, assembly-scoped **community key** for the
  assembly `vecto` is committed at `Vecto.Cli/sixlabors.lic` (Six Labors allows committing
  an assembly-scoped community key to a public repository). **Release builds fail without
  a valid key; Debug builds only warn.**
- The key **expires 2028-01-10** — renew in the final 90 days (from ~2027-10-12) at
  https://licensing.sixlabors.com with the same email and the exact assembly name `vecto`.
  Renaming the CLI's `AssemblyName` requires a new key. Exactly one `sixlabors.lic` may
  live in the repo ("Multiple Six Labors license files found" is a build error).
- Redistributed CLI binaries must carry ImageSharp's licence text —
  `THIRD-PARTY-NOTICES.md` at the repo root (Six Labors Split License, Apache-2.0 terms
  for open-source use). The weekly CI run (`.github/workflows/ci.yml`, NuGet audit ON)
  catches future advisories.
- Vector Magic's sample images (`C:\Program Files\Vector Magic\Samples`) are licensed
  sample content: fine for local benchmarking in `_bench/` (gitignored), **never commit them**.

## Engine
- `TreatWarningsAsErrors` is on solution-wide — new warnings break the build by design.
- SVG/CLI numeric output must go through InvariantCulture; the de-DE test will catch
  violations, but remember it for any new writer/exporter.
- Corners are found on the optimal polygon of the pixel staircase (45°) and must hold on the
  refined geometry (55°); see `corner.rs` and ALGORITHM_INDEX.md. The old 68° rule belonged to
  a detector that no longer exists.
- `min_region_area` is in absolute pixels, tuned for logo-sized inputs (≤ ~2000px). Very
  large photos may need it scaled with resolution (tuning backlog).

## App
- `Vecto.exe --smoke` is a headless self-test (traces a generated image, writes
  `%TEMP%\vecto-smoke.svg`, checks the WPF rendering, that an export always belongs to the
  open image and that a late PDF does not replace a newer picture, exit 0/11) — WinExe has no console, so check the exit code. Failures are
  explained in `%TEMP%\vecto-smoke-error.log`. CI runs it.
- Crashes log to `%TEMP%\vecto-crash.log`.
