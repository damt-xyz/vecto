# Install and uninstall

The Vecto desktop app runs on Windows 10 or 11, 64-bit. The `vecto` command-line tool runs on Windows, Linux and
macOS.

## Microsoft Store

Get Vecto from the [Microsoft Store](https://apps.microsoft.com/detail/9PM61P4NC8J2). The Store version is signed and
updates itself, and buying it supports development. Choose **Free trial** on its page: it has every feature, does not run
out, and exports 10 different pictures a day. Unlimited exports are a monthly subscription or a one-time purchase, both
under **Get unlimited** in the app. See the [FAQ](faq.md#what-does-it-cost).

## GitHub downloads

The [latest release](https://github.com/damt-xyz/vecto/releases/latest) has free downloads:

| File | What it is |
|---|---|
| `Vecto-<version>.exe` | The Windows app as one self-contained file. Download and run; no .NET and no installer needed. |
| `Vecto-<version>-win-x64.zip` | The Windows app plus the `vecto` command-line tool. Unzip anywhere; add the folder to `PATH` to use `vecto` from any terminal. |
| `vecto-<version>-linux-x64` | The command-line tool for Linux. |
| `vecto-<version>-osx-arm64` | The command-line tool for macOS on Apple silicon. |
| `vecto-<version>-osx-x64` | The command-line tool for macOS on Intel. |

On Linux and macOS, make the file executable after download: `chmod +x vecto-<version>-linux-x64`. The desktop app
itself is Windows-only; a cross-platform app is planned.

SHA-256 checksums are listed in each release. The GitHub downloads are not code-signed, so Windows SmartScreen may
warn on the first run: choose **More info → Run anyway**.

## First run

Open, drag in or paste (Ctrl + V) an image and Vecto traces it straight away. See [Using the app](using-vecto.md).

## Where your settings live

Vecto remembers the last palette, style and detail plus the window size in `%APPDATA%\Vecto\settings.json`. A
missing or damaged file falls back to the defaults.

Portable mode: if a file named `portable.txt` sits next to `Vecto.exe`, the settings are kept in `settings.json` next
to the exe instead. The zip download ships with this file.

## Uninstall

- **Microsoft Store version:** uninstall it from Windows Settings → Apps.
- **GitHub downloads:** delete the file or folder, plus `%APPDATA%\Vecto` if you also want to remove your settings.

To build Vecto yourself, see [Build from source](../development/build-from-source.md).
