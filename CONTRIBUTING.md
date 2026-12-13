# Contributing to Vecto

Thanks for helping. Start at [`AGENTS.md`](AGENTS.md) → [`docs/ai/START_HERE.md`](docs/ai/START_HERE.md).

- The build must stay at 0 warnings / 0 errors (`dotnet build -c Release`), and `dotnet test` must pass.
- Engine changes: check the result with `vecto trace <img> --check` and `vecto bench` before and after.
- Results must stay identical on Windows, Linux and macOS.

## License of contributions

Vecto is licensed under the [GNU Affero General Public License v3.0](LICENSE) (`AGPL-3.0-only`; see [NOTICE](NOTICE)).
Before a pull request can be merged, contributors must sign the [damt.xyz Contributor License Agreement (CLA.md)](https://github.com/damt-xyz/.github/blob/main/CLA.md). See the org-wide [CONTRIBUTING.md](https://github.com/damt-xyz/.github/blob/main/CONTRIBUTING.md) for human and AI coding agent guidelines (AI agents must never self-sign the CLA without explicit human approval).

The Vecto name and logo are not covered by the code license: forks must use a different name and logo.
