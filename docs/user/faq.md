# FAQ

## What does it cost?

With the Microsoft Store version you can export 3 different pictures a day for free, for as long as you like. Tracing,
looking and trying settings are never limited, and exporting a picture again on the same day does not count. If you need
more, there are two ways to unlimited exports: a monthly subscription, or buying Vecto once. There are no ads. The Store
version is signed, updates itself and supports development.

The GitHub downloads and source builds have no limit. They are free and open source under AGPL-3.0.

## I bought Vecto before there was a limit. Do I have to pay again?

No. Whoever has bought Vecto has the unlimited version. If Vecto still counts your pictures, open the Microsoft Store with
the account you bought it with, then choose **Get unlimited → Already bought?** in Vecto.

## How do I cancel the subscription?

On [account.microsoft.com/services](https://account.microsoft.com/services), at any time. Unlimited exports stay until the
end of the month you have paid for; after that it is 3 pictures a day again. If you buy Vecto once while you have a
subscription, cancel the subscription yourself: the Store does not do that for you.

## Is my artwork uploaded anywhere?

Never. Tracing runs entirely on your PC and works with no internet connection. The GitHub version has no network code at
all. The Microsoft Store version asks Windows whether you have bought it, and for the prices when you want to see them; your
pictures have no part in that.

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
