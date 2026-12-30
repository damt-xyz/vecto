# Microsoft Store submission — every field, with the exact value

Paste-ready. Every technical number below is read from `AppxManifest.xml` and the built
package, not guessed. Listing *text* (description, search terms) is in `LISTING.md`; this
file is the **Properties / requirements / configuration** side.

The short version of "what does it need to run": **a 64-bit Windows 10/11 desktop and about
300 MB of disk. Nothing else.** It is a self-contained package — no .NET to install, no
runtime, no internet, no configuration. That is the honest answer, and it is also a selling
point.

---

## 0. One-time: the developer account (first publish only)
| Step | Value |
|------|-------|
| Where | https://partner.microsoft.com/dashboard → register |
| Account type | **Individual** (company adds verification steps you don't need) |
| Fee | one-time **~19 USD** (no yearly renewal) |
| Then | Apps and games → New product → reserve the name **Vecto - Image to Vector** |

Plain "Vecto" is unavailable (checked 2026-07-20) — usually that means another developer
reserved it without shipping; such reservations lapse after three months, so it is worth
re-checking later. The descriptor is **"Image to Vector"** rather than "Image to SVG"
because it stays accurate if EPS/PDF/DXF export is added later, and renaming a live
listing costs a fresh reservation plus a new submission.

Reserve **Vecto - Image to SVG** as a second name too if it is free: Partner Center allows
several names per product and you pick one at publish time, so holding both costs nothing
and keeps the more search-friendly wording available.

Only `<Properties><DisplayName>` has to match the reservation. The Start-menu tile
(`uap:VisualElements DisplayName`) stays the short **Vecto** — verify with the Windows App
Certification Kit before submitting, as Microsoft does not document whether the two are
allowed to differ; if it objects, set both to the reserved name.

## 1. Product reservation
| Field | Value |
|-------|-------|
| Product type | **MSIX or PWA app** (so the Store signs it — not "EXE or MSI app") |
| Name | **Vecto - Image to Vector** |

## 2. Properties page
| Field | Value |
|-------|-------|
| Category | **Photo & video** (fits better than Productivity for a design tool) |
| Subcategory | (leave blank) |
| Secondary category | (optional; leave blank) |
| Privacy policy URL | `https://vecto.damt.xyz/privacy/` |
| Website | `https://vecto.damt.xyz/` |
| Support contact info | `support@damt.xyz` (no repository addresses in the Store, as for Eqho) |

**Product declarations** (checkboxes):
- Uses the Microsoft commerce platform for purchases — **yes** (paid app with a trial, subscription add-on)
- Depends on non-Microsoft drivers or NT services — no
- Accesses, collects, or transmits personal information — **no** (the app only asks Windows for its licence and prices)
- Is a screen reader / accessibility tool — no
- Uses a Bluetooth/USB peripheral — no

> **Privacy policy note.** The app collects nothing, but the Store's certification
> routinely requires a URL for full-trust (`runFullTrust`) desktop apps regardless.
> The site already serves the one-paragraph page at `/privacy/` — nothing to do here.

## 3. Age ratings (IARC questionnaire)
Answer **No** to everything — no violence, no user-to-user content, no data collection, no
controlled-substance/gambling references. Result: **rated for everyone (3+/E)** in all regions.

## 4. Pricing and availability
| Field | Value |
|-------|-------|
| Base price | **$29.99 USD**: this is the lifetime purchase |
| Free trial | **Unlimited**: this is the free version. Not "15 days": then Windows would refuse to start Vecto after them |
| Market pricing | Set the base once; the Store auto-localizes to comparable local tiers. No per-market/PPP overrides — the free GitHub build covers anyone priced out. Review US/EU/UK/CA/AU in the conversion table before publishing. |
| Markets | **All markets** |
| Visibility | **Public** |
| Discoverability | Available in Store, discoverable |
| Release schedule | **As soon as it passes certification** |
| Device families | **Windows 10/11 Desktop** only (the package is Desktop-targeted) |

### How the free and the paid version work
The Store edition (`build.ps1 -Store`, code in `Vecto.App/Shops/Store.cs`) asks Windows for the licence:

| Licence | Vecto |
|---|---|
| app bought, at whatever price and whenever | unlimited. **Everyone who has already paid is in this group**, nothing has to be moved |
| trial, no subscription | 10 different pictures a day |
| trial and a running subscription | unlimited |
| Windows cannot tell | unlimited: nobody who has paid may be held up |

Prices are never written in the app or the docs for users; the purchase window shows what the Store says for the country.

### The monthly subscription (an add-on of the app)
Partner Center → Vecto → **Add-ons** → Create a new add-on:

| Field | Value |
|---|---|
| Product type | **Subscription** (cannot be changed later) |
| Product ID | `unlimited-monthly` (customers never see it; cannot be changed later) |
| Subscription period | **Monthly** (cannot be changed later) |
| Free trial | **No free trial** (cannot be changed later; the free version is the trial) |
| Content type | Electronic software download |
| Base price | **$3.99 USD**. The default is *Free*, and a subscription can only ever get **cheaper**, never dearer: check it twice |
| Visibility | Can be displayed in the parent product's Store listing |
| Listing title | Vecto unlimited, monthly |
| Listing description | Export as many pictures as you like. Renews every month until you cancel in your Microsoft account. |

Vecto offers every subscription that belongs to the app; the ID does not have to be entered anywhere.

### Order for the change-over
The three parts must fit together, or people see a promise that is not kept:

1. Create and publish the add-on. Nothing sells it yet, because no released Vecto knows it.
2. One app submission with the new package, the new listing text **and** the new price and trial.
3. When it is live: merge the texts to `main`, which publishes the website.

**Test before step 2 reaches everyone.** Windows has no make-believe Store, so this needs the real one: publish the package
to a *package flight* for your own accounts, and look at four cases: an account that bought Vecto (no counter), one with
the trial (counter, both offers with prices), a purchase of the subscription, and its end after cancelling. In a flight
only the package differs: the lifetime price shown is the one the app has at that moment, and a trial must be switched on.
To try the window without the Store, build with `-p:Shop=Pretend`.

Do not show a crossed-out higher price that nobody has ever paid: Store policy 10.8.7 forbids invented discounts.
When the price goes up one day, the app needs no change.

## 5. System requirements — the real numbers
In Partner Center these live under Properties → "Minimum hardware" / "Recommended hardware"
(mostly optional for desktop, but fill them — they set buyer expectations).

| Requirement | Minimum | Recommended |
|-------------|---------|-------------|
| **OS** | Windows 10 version 1809 (build **17763**) | Windows 11 |
| **Architecture** | **x64 (64-bit)** only — not x86, not ARM | x64 |
| **Processor** | Any 64-bit x86-64 CPU, 1 GHz+ | Multi-core 2 GHz+ (tracing is parallelized) |
| **Memory (RAM)** | **4 GB** | 8 GB (for 4K-photo tracing) |
| **Free disk space** | **300 MB** (installed footprint is ~215 MB, measured 2026-12-29; self-contained .NET) | 400 MB |
| **Graphics** | Any; a desktop session (no headless/server core) | — |
| **Display resolution** | **1280 × 800** (default window is 1280 × 780) | 1920 × 1080 |
| **DirectX / GPU** | Not required (tracing is pure CPU) | Not required |
| **Internet** | **Not required** for tracing; prices and purchases need it | Not required |
| **Runtime prerequisites** | **None** — .NET 8 is bundled | None |
| **Touch** | Not required (mouse + keyboard app) | — |

**Why x64 only:** it's the only architecture built and tested today. Unlike Laydown
(whose UI stack publishes no 32-bit package), nothing blocks a win-arm64 build later —
.NET 8 WPF supports it; it's one more `dotnet publish -r` when there's a reason.

## 6. What the package declares (auto-read from the manifest — for your reference)
The Store reads these from the uploaded `.msix`; you don't type them, but this is what it
will show.

| Manifest field | Value | Meaning |
|----------------|-------|---------|
| Identity Name | `VectoTeam.Vecto` → **replaced** by the Store identity you paste me | Package identity |
| Publisher | `CN=VectoTeam` → **replaced** by the Store's `CN=<GUID>` | Who signs it |
| ProcessorArchitecture | `x64` | 64-bit |
| Min OS | `10.0.17763.0` | Windows 10 1809 |
| Max tested | `10.0.26100.0` | Windows 11 24H2 |
| Capability | `runFullTrust` | Ordinary desktop app (full trust). The **only** capability — no camera, mic, location, network, files-beyond-picker, etc. |
| Languages | 25, the ones the app speaks (`TextsTests` keeps the list right) |
| File association | `.png .jpg .jpeg .webp .bmp .gif .tif .tiff` | "Open with → Vecto" from Explorer (never the default handler) |
| Entry point | `Windows.FullTrustApplication` | A packaged Win32 app |

There are **no restricted capabilities beyond `runFullTrust`**, which keeps certification
simple: the app asks for nothing sensitive.

## 7. Configuration required to run — none
There is nothing to configure. It's a self-contained MSIX:
- No .NET, Visual C++ redistributable, or any runtime to install — bundled.
- No license key, activation, or first-run setup.
- No environment variables or config files required.
- Settings the user *chooses* (language, colors/style/detail, window size) are one JSON file in the
  per-user profile (`%APPDATA%\Vecto\settings.json`); nothing system-wide, nothing that
  needs pre-provisioning.

## 8. Packages tab
Build the upload with:

```
powershell -ExecutionPolicy Bypass -File packaging\windows\build.ps1 -Store
```

(after setting the three `VECTO_STORE_*` variables below). Upload
`publish\Vecto-<version>-store.msix` — **unsigned; the Store signs it**. One package covers
x64 Windows 10 1809+ and Windows 11. On upload you'll see a **warning** (not an error):
"restricted capabilities require approval… runFullTrust". That's normal for every packaged
desktop app and does not block submission — it just needs the justification below.

## 8a. Submission Options — restricted capability justification (REQUIRED)
`runFullTrust` is a restricted capability, so the Store requires a written justification on
the **Submission Options** page. Paste this:

> Vecto is a full-trust Win32 desktop application (C# / .NET 8 / WPF, packaged as MSIX).
> It declares `runFullTrust` because that capability is required for any packaged desktop
> application to launch its native executable — it is not a UWP app. The capability is
> used solely to run the application's own bundled code: opening an image the user selects
> from local disk, tracing it into vector form on the CPU, and saving or copying the
> resulting SVG/PNG/PDF/DXF to a location the user chooses. Vecto asks Windows for its Store
> licence and prices, makes no other connections, installs no services or drivers, and
> accesses no data beyond the files the user explicitly opens and saves.

A human tester reviews this, which can add a little time to certification, but it is
routinely approved for genuine desktop tools. (You do **not** need this for sideloading —
only for the Store.)

## 9. Store listing (text + images)
Texts and pictures in 25 languages, and how to import them all at once: [LISTING.md](LISTING.md).

---

## Product identity (from Partner Center, reserved 2026-07-20)
These are public — they are embedded in every published package — so they live here rather
than being re-fetched each time. `build.ps1 -Store` reads them from the environment:

| Env var | Value |
|---------|-------|
| `VECTO_STORE_IDENTITY_NAME` | `Mevit.Vecto-ImagetoVector` |
| `VECTO_STORE_PUBLISHER` | `CN=FC84DC20-8F99-4304-B4A8-3C0DA3D25EF4` |
| `VECTO_STORE_PUBLISHER_DISPLAY` | `damt.xyz` (the Partner Center account name since November 2026) |

Reserved name: **Vecto - Image to Vector** (the identity is that string with spaces
stripped, which is how you can check the two still agree — `Properties/DisplayName` in the
manifest must match the reserved name exactly).

Store listing, once published: `https://apps.microsoft.com/detail/9PM61P4NC8J2`
· Store ID `9PM61P4NC8J2` · deep link `ms-windows-store://pdp/?productid=9PM61P4NC8J2`.
Do not put that URL in the README or on the site until the app is actually live — it 404s
until then.

Partner Center also issues an **MSA app Id**. Vecto does not use Microsoft Account sign-in,
push notifications or the Store Services SDK, so it has no use here; ignore it.

## Building the upload
From Windows PowerShell at the repo root:

```powershell
$env:VECTO_STORE_IDENTITY_NAME    = "Mevit.Vecto-ImagetoVector"
$env:VECTO_STORE_PUBLISHER        = "CN=FC84DC20-8F99-4304-B4A8-3C0DA3D25EF4"
$env:VECTO_STORE_PUBLISHER_DISPLAY = "damt.xyz"
powershell -ExecutionPolicy Bypass -File packaging\windows\build.ps1 -Store
```

Produces `publish\Vecto-<version>-store.msix` — **unsigned by design**; the Store signs it.
Upload that on the Packages tab. Optional pre-flight, from an **elevated** PowerShell
(the kit refuses to run unelevated):

```powershell
& "C:\Program Files (x86)\Windows Kits\10\App Certification Kit\appcert.exe" test `
    -appxpackagepath publish\Vecto-<version>-windows-x64.msix `
    -reportoutputpath publish\wack-report.xml
```
