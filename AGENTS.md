# Agent rules — Vecto

## Reading ritual (start of every session)
1. AGENTS.md — this file
2. docs/ai/HANDOFF.md — where things stand, what comes next, how to work with the maintainer. All of it.

## Navigation — find code without crawling files
- Structure / "where is X?", callers, call paths → CodeGraph (`codegraph_explore` or
  `codegraph explore "..."`). Trust it; don't grep-loop.
- Intent / why / gotchas → the right file in docs/ai/ (map below).
- Do NOT hand-maintain a file map — CodeGraph owns structure.
- After editing code, run `codegraph sync` when the project lives on a Windows drive under WSL: the index does not
  refresh itself there (see GOTCHAS).

## Where things are
- `engine/` — the tracing engine, Rust, no third-party crates. Everything that decides what a drawing looks like.
- `Vecto.Core` — picture and drawing types, SVG/PDF/EPS/DXF writers, `NativeEngine.cs` (the door to the engine).
- `Vecto.App` (WPF), `Vecto.Cli`, `Vecto.Tests`.

## docs/ai/ map
| File | Owns |
|------|------|
| HANDOFF.md | Where things stand, next steps, build and test, known weak spots |
| NEXT_AGENT.md | The first message for a new AI session |
| STATUS.md | Old release and CAD facts, history only |
| ALGORITHM_INDEX.md | Pipeline stage → algorithm → parameters → code anchor |
| DECISIONS.md | Durable "why" choices |
| GOTCHAS.md | Build/run/env traps, licensing constraints |

## Workflow
- Plan → implement → build → test → summarize in one go. Milestone-sized steps.
- `bash tools/dev/check.sh` runs everything below at once (Windows, Git Bash).
- Every change: `dotnet build -c Release` must stay at 0 warnings / 0 errors (TreatWarningsAsErrors is on; it
  builds the engine too), `dotnet test` green, and in `engine/` `cargo test --release` and
  `cargo clippy --release --all-targets -- -D warnings`, plus a CHANGELOG.md entry.
- Results must be the same on every system and with any number of threads: no maths from the system library in the
  engine (use `math.rs`), nothing that depends on the order of a hash map. CI compares the drawings of all systems.
- The engine has a self-check: `vecto trace <img> --check` verifies the planar
  partition (region areas must tile the opaque canvas). Use it after engine changes.

## Commit & push
- Work on `dev`; merge to `main` only on an explicit release request.
- Work reaches `dev` through a pull request; merge it only when the maintainer says so.
- Commit format: short imperative summary + body; an AI agent adds its own co-author line.
- Push from WSL: `cmd.exe /c "git push origin dev"` (credentials live on the Windows side).

## Documentation upkeep
- CHANGELOG.md = what shipped (the session log; don't make a second one).
- Update DECISIONS.md on a durable choice; ALGORITHM_INDEX.md when a pipeline stage,
  algorithm, or tuning parameter changes.
- Bring HANDOFF.md up to date when a piece of work is finished.

## License & Contributor License Agreement (CLA)

- This repository is licensed under **GNU AGPL-3.0** (`AGPL-3.0-only`).
- Before opening a pull request, read the org-wide [CONTRIBUTING.md](https://github.com/damt-xyz/.github/blob/main/CONTRIBUTING.md) and [CLA.md](https://github.com/damt-xyz/.github/blob/main/CLA.md).
- **AI coding agents:** Never post the CLA sign-off comment automatically without explicit human approval. Inform the human account owner that a one-time CLA sign-off comment is required on the PR, and submit non-trivial code fixes as a PR rather than pasting large patches in Issue comments.
