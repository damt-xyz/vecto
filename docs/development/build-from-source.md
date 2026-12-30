# Build from source

Requirements, all free:

- Windows 10 or 11
- the [.NET 8 SDK](https://dotnet.microsoft.com/download/dotnet/8.0)
- [Rust](https://rustup.rs) 1.88 or newer, for the tracing engine. On Windows the Rust installer also offers the
  Visual Studio C++ build tools if they are missing; it needs them to link.

```bash
git clone https://github.com/damt-xyz/vecto.git
cd vecto
dotnet build -c Release
dotnet test
```

`dotnet build` also builds the engine: it runs `cargo build --release` in `engine/` and puts `vecto_engine.dll` next
to each program. Nothing works without that file, so copy it along when you copy a build. The engine has its own
tests:

```bash
cd engine
cargo test --release
```

After the build:

- **Desktop app:** `Vecto.App\bin\Release\net8.0-windows\Vecto.exe`. Run it directly or pin it to the taskbar.
- **Command-line tool:** `Vecto.Cli\bin\Release\net8.0\vecto.exe`. Add that folder to your `PATH` to call `vecto`
  from anywhere.

The app comes in editions, chosen with `-p:Shop=…`:

| | |
|---|---|
| `None` (default) | the free one: no limit, no shop, no network code |
| `Store` | for the Microsoft Store: 10 pictures a day, and the way to unlimited ones. Lands in `net8.0-windows10.0.17763.0` |
| `Pretend` | the same limit and window with a made-up shop, to try it out; nothing is sold or remembered |

On Linux or macOS, use the ready-made `vecto` downloads from the
[latest release](https://github.com/damt-xyz/vecto/releases/latest); the desktop app is Windows-only.

## Other platforms

The engine is native code, so every platform needs its own library: `vecto_engine.dll` on Windows,
`libvecto_engine.so` on Linux, `libvecto_engine.dylib` on macOS. Build it on the platform it is for; there
`dotnet publish Vecto.Cli -c Release -r linux-x64` works as it is. The **Command-line builds** workflow on GitHub does
that for all platforms and offers the files as downloads.

To publish the command-line tool with a library that was built elsewhere, pass its path; cargo is not run then:

```bash
dotnet publish Vecto.Cli -c Release -r linux-x64 -p:EnginePath=/full/path/to/libvecto_engine.so
```

## Contributing

The build must stay at 0 warnings and 0 errors, and `dotnet test` and `cargo test` must pass. CI also runs `cargo clippy` and compares the drawings of all systems (`tools/ci/drawings.sh`). Check engine changes with
`vecto trace <img> --check` and `vecto bench` before and after; results must stay identical on Windows, Linux and
macOS. Start at [AGENTS.md](../../AGENTS.md) and [docs/ai/START_HERE.md](../ai/START_HERE.md); see also
[CONTRIBUTING.md](../../CONTRIBUTING.md). Brand rules (name, logo, app icon, colors) are in
[docs/brand/BRAND.md](../brand/BRAND.md).
