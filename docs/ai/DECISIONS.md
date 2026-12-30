# Decisions — Vecto

Entries before 2026-12-28 name the C# classes of the old engine. The engine is Rust now;
[`ALGORITHM_INDEX.md`](ALGORITHM_INDEX.md) says which file holds which stage. The reasons still apply unless an entry
is marked as superseded.

**Planar shared-boundary architecture (the core decision).**
Vector Magic's own sample SVGs show adjacent regions carrying *literally identical* Bezier
control points on shared boundaries (one side reversed) — the image is a planar partition,
which is why its output has no hairline gaps or overlaps. Vecto reproduces this
structurally: boundaries are traced once as chains between junctions, fitted once, and
reused by both regions. Consequence: any smoothing/fitting must operate per chain, never
per region — per-region processing would break the guarantee.

**Engine written from scratch in C#, not wrapped.** *(Superseded on 2026-12-28 as far as the language and "no second
toolchain" go, see "The engine is written in Rust" below. Written from scratch and not wrapped still holds.)*
VTracer (Rust) and potrace (GPL, per-color stacking — not planar) stay external
benchmarks, never dependencies: full control over the planar property, no license
contamination, no second toolchain. The algorithms used are all published (Schneider
fitting, k-means++, crack following, Douglas–Peucker).

**C# / .NET 8 / WPF, engine split from UI.** *(The app, the command line and the exporters; the engine is Rust since
2026-12-28.)*
Matches Floato's stack and build discipline (0 warnings). Vector Magic itself ships the
same split (`engine_project.dll` + `formats.dll` + Qt exe). WPF renders the preview as
retained-mode geometry — vector-crisp at any zoom, no browser.

**4-connectivity + left-turn pinch rule.**
Components are 4-connected; at checkerboard lattice points the walker prefers the sharpest
left turn, so contours pinch to a point instead of crossing. Both are required for the
boundary graph to stay planar (8-connectivity makes diagonal regions cross).

**Oklab for all color distances.**
Perceptually uniform, cheap (LUT + cbrt), public-domain transform. Display colors are sRGB
means of flat pixels only — AA fringes must not tint fills (white stays #ffffff, matching VM).
*(Since 2026-12-28 a solid colour is drawn exactly as it is; the mean applies to the rest, see below.)*

**No LAPACK/BLAS.** Vector Magic ships them for its least-squares fitting; Schneider's
formulation reduces to a closed-form 2×2 solve per segment, so plain doubles suffice.

**ImageSharp only in Cli/Tests, WPF codecs in App, Core dependency-free.**
Core takes raw RGBA buffers (`RasterImage`) so the engine stays portable and testable.
ImageSharp is pinned to exactly **4.1.3** (owner decision 2026-10-12, after five unpatched
advisories on the floating 3.1.x line). The free, assembly-scoped community key for the
`vecto` assembly is committed at `Vecto.Cli/sixlabors.lic` — licence mechanics, renewal
and constraints are in GOTCHAS.md.

**Culture-invariant output by construction.** All numeric formatting in the SVG writer and
CLI goes through InvariantCulture; a de-DE test guards it (comma decimals would silently
corrupt SVG path data on European locales).

**Naming: Vecto.** Fits the Floato/Eqho family. No tagline — the name plus a factual
descriptor ("image-to-vector converter") is the brand voice; cute slogans were vetoed.

**UI theme provenance (matters for open-sourcing).** The dark theme's *values* (near-black
surfaces #0A0A0A/#171717, hairline white-alpha borders, #0C8CE9 accent, Inter, 4–8 px radii)
follow the design language of Pixel Point's Toolcraft, which is under a proprietary
"Designer License". **No Toolcraft source code was copied** — Themes/Theme.xaml is original
WPF written from scratch; color/spacing values are unprotectable facts. Do not paste
Toolcraft CSS/JS/components into this repo; that would attach their license.


## Relicense Vecto from MIT to AGPL-3.0-only — done in v0.4.4 (owner decision, 2026-10-14)

From v0.4.4 on Vecto is **AGPL-3.0-only**, for dual licensing: AGPL for everyone, plus a paid
commercial licence for companies that want Vecto in a closed product. Possible because all Vecto
code is the owner's own (copyright Daniel Mitev, public name Daniel Mevit). Releases up to and
including v0.4.3 stay MIT forever.

Done (VEC-44): `LICENSE` = AGPL-3.0 text with a Vecto header; new `NOTICE` (copyright, public
attribution, AGPL summary, warranty, commercial licensing, trademark); SPDX `AGPL-3.0-only` in
`Directory.Build.props`; README badge + licence section + contributor relicensing sentence; site
MIT mentions (the site changelog keeps the historical "MIT" for 0.4.1). The Vecto name and logo
are not licensed with the code: forks must rename. Contributions may be relicensed by the owner
(needed for commercial licences), so outside contributions need that agreement.

ImageSharp (CLI only) stays compatible: its Split License grants Apache-2.0 terms to software
under an open-source licence, and Apache-2.0 code may be combined into an AGPL-3.0 work. A
closed-source commercial build of the CLI would no longer qualify via "open source" — it then
needs the Split License's small-company clause (< 1M USD revenue) or a Six Labors commercial
licence. The app and the engine do not use ImageSharp.


**Confirmed 2026-12-27 (owner): the licence is AGPL-3.0-only.** The repository was switched to Apache-2.0 on
2026-12-02 and back to AGPL-3.0 on 2026-12-13 (`main`), when the contributor agreement (CLA) check was added; `dev`
followed on 2026-12-27.

## LineArt scan mode: binarize to pure ink/paper before the pipeline (VEC-07, issue #1)

The `ImageStyle.LineArt` front-end (`ScanPreprocess.ToInkPaper`) normalizes any scan to pure
black ink on pure white paper, so the palette is an exact 2-colour palette by construction,
regardless of the original colours (blueprint blue, pencil grey, aged paper). Sauvola adaptive
thresholding runs on Rec.601 luminance via integral images, with k = 0.42 and window 31 —
measured on the synthetic CAD benchmark (recall/precision 0.97/0.97): lower k dilates strokes
with their blur halos, higher k dissolves faint 1-px strokes. Diagonal-contact bridging
deliberately merges strokes that touch only corner-to-corner — line-art mending, and the ink
is one region colour either way — because 4-connected labelling would otherwise shatter 1-px
diagonal strokes into runs that small-region absorption deletes. Auto never selects LineArt:
a unique-colour census is meaningless on a noisy scan, so it stays a deliberate user choice.
Small-region absorption doubles as the despeckle pass on the binarized raster, so no separate
despeckle stage exists.


## CAD mode: interpret the geometry, don't transcribe the pixels (issue #1, VEC-50/52/52d/53)

A scanned drawing is a photograph of a drawing, but the drawing itself is geometry — straight
lines, circles, arcs, dimensions, text. Users don't want the picture re-described as vector
shapes; they want the drawing's *intent*: one straight line as one selectable stroke with
exactly two anchor points, a circle as one exact circle, text left legible. The acceptance
line for the whole feature family: *"a straight wall in the drawing opens in Inkscape as one
path with exactly two anchors, and a 30-degree line reads 30.00 degrees."*

That framing drove the centerline stage, the clean-primitive and angle stages, and the
huge-sheet spatial indexing (ALGORITHM_INDEX.md rows 5b/5c; findings and measured numbers in
`docs/ai/reviews/2026-10-19-cad-pdf-handoff.md`). Clean weighted two-anchor straight lines,
canonical circles on clean supported rings and filled legible text describe the *intended
output on eligible ink* — they are not a claim of universal recognition. Majority stroke
recovery on dense, hatched or connected scans is still open (next entry).

Current priority under that framing is a bounded architecture/evaluation reassessment —
original-scan role/geometry references, automatic versus oracle-text-mask prototypes,
meaningful coherent primitives, explicit source-ink ownership — before another broad
classification patch. The existing two-anchor fitting, angle rationalization and exporters
remain useful. No architecture winner, automatic text solution or implementation completion
estimate is established; the whole issue #1 goal stays OPEN. Acceptance is semantic, beyond
counts: hatches/linework as coherent two-anchor strokes, true glyphs filled and legible, no
fragment explosion, justified circle/arc intent — full-sheet majority stroke recovery
remains unachieved as a quality-gated deliverable.

**Lines are measured in the grey picture, not in a black-and-white one (2026-12-29).** The reassessment above ended with
this: find a line first, then take its ink away. A threshold breaks a faint 1.5 px line into crumbs that look like
lettering, and no later rule can tell them apart again; in the grey scan the same line is one unbroken ridge. So the
order is turned round: lettering is set aside, lines, arcs and circles are hypotheses that the picture has to confirm
along their whole length, and only the remaining ink goes through the older stages. Measured on 714 known lines, arcs
and circles (`tools/line_drawings`): found 58 → 99 %, one clean stroke 29 → 98 %, scanned hatching 0 of 200 → 198 of 200.
Consequences that differ from the older rules on purpose: a line is one stroke through whatever crosses it or lies on
it; a circle with a line through it is a circle; an angle is rounded only as long as no end moves visibly, so a long
line keeps its measured 62.7°.

## Genuine text stays filled — mandatory protection, not optional text separation

Keeping real glyphs filled and legible is a mandatory acceptance condition of the CAD arc —
it is not deferrable "text separation" work. The centerline classifier strokes a component
only when it is thin AND long AND not a text-row glyph; everything else (text, hatching,
wide ink) keeps the filled region treatment, because centerlining letters would destroy
them. The deliberate cost: hatch grids are dense same-size marks, indistinguishable from
glyph clusters by these tests, so they stay filled too, and dense low-res scans over-trigger
the conservatism — the 1913 pump sheet traces 369 strokes against 7,079 filled paths (4.95%
by the original 7,448-path denominator). The semantic text/graphics discrimination needed
for CAD quality is current work (part of the architecture reassessment above); deskew and
OCR/editable-text *recognition* may remain optional/later — glyph *protection* may not.

## Angle model: drafting intent, not measurement noise (VEC-52d)

Fitted line angles carry drafting intent: near-parallel lines cluster to one angle
(wrap-aware at the 0/180° seam, `AngleClusterTolDeg` 1.0°), cluster angles within 1.5° of
the 15° grid snap exactly, and everything else keeps its measured WHOLE degree (62.7° →
63°). Genuinely off-grid angles are never forced onto the grid; arcs and circles are
untouched. Whole-degree rounding is a deliberate interpretation policy — the model reads
scan noise as intent without inventing geometry, but it does not claim that every measured
17.2° line was certainly intended as 17°.

## Circle/arc intent: exact where supported, honest cubics elsewhere

The Kåsa fitter preserves shared endpoints exactly even when the fitted radii differ, so
noisy rims come out as near-circular generic cubic pieces, and only clean supported rings
become canonical/exact circles. Canonical circular construction on noisy connected real
drawings remains an open LineArt issue — the fitter is shared with the general pipeline and
is deliberately not changed for CAD. Consistent with that, the DXF writer correctly refuses
arbitrary cubic-to-arc conversion, a perspective ellipse is never forced to a circle, and no
claim is made that every real rim must be circular. Dated measured results (e.g. the
VEC-53 bridge sheet) are preserved as history, not as guaranteed current behavior.

## Core stays BCL-only; new third-party code lives only in Cli/App and only permissive

*(2026-12-28: the same rule holds for `engine/`: no crates, so `Cargo.toml` has an empty `[dependencies]`.)*

`Vecto.Core` remains dependency-free; every new third-party byte of the CAD/PDF arc lives in
Cli/App only. New dependencies are permissive-only — MIT / Apache-2.0 / BSD (PDFtoImage
(MIT) over PDFium (Apache-2.0/BSD-3, non-V8 builds)) — this is the owner's distribution
policy for the dual-licensed codebase. MuPDF and Ghostscript stay excluded by that owner
policy; no GPL/LGPL/AGPL component may be added. The ImageSharp 4.1.3 exact pin, the committed assembly-scoped
community key and their constraints are unchanged — see the existing entry above and
GOTCHAS.md.

## Vector-original CAD references are the geometry quality gate (2026-11-04)

The CAD arc is judged against **vector-original CAD references** — drawings authored as
exact vectors, rasterized for the tracer at controlled DPI presets (high / medium / low).
Because the intended geometry is known exactly, acceptance is measured, not eyeballed:
lines appear when measured (line presence) and become clean editable strokes with exactly
two anchors; circles and supported arcs export as exact analytic entities where the
source ink supports them — analytic CIRCLE / bulged VERTEX entities in DXF only; SVG/PDF
render the same geometric curves (arc segmentation within tolerance) and gain no separate
analytic CAD entity types; and text plus solid
marks stay **filled and protected** — glyphs remain filled and legible and solid black
blocks keep their interiors. The DPI ladder guards that recovery does not quietly depend
on one scan resolution; a result must hold across the controlled variants, not only the
convenient one. Current state on the primary clean600 case (2026-11-04, after the VEC-140
merge): 23/27 line presence, 14/27 two-anchor strokes, 1/1 circle, 3/3 complete analytic
arcs in DXF — measured counts on one controlled case, not a general success rate; hatch
and dense-ink recovery (VEC-143) remains open. The historical 1913 pump sheet is a
non-CAD-style scan sample from the text/solid conservatism measurement and is not the
CAD gate.



## Hand-written exporters: PDF (VEC-49) and DXF R12 (VEC-54)

**PDF:** `PdfWriter` is hand-written, zero-dependency and byte-deterministic — writing a
PDF is emitting path operators, so the export writer requires no PDF parser dependency
(true vector paths, never a raster inside a PDF). PDF input still uses PDFium through
PDFtoImage; this is a dependency-scope fact, not a broad security claim.

**DXF:** ASCII DXF **R12**, hand-written, because the candidate .NET libraries (netDxf
among them) cannot write R12 — no library was needed or wanted. Conventions: 1 image pixel
per drawing unit, lower-left origin with Y flipped, one LAYER per palette colour (nearest
ACI), stroke weight as polyline global width, arcs as VERTEX bulges, exact zero-width full
circles as CIRCLE entities, and never SPLINE. R12 constraint to state plainly: **filled
regions and text export as unfilled closed contours** — R12 has no fill/hatch entity the
writer targets, so no text-fill is preserved. Weighted rings are bulged polylines with
global width; only exact zero-width full circles become CIRCLE — no universal-CIRCLE or
text-fill claim. General curves stay within `ApproxTolerance` 0.1 px of the traced geometry,
with an explicit failure if the bounded subdivision budget cannot meet the tolerance.

## Small text is traced on its own finer lattice (2026-12-27)

Strokes about one pixel wide cannot survive a pixel-lattice label map: nearest-colour labelling drops the
half-covered pixels, 4-connectivity cuts the diagonals and absorption eats the fragments. This is a resolution
limit, not a JPEG one — clean PNGs lost 14 px text too.

- **Rejected: enlarging the whole picture first.** It helps text, but costs about twice the nodes everywhere,
  4× the pixels, and changes every shape that already traced well.
- **Chosen:** lift only the text rows out, trace them at 4×, set them back as holes of the region they sit on.
  The planar partition holds (outlines are shared curves) and pictures without small text stay byte-identical.
- **Node counts rise on text-heavy pictures** (2-6×). The +15 % node rule compares equal content; here the extra
  nodes are letters that were missing, about ten curves each. It still applies to everything else.
- **Wrong positives are worse than misses.** A swatch or icon taken for a letter loses its colour, so solid blocks
  and marks with a second colour are refused; a refused mark simply traces as before.

## Gradients are subtracted first, painted on last (2026-12-27)

A fade is found before the palette, replaced by one flat stand-in colour, and painted onto the finished region. The
stages in between see an ordinary flat background, so edges, small text and JPEG handling work on a fade without
knowing about it, and the planar partition is untouched.

- **Rejected: merging finished bands afterwards.** Their ragged borders have already cost palette colours and cut
  through text and shapes by then.
- **Only what a single linear or radial gradient explains** (median error 1.8 levels, 90 % within 5.5). Shadows, conic
  fades, meshes and photo skies stay bands: an invented gradient looks worse than an honest band. In photos the
  patches found are dropped, a patchwork of gradients in a posterised photo looks wrong.
- **A fixed number of colours means flat colours.** Cutting, printing and embroidery need them, so gradients belong
  to the automatic palette; `--flat` / `TraceOptions.Gradients` turns them off there too.
- **Soft shadows on a fade are absorbed by it** near the shape that casts them. A ragged dark rim was the alternative.
- **The flattened picture keeps noise only in 8×8 blocks with an edge.** A compressed fade is noisy everywhere; copied
  over, that read as the texture of a photo and switched the edge clean-up off.
- **The stand-in is the average colour** unless a shape on the fade has nearly that colour. A darker one, chosen for
  contrast, magnified JPEG noise until text rows broke.
- **Same bytes when there is no fade**, checked on the text bench, the trap pictures and the other styles.

## The engine is written in Rust (owner decision, 2026-12-28)

The owner chose the rewrite. What speaks for it: speed, a small native library (1.2 MB on Windows) and an engine that
can later run in other places, a browser for example. What it costs: a second toolchain and one native library per
platform.

- **Exact copy first, improvements after.** The Rust engine had to give the same bytes as the C# one before anything
  was changed: 473 of 473 traces, among them all 271 pictures the test suite traced, and 1.5 million formatted numbers.
  Only then were colours and speed worked on, in Rust alone.
- **One door.** The app, the command line and the tests call `Tracer.Trace` as before; `NativeEngine.cs` hands the
  pixels over and reads one block of bytes back (`engine/src/ffi.rs`). A format number on both sides turns a stale
  library into a clear message instead of garbage.
- **What stays C#:** the app, the command line, reading pictures and PDFs, the SVG, PDF and DXF writers, the preview
  renderer. They work on the finished drawing and gain nothing from a move.
- **Rejected: keeping both engines.** Two engines would have to be improved twice. The C# one is deleted; it is in
  the git history up to `635b208`.
- **No crates.** The engine takes raw pixels and returns numbers; decoding and compression stay outside.

## A picture's solid colours are kept, only the rest is grouped (2026-12-28)

Grouping similar colours and drawing the average of each group turned cream letters peach, a grey label navy and two
dark panels into one. A colour that fills an area is not a sample to average, it is what the artist chose.

- **What counts as solid:** a tight group of exact colours in level areas that stands out from the shades around it,
  or one pure exact colour. "Level" matters: the rings of a steep soft shadow are each one exact shade, but none of
  them fills an area.
- **Photos and pages of fades have none by chance:** the group rule applies only when solid colours make up 40 % of
  the flat pixels. A pure exact colour always counts.
- **Noise must not split a colour.** Two solid colours have to be further apart than their noise reaches, and pixels
  between two close ones are decided by their surroundings.
- **A solid colour does not move,** so a leftover group joins it only from nearer by than two groups join each other.
- **Default limit 32 instead of 16,** because screenshots have more than 16 real colours. The exact-palette shortcut
  for pixel art stays at 16: with more colours some of them are edge shades or noise.
- **Colours that occur only in thin lines are looked for separately.** All their pixels are edge pixels, which the
  sampling leaves out on purpose, so such a line used to vanish.
- Result on 47 test pictures: mean colour error on flat areas 0.59 → 0.30 (Oklab × 100), with about as many shapes
  and points as before.

## A speck joins the neighbour it looks like (2026-12-28)

Small leftover patches went to the neighbour with the longest shared border. A near-white crumb of JPEG noise beside
a blue shape could turn blue, and edges became ragged. The border length is now weighted by how alike the colours are.
Not in textured pictures: there neighbouring shades are alike by nature, and specks would grow into webs.

## Three free pictures a day, unlimited by the month or for life (owner decision, 2026-12-29; three again since 2026-12-30)

Replaces the 15-day trial, whose enforcement needed a trusted clock and a protected start date. A daily number needs neither.

- **Prices** (owner, 2026-12-30): $3.99 a month, $29.99 for life. For a few hours that day the limit was ten.
- **What is limited:** different pictures exported or copied per day, not traces. People have to see that a picture comes
  out well before they pay, and trying settings must not cost anything. A picture is recognised by its pixels.
- **Lifetime is the app's own price, the free version is its trial without an end.** The other way, a free app with two
  add-ons, looks better in the Store list ("Free"), but then earlier buyers can only be told from new users by their
  purchase date, online, and a mistake there makes someone pay twice. This way their licence simply says "bought".
- **When in doubt, no limit.** Only a clear "not paid" from Windows switches the counter on.
- **The counter is a plain file** (`today.json`), no lock: the free edition without a limit is one download away, and the
  source is open. Effort against cheating would only hit honest users.
- **The free edition does not contain the code at all** (`-p:Shop=None`, see `Vecto.App/Shops/`). So "no network code" stays
  true for it, and the 25 MB of Windows interfaces stay out of the download.

## The user's own changes work on the drawing, not on the picture (2026-12-29)

Removing a background or changing a colour could also happen in the pixels before tracing. It happens after
(`Vecto.Core/Recolor.cs`), because the drawing knows its borders: a shape taken away leaves no rim of mixed pixels, the
result is there at once, and the engine stays as it is.

- **Joining is exact:** neighbours walk the same curve in opposite directions, so a shared border is found by looking up its
  reverse, and what is left is linked into loops. In 87 test pictures all colours were painted into one: a single shape is
  left, apart from shapes without any width (see the weak spots in HANDOFF), which are dropped.
- **A change names a colour and a place, not a number,** so that it survives a new trace with other settings.
- **Background** is the colour along at least half of the picture's edge. The same colour inside stays unless asked: a hole in
  an O and white paint on a badge look alike to a program. Between the lines of a line drawing everything is paper.

## The engine keeps its threads (2026-12-30)

Scoped threads are simple and safe, but a trace has about thirty parallel steps, and starting and ending sixteen threads took
0.6 ms each time: nearly all of the 20 ms of a small logo. `pool.rs` keeps threads for five seconds. Whoever has work does it
himself and offers it; free threads join, and an offer nobody took is withdrawn. So nothing waits for a thread to come, nested
work cannot block, and two traces share what there is. A step now costs 0.08 ms.

The price is one `unsafe` line: the work borrows from its caller, and the threads outlive it. `with_help` does not return, nor
unwind, before everyone has left the work. A crate like rayon does the same with far more code; the engine has no dependencies.

## A thin line is measured by its ink, not by where half is covered (2026-12-30)

An edge lies where half of a pixel is covered. That holds for a line only when its middle is fully covered: one pixel wide, it may
never reach half anywhere, and then both sides fell together or the line broke. What always holds is the sum: the ink across a
line is as much as the line is wide. So `chain::thin_edge` sums the cover along the normal and puts the two edges half of that
beside the middle, up to 2.2 px; above that the old rule is exact.

Before that, `hairline.rs` makes sure there is a line to measure: it finds middles (the same background two or three pixels away on
both sides), joins them, gives the line one colour and closes diagonal steps. The line's own pixels vote on the colour: picking any
palette colour that fits turned a blue line into dashes of a paler blue. A colour without any area of its own is drawn like its
strongest pixels, not like the average.

Not in photos, and stricter in JPEGs (contrast 75 instead of 16 levels, 20 px long instead of 8): ringing makes middles, too.

## Lines under the shared borders instead of overlapping shapes (2026-12-30)

Where two shapes meet, a renderer softens each edge by itself, and up to a quarter of the page behind them shines through.
Painting larger shapes under smaller ones hides it only where one lies inside the other, and gives up what Vecto promises:
no overlaps. So the shapes stay as they are, and `Seams.cs` puts a thin line under each shared border, in the colour of the
shape that is painted first; then the pixel gets exactly the mix it should have. 1.25 screen pixels
(`vector-effect="non-scaling-stroke"`) measured best in Edge from 60 to 1,500 pixels.

On for pixels, off for real sizes: a cutter follows every line in a file. DXF never has them. `SvgWriter.Write` leaves them out
unless asked, so the command line writes the same files as before.

## The size belongs to the drawing (2026-12-30)

`VectorDocument.Size` says what one pixel measures outside; the coordinates stay those of the picture. Every writer turns it
into its own terms: SVG into a unit beside an unchanged `viewBox`, PDF into a page and one matrix, DXF into scaled numbers,
because CAD programs have no such factor. So the tolerances of the engine and the writers keep their meaning in pixels.

- Pixels are the web's, 96 to the inch, wherever one unit is turned into another. In a PDF a drawing without a size keeps
  1 px = 1 pt, as before.
- DXF knows millimeters and inches only; centimeters are written as millimeters.
- `Sizing.Trimmed` cuts to the shapes themselves, not to whole pixels, so the page can be 331.75 pixels wide.
- A PNG with a real size has 300 pixels per inch, and fewer only above 100 million pixels.

## Few colours do not mean hard edges (2026-12-28)

Auto took every picture with up to 64 colours for pixel art. A logo of three colours, smoothed with 4×4 samples, has
fewer than that, and its edge shades were drawn as shapes. Shades that lie exactly on the line between the two colours
beside them, several per pair, are anti-aliasing; hand-picked in-between tones miss that line.

## The tour uses the app, not pictures of it (owner decision, 2026-12-30)

The first welcome had three pages with small drawings. The owner wanted something people do, not something they click through.

- **A shade with holes.** `Tour.xaml` covers the window; what a step talks about, and the picture, stay bright and usable. So
  nothing in the tour can be out of date: it is the app. Each step waits for one action and shows a tick, but never
  holds anybody up: "Next" always works.
- **Nothing of it stays.** Settings, colours and the kind of file are put back at the end (`MainWindow.Tour.cs`), because a
  background that was made transparent for practice would spoil the first picture of one's own.
- **The self-test walks it** in every language, in the real window outside of the screen, and fails when a text is cut off
  or the card covers what it talks about. Texts in 25 languages cannot be checked by looking.

## One file of texts for each language (2026-12-30)

`Vecto.App/Texts/*.json`, put into the program. Keys instead of English sentences, because "Copy" is a verb here and
"Drawing" the result there. Numbers are counted by the rules of each language (`Words.Count`), and sentences are built so that
most need no counting: "Free today: 2 of 3". Messages of .NET and of the engine are not shown any more: they are English and
help nobody.
