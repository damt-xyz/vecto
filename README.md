<p align="center">
  <a href="https://vecto.damt.xyz/">
    <img src="assets/Vecto_Icon_1024x1024.png" width="80" height="80" alt="Vecto app icon" />
  </a>
</p>

<h1 align="center">Vecto</h1>

<p align="center">Pixels in. Clean vectors out.</p>

<p align="center">
  <a href="https://apps.microsoft.com/detail/9PM61P4NC8J2"><strong>Microsoft Store</strong></a> ·
  <a href="https://github.com/damt-xyz/vecto/releases/latest">Download</a> ·
  <a href="https://vecto.damt.xyz/">Website</a> ·
  <a href="docs/README.md">Docs</a> ·
  <a href="CHANGELOG.md">Changelog</a>
</p>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: light)" srcset="assets/readme/hero-light.webp" />
    <img src="assets/readme/hero-dark.webp" width="100%" alt="A small pixelated PNG badge traced by Vecto into a crisp vector image, its outlines drawn shape by shape, with a magnifier showing pixels on one side and smooth vector edges on the other" />
  </picture>
</p>

Vecto traces PNG and JPG logos, icons and illustrations into clean, editable SVG. Circles come out as exact circles,
straight edges as straight lines, and there are no gaps between colors. It runs on your PC, so your artwork never
leaves it.

## What you get

- **No gaps, no overlaps.** Vecto treats the image as one connected mosaic. Every border between two colors is fitted
  once and shared by both sides, so the hairline cracks other tracers leave cannot happen.
- **Real lines, real circles.** Straight edges come out straight, and circles, dots and round caps come out as exact
  arcs, so logos keep the geometry they were drawn with.
- **Sharper than the pixels.** Vecto reads the anti-aliased edges and places each border with sub-pixel precision
  instead of snapping to the pixel grid.
- **Side by side, live.** The original and the vector sit next to each other with synced zoom and pan. Change colors,
  style or detail and Vecto traces again on the spot.
- **Fast.** A small logo traces in well under a second; a 4K photo takes a few seconds.
- **Private.** No account, nothing is uploaded. Tracing runs entirely on your PC, with no internet needed.
- **Change what you get.** One click makes the background transparent. Click any color or area to change, merge or remove
  it.
- **Many pictures at once.** Set it up with one, export the whole folder.
- **A command-line tool too.** The same engine as `vecto` for Windows, Linux and macOS, for batch jobs and pipelines.
  The same input always gives the byte-identical SVG.

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/readme/app.png" />
    <img src="assets/readme/app-light.png" width="100%" alt="The Vecto app with a sunset picture: the original on the left of a divider, the drawing on the right, and the settings beside it" />
  </picture>
</p>

## Install

The desktop app runs on Windows 10 or 11, 64-bit.

- **[Microsoft Store](https://apps.microsoft.com/detail/9PM61P4NC8J2):** signed, updates itself, and supports
  development. Free for 10 pictures a day; choose "Free trial" there, it does not run out. Unlimited is a monthly
  subscription or a one-time purchase.
- **[GitHub release](https://github.com/damt-xyz/vecto/releases/latest):** free, without a limit, and open source.

| Download | What it is |
|---|---|
| `Vecto-<version>.exe` | The Windows app as one file. Download and run, nothing to install. |
| `Vecto-<version>-win-x64.zip` | The Windows app plus the `vecto` command-line tool. |
| `vecto-<version>-linux-x64` | The command-line tool for Linux. |
| `vecto-<version>-osx-arm64` / `-osx-x64` | The command-line tool for macOS (Apple silicon / Intel). |

[Install and uninstall](docs/user/install.md) covers the first run, where settings live and how to remove Vecto.

## Best results

Vecto is made for flat-color graphics: logos, icons, badges, stickers, flags, flat illustrations, clean line drawings
and scans. Photos, soft shadows and very small text are not its strength. Use the largest, sharpest image you have;
[Best results](docs/user/best-results.md) explains why.

## Documentation

- [Install and uninstall](docs/user/install.md)
- [Using the app](docs/user/using-vecto.md)
- [Best results](docs/user/best-results.md)
- [Command line](docs/user/command-line.md)
- [How it works](docs/user/how-it-works.md)
- [FAQ](docs/user/faq.md)

[All docs](docs/README.md) has the full list, including building from source.

## Contributing

- Issues and pull requests are welcome; see [CONTRIBUTING.md](CONTRIBUTING.md).
- The tracing engine is written in Rust and lives in `engine/`; the app, the command-line tool and the PDF, EPS and DXF
  writers are C#.
- The build must stay at 0 warnings, `dotnet test` and `cargo test` must pass, and engine changes are checked with
  `vecto trace --check` and `vecto bench` before and after.
- [Build from source](docs/development/build-from-source.md) has the steps; project conventions are in
  [AGENTS.md](AGENTS.md).

## Development & AI disclosure

Vecto is designed, directed and maintained by [damt.xyz](https://damt.xyz) with extensive use of generative AI tools, from start to finish: most of the application code and tests, the documentation, packaging and build automation, the website, the store listing and other marketing materials, and ongoing maintenance.

This applies only to how Vecto is made and marketed. At runtime Vecto uses no AI model: tracing is done by Vecto's own deterministic algorithm on your computer, and nothing you trace is sent anywhere.

Throughout, a real person steers the work and decides what is released.

## License

Licensed under the [GNU Affero General Public License v3.0](LICENSE) (`AGPL-3.0-only`); see [NOTICE](NOTICE). Versions up to and including v0.4.3 were
released under the MIT License and stay MIT. The tracing engine (`engine/`) has no dependencies; the command-line
tool uses SixLabors.ImageSharp to read images (see [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md)).

Copyright © 2026 [damt.xyz](https://damt.xyz) and contributors. The license covers the code. It doesn't cover the Vecto and damt.xyz
names and logos, so forks should use their own.
