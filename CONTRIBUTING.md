# Contributing to Vecto

Thanks for helping. Start at [`AGENTS.md`](AGENTS.md) → [`docs/ai/START_HERE.md`](docs/ai/START_HERE.md).

- The build must stay at 0 warnings / 0 errors (`dotnet build -c Release`), and `dotnet test` must pass.
- Engine changes: check the result with `vecto trace <img> --check` and `vecto bench` before and after.
- Results must stay identical on Windows, Linux and macOS.

## License of contributions

Vecto is licensed under the [Apache License, Version 2.0](LICENSE) (see [NOTICE](NOTICE)). By
submitting a contribution, you agree that your contribution is licensed under the Apache License,
Version 2.0 (Section 5 of the license).

The Vecto name and logo are not covered by the code license: forks must use a different name and logo.
