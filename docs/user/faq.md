# FAQ

## What does it cost?

The Microsoft Store version is a one-time purchase after a 15-day free trial, with no subscription and no ads. It is
signed, updates itself and supports development. The GitHub downloads and source builds are free and open source
under Apache-2.0.

## Is my artwork uploaded anywhere?

Never. Vecto has no account and no network code. Tracing runs entirely on your PC and works with no internet
connection.

## Is it safe to install?

Yes. The Store version comes from the Microsoft Store, which checks every app before it is listed. The GitHub
downloads list SHA-256 checksums in each release.

## How is it different from Inkscape, potrace or Illustrator's Image Trace?

Potrace-style tracers turn each color into its own stacked layer, which leaves hairline gaps and overlaps where colors
meet. Vecto traces the image as one connected mosaic: every border is computed once and shared by both neighbors, so
gaps cannot exist. It also recognizes straight lines and circles and writes them as exact geometry. See
[How it works](how-it-works.md).

## What can I do with an SVG?

Open or paste it in Figma, Illustrator, Inkscape or Affinity and edit every shape. Send it to a laser cutter or
cutting plotter, put it on a website, or print it at any size without losing sharpness.

## Does it work on Linux or macOS?

The full tracing engine is available for Linux and macOS as the `vecto` command-line tool, from the
[latest release](https://github.com/damt-xyz/vecto/releases/latest). The desktop app is Windows-only; a
cross-platform app is planned.

## What is planned?

A palette editor and tracing wizard, background removal, batch mode in the app, EPS export and segmentation editing
tools. The next release adds PDF input and output, DXF export for CAD and a line-art mode with centerline strokes;
see the [command line](command-line.md) and the [roadmap](../../ROADMAP.md).

## How do I remove it?

Uninstall it from Windows Settings → Apps. See [Install and uninstall](install.md#uninstall).
