# Build from source

Requirements: Windows 10 or 11 and the free [.NET 8 SDK](https://dotnet.microsoft.com/download/dotnet/8.0).

```bash
git clone https://github.com/damt-xyz/vecto.git
cd vecto
dotnet build -c Release
dotnet test
```

After the build:

- **Desktop app:** `Vecto.App\bin\Release\net8.0-windows\Vecto.exe`. Run it directly or pin it to the taskbar.
- **Command-line tool:** `Vecto.Cli\bin\Release\net8.0\vecto.exe`. Add that folder to your `PATH` to call `vecto`
  from anywhere.

On Linux or macOS, use the ready-made `vecto` downloads from the
[latest release](https://github.com/damt-xyz/vecto/releases/latest); the desktop app is Windows-only.

## Contributing

The build must stay at 0 warnings and 0 errors, and `dotnet test` must pass. Check engine changes with
`vecto trace <img> --check` and `vecto bench` before and after; results must stay identical on Windows, Linux and
macOS. Start at [AGENTS.md](../../AGENTS.md) and [docs/ai/START_HERE.md](../ai/START_HERE.md); see also
[CONTRIBUTING.md](../../CONTRIBUTING.md). Brand rules (name, logo, app icon, colors) are in
[docs/brand/BRAND.md](../brand/BRAND.md).
