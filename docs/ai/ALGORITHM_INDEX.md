# Algorithm index — the tracing engine (`engine/`)

The engine is a Rust library without dependencies. Orchestrator: `trace` in `engine/src/tracer.rs`; the app and the
command line reach it through `Tracer.Trace` (`Vecto.Core/Tracer.cs`) → `NativeEngine.cs` → `engine/src/ffi.rs`.
Stages run in order; every stage is deterministic for a given input + options + seed, whatever the number of
threads. Tuning constants that depend on the options are resolved in one place, `resolve` → `Params` (dumped by
`vecto trace --stats`); the rest are `const`s at the top of each file, with the reason next to them.

File names below are relative to `engine/src/`. Stage 12b-12c and the preview renderer are still C#.

| # | Stage | Algorithm | Key params | Anchor (file · symbol) |
|---|-------|-----------|------------|------------------------|
| 1 | Style resolve | unique-colour census; few colours → Crisp, unless the edges are soft: at least 3 shades that lie exactly on the line between the two colours on either side mean anti-aliasing → Blended. Forced Crisp with soft edges leaves edge pixels out of the sampling | `FEW_COLORS` 64, `OFF_LINE` 1.5 levels, `MIN_SHADES` 3 | tracer.rs · `resolve` / `has_soft_edges` |
| 2 | Prefilter (Photo only) | 3×3 per-channel median | — | preprocess.rs · `median3x3` |
| 2a | Ruler (LineArt only) | darkness of the ink on its own paper (paper estimated in 32 px blocks) → lettering is set aside (row 5b's component tests) → ridge points to a fraction of a pixel (Steger) at three blurs → each grown into the longest line or circle that explains it, over crossings but not over paper → checked against the picture across its whole length (light on both sides, no gaps, width from the mass of the profile) → pieces joined → dashes united into one stroke with a pattern → angles as meant (15° grid, whole degrees, sheet tilt) → ends tied to what they touch → short ones that end only on one another count together when the row holds on to a certain line (`chained`) → the strokes' ink is taken out, arrowheads and crossings stay | blurs 1.0/2.2/4.5 px, `RIDGE_MIN` 0.045, free from 20 widths, tied from 3 | centerline/ruler.rs · `measure`; centerline/dashes.rs · `unite`; scan.rs · `Tone` |
| 2b | Scan binarize (LineArt only) | what the ruler left, as a grey picture in which every mark is black in its middle and half dark at its edge → ink/paper raster at the half → 8→4 diagonal bridging; outlines are later read from the grey picture (LineArt style only; Auto never selects it) | `FAINT` 0.5, `REACH` 3 px | scan.rs · `Tone::grey` / `to_ink_paper` / `bridge_diagonal_contacts` |
| 2c | Gradients (Blended/Crisp, automatic palette) | cell means → smooth areas (small second differences) → best shape per area: linear by direction search, or radial/elliptical by centre search + coordinate descent, scored by a trimmed colour profile → fewest stops by least squares → pixel ownership (smooth cells, edge-bounded pieces, creep under shadows and ringing) → **flattening**: the fade is subtracted and one stand-in colour put in its place, also under the anti-aliased rim of shapes. Stages 3-10 trace that flat picture; stage 11 paints the gradient on. Fades of a mostly textured picture are dropped again | `MAX_MEDIAN_ERROR` 1.8, `MAX_TAIL_ERROR` 5.5 levels, `MIN_CHANGE` 0.055, `MAX_STOPS` 8, `MAX_PLATEAU` 0.55 | fades.rs · `find` / `flatten`; gradient.rs |
| 3 | Palette | (a) at most 16 exact colours in a hard-edged picture: taken as they are. Otherwise (b) **solid colours**: tight groups of exact colours that fill level areas and stand out from the shades around them, or are one pure exact colour; each keeps its own entry and is drawn exactly like that. (c) What no solid colour explains is grouped with weighted k-means++ in Oklab; in automatic mode close groups merge, and a group joins a solid colour only from nearer by, because a solid colour does not move. Colours that stand in for a gradient get no second entry. (d) **Thin lines**: every pixel of a line up to about 3 px wide lies at an edge, so its colour is missing from the flat samples; edge pixels that are the crest of something thin, not a step from one side to the other, are looked at separately, and a colour found there that no known colour or mixture of two explains gets an entry (the strongest tenth of the pixels stands for it). Known limit: 1 px lines at 45° still disappear | `max_colors` (default 32, ≤64), `SOLID_SHARE` 0.2 % of the flat pixels, `SOLID_RADIUS` 0.012, `SOLID_PEAK` 1.5, `SOLID_APART` 0.025 and 6 levels, `SOLID_PICTURE` 0.4, `PURE_SHARE` 0.6, `LEVEL_DELTA` 3, `MAX_GROUPS` 16, `merge_threshold` 0.055 (0.03 photo), `TO_SOLID` 0.65 (0.8 noisy, 1.0 when edges are sampled), edge = Δchannel > 24, `THIN_DIST` 0.12, `THIN_MIXTURE` 0.05, at least 12 px and one per 20,000 | palette.rs · `build` / `solid_colors` / `kmeans` / `merge_close` / `add_thin_colors` |
| 4 | Labeling | nearest palette colour in Oklab; alpha < 128 → transparent (-1) | `OPAQUE` | segmentation.rs · `label` |
| 4b | Close colours | where two palette colours are near each other, a pixel that is not clearly one of them takes the colour nearest to the mean of the pixels of those colours around it, so noise does not flicker between two dark greys | `CLOSE` 0.06, `CERTAIN` 0.005, 5×5 window | segmentation.rs · `settle_close` |
| 4c | Fringe relabel (not exact, not textured) | a pixel whose colour is a blend of two neighbouring palette colours goes to one of them, by the side of the sRGB midpoint; solid regions with a handful of candidates, and colours that would be washed out, keep theirs; kept again where a low-contrast ramp is a line of its own | `FRINGE_MAX_RESIDUAL` 0.08, `RAMP_STEP` 0.1 | segmentation.rs · `relabel_fringe`; tracer.rs · `keep_ramp_lines` |
| 4d | Thin lines (not in photos or LineArt) | middles of lines up to 3 px wide: the strongest tint between the same background on both sides; joined 8-connected, one colour per line by the vote of its pixels, diagonal steps closed so that 4-connected labelling keeps it; a colour without area is drawn like its strongest 5 % of pixels. The width comes later from the ink across (`chain::thin_edge`), with a tighter fit (`THIN_TOLERANCE`) and square ends (`corner::square_ends`) | `CLEAN`, `NOISY`, `LEAST_INK`, `VOTES`, `WIDEST` | hairline.rs · `keep` |
| 5 | Absorption | regions smaller than `min_region_area` join a neighbour; the longest shared border wins, weighted by how alike the colours are (border only in textured pictures). Regions are found once as runs; the rounds (≤10) work on the network of touching regions, not on pixels. Then the display colours are computed, near-identical ones united (never two solid ones), and on confirmed JPEG noise a second, larger clean-up follows | `min_region_area` per detail/style (2–24 px, 14 when noisy), `LIKENESS` 0.03, `DISPLAY_MERGE_THRESHOLD` 0.05, `NOISY_SHARE` 0.03, `TEXTURED_SHARE` 0.4 | regions.rs · `absorb_small`; tracer.rs · `compact_palette` / `merge_similar_displays`; noise.rs |
| 5a | Small text (Blended, curve mode, not textured) | marks = 8-connected pixels that are outside every region ≥ 400 px or off their region's colour, split where only weak ringing pixels join them → rows of ≥ 3 letter-sized marks (or 2 close ones, or one joined run) on a single background, where shades up to `SAME_BACK` apart count as one background; solid blocks (8×8 px of ink) and marks with several colours are left alone → ink colour per word (mean of the 8 % of pixels farthest from the background; reuses a palette colour on the same line) → ink coverage per pixel, Catmull-Rom ×4, cut at 45 % → stages 6-11 on that patch's own lattice. The marks are erased from the label map before stage 6, so the rest traces as if the text were absent; the letter outlines become holes of the enclosing region and share their curves with it | `SCALE` 4, `MAX_LETTER_HEIGHT` 28 px, `MARK_DIST` 0.07, `MARK_PEAK` 0.13, `SAME_BACK` 0.06, `HALO` 2 px, `EDGE_COVERAGE` 0.45, `BLOCK_SIZE` 8, `FIT_TOLERANCE_SHARE` 0.36 | smalltext.rs · `extract` / `find_rows` / `build`; tracer.rs · `trace_text` / `set_text` |
| 5b | Centerline extraction (LineArt only) | ink-mask 4-connected components → exact squared EDT → medial ridge → skeleton cleanup → junction-split chains (ridge bridge reconnects staircase breaks) → spur pruning → per-chain width (2·DT−1, even-width twin correction); whole components require thin AND long AND not a text-row glyph; before either admission, repeated similar-size row components are protected using the existing global glyph scale plus a compact (aspect ≤ 4) component-ridge-median glyph scale, so hairlines cannot make larger glyph rows bypass protection; new local candidates additionally use component-centre row directions at arbitrary angles (four similar-size peers within 4 × component maximum dimension, transverse error ≤ 0.25 × smaller component maximum dimension); own ridge-median/EDT-maximum scale with intrinsic principal-axis compactness ≤ 4 excludes diagonal hatches, and a 64-neighbour hypothesis cap conservatively preserves fill in crowded contexts. Uniform thin circular annuli (box aspect ≤ 1.1, radial thickness ≤ 0.25 × mean radius) retain CAD admission; round O/C-like letters remain ambiguous. The annulus exception also bounds the added component-scale horizontal guard above the original global glyph scale, preserving CAD circle rows; the original global glyph rule remains intact. VEC107/109: new local admission of any compact component (intrinsic extent ≤ 20 × (own median ridge width + parity slack)) requires positive primitive evidence — currently only an isolated full rectangular frame (own-frame band coverage ≥ 95 % ink, every side ≥ 90 % inked) around exactly one counter with no similar-scale compact neighbour within 4 × its extent; all other compact marks (open E/F/H/L, numerals, B/8, rectangle rows) stay filled; thin annuli keep their own path. The neighbour scan runs only for that rare rectangle case and exits on the first hit. Mixed-width components beyond the global size gate may emit long locally thin runs with near-uniform 10th–90th percentile widths (0.6–1.4 × run median). Nonuniform rejected runs get one partition by width bands around their median, median-filtered with radius ceil(global median width), min 2 px; each part must independently pass the original support/length/uniformity checks. Source-supported complete circular cavities in explicitly non-text local-eligible mixed components emit one measured, closed four-quarter cubic stroke; original-ink coverage rejects gaps/occlusion, and only fragments whose entire painted band is contained by the accepted ring are removed. Whole-component rings retain their existing path. DXF recovers analytic bulges and measured width; SVG retains the cubic approximation. Local source ink is released only within the final emitted round stroke band (width/2 + 0.5 px), after fitting, welding, angle and junction movement; solid/uncovered ink stays filled | `THIN_FACTOR` 2.0, `THIN_SLACK` 0.75, `LONG_FACTOR` 8.0, `TEXT_MAX_FACTOR` 20.0, `TEXT_PEER_MIN` 4, `BRIDGE_DIST` 4.5 px, `BRIDGE_MAX_ANGLE_DEG` 45°, `UNIFORM_LOW/HIGH` 0.6/1.4 | centerline/mod.rs · `extract` / `build_stroke`; centerline/skeleton.rs · `distance_sq` / `ridge` / `cleanup`; centerline/walk.rs · `Walker`; centerline/text.rs; centerline/circles.rs; centerline/local.rs |
| 5c | CAD regularization (LineArt only) | corner-split runs: total-least-squares straight-line hypothesis at a width-derived tolerance (45°-multiple snap) → else the fitter's arc/Bezier path (Kåsa arcs; clean supported rings can come out canonical/exact); junction weld merges collinear pieces a crossing split; endpoints snap to true line-line intersections; mixed-component exact fitted straight segments at least 8 × their width become individual editable paths before angle rationalization, using nearest ridge samples along each primitive interior (exclude 2 × chain width at either end; search radius ceil(line tolerance + 1 px), require ≥ 8 × chain width samples and the same 0.6–1.4 uniformity check) for its own weight (closed rings/curved portions stay coherent; straight remnants shorter than 2 × width retain fill instead of becoming cap/spur objects); angle rationalization: wrap-aware near-parallel clustering → 15°-grid snap → whole-degree rest | `FIT_WIDTH_FACTOR` 0.5 (clamp 0.25–1.5 px), `ANGLE_SNAP_DEG` 1.5°, `MERGE_GAP` 4.5 px, `CLUSTER_TOL_DEG` 1.0°, `GRID_STEP_DEG` 15°, `GRID_SNAP_DEG` 1.5° | centerline/mod.rs · `fit_primitives` / `straight_line`; centerline/junctions.rs · `weld_collinear` / `snap_ends` / `rationalize_angles`; centerline/local.rs · `separate_primitives` |
| 6 | Components | 4-connected regions, built from horizontal runs and numbered by their first pixel (4-conn is required for a planar crack graph) | — | regions.rs · `components` |
| 7 | Boundary graph | crack-following on the pixel-corner lattice; maximal chains between junctions traced once, shared by both regions; left-turn preference pinches checkerboard points instead of crossing | `TURN_ORDER` | boundary.rs · `trace` / `walk` / `assemble` |
| 8 | Corners | optimal polygon of the lattice chain (Potrace-style: fewest straight runs inside a ½-px band), then a turn test per polygon vertex on its own two edges; then **validation** on the refined sub-pixel geometry: the turn must hold, the picture must fill the corner, and an acute tip must fit a sharp wedge better than a round one. Demotions reprocess the chain | 45° on the lattice, 55° to stay | corner.rs · `optimal_polygon` / `corners` / `validate` / `round_tip`; tracer.rs · `fit` |
| 9 | Smoothing | clamped Laplacian (Jacobi), corners + junctions pinned to lattice, λ damped within 2 vertices of pins (protects thin-tip flanks) | 8 iters, λ 0.55, clamp 0.6 px; 32 iters, 1.5 px on JPEG noise | chain.rs · `smooth` |
| 9b | Sub-pixel refine | slide each point along its normal to the 50% coverage crossing of the two region colors (bilinear-sampled from the source) — recovers the edge position that anti-aliasing encodes; alpha channel used against transparent sides | `subpixel_max_shift` 0.75 px (0.35 crisp and line art) | chain.rs · `subpixel_refine` |
| 9c | Jitter pass | 3 more clamped-Laplacian iterations relative to the *refined* positions — per-point estimates jitter; this trades <0.25 px for ~20% fewer nodes | λ 0.5, clamp 0.25 px | tracer.rs · `refine` |
| 9d | Straight runs (JPEG noise only) | a run between two pins that is straight within the ringing is projected onto one least-squares line | `STRAIGHT_RUN_MAX_DEV` 1.0 px, `STRAIGHT_RUN_MAX_SAG` 0.25 px | chain.rs · `straighten_runs` |
| 9e | Corner relocation | each validated corner moves from its lattice pin to the intersection of least-squares flank lines fitted to the refined geometry (full run when straight ≤0.4 px — both corners of a shared side then use the *identical* line; else the 4 nearest); flank directions within 1° of a 45° multiple snap exactly, so axis/diagonal sides come out mathematically straight; the AA-contaminated shoulder vertices are projected onto the flank lines; the short end of a thin bar runs square to its long side. Junctions stay pinned (multi-chain solve — ROADMAP) | `corner_relocate_max_shift` 1.5 px, `angle_snap_deg` 1.0°, `SHORT_RUN` 6 | chain.rs · `relocate_corners` |
| 9f | Junctions (soft edges only) | where three or more regions meet: every outline is continued from 3-12 points away (line or parabola), two ends that one course fits are one outline passing through; the junction moves to the point with the least squared distance to all of them, for all its chains at once, and a false corner right beside it goes | `MAX_MOVE` 1.6 px, `MAX_MISS` 0.45 px, `HOLD` 0.03 | junction.rs · `relocate` / `solve` |
| 10 | Curve fitting | a closed outline without corners that is an ellipse or circle becomes four curves, its axes taken from the area it encloses (`ellipse`). Otherwise every stretch between corners is split until one shape explains each piece: a straight line (not when the points bend steadily to one side), a circle (Kåsa, pieces of ≤ 90° that keep the shared ends), or a cubic by least squares, reparametrised until it stops improving. Directions at joints come from up to 6 points. Then every joint moves to where the worse of its two pieces is best, and joints that are not needed go. Pen strokes (LineArt) use the plain variant without the last step, `fit_stroke` | squared tolerance 1.0 / 0.16 / 0.05 px² (LineArt 1.0 / 0.25 / 0.09), `SPREAD` 0.2 px, `BOW` 0.12 px | bezier.rs · `fit_chain` / `Run` / `ellipse` / `Circle` |
| 10b | Polygon mode | Douglas–Peucker per chain (debug/tests; ε=0 → exact lattice) | `polygon_epsilon` | chain.rs · `simplify` |
| 11 | Assembly | region loops concatenate shared chain curves (reversed for the right-hand region — identical geometry both sides) | — | tracer.rs · `build_loop` |
| 12 | Emit (SVG) | VM-style SVG: one path per region, holes as subpaths, plus one `fill="none"` stroked path per centerline stroke (round caps/joins, stroke-width = measured weight); 2-decimal invariant coords, near-straight cubics → `L`. The app and the command line use the C# writer; the engine carries the same writer for its own tests and other hosts, byte for byte | line tolerance 0.02 px | SvgWriter.cs · `SvgWriter.Write` / `AppendStroke`; svg.rs · `write`; number.rs |
| 12b | Emit (PDF, C#) | hand-written, zero-dependency: true vector path operators (not a raster inside a PDF), holes as subpaths, stroked centerlines with round caps/joins, 1 px = 1 pt, byte-deterministic output | — | PdfWriter.cs · `PdfWriter.Write` / `AppendStroke`; EpsWriter.cs puts the same operators into a PostScript frame |
| 12c | Emit (DXF, ASCII R12, C#) | hand-written R12 (`$ACADVER` AC1009): contours as POLYLINE/VERTEX with bulges, stroke weight as polyline global width, exact zero-width full circles as CIRCLE entities, one LAYER per palette colour (nearest ACI), 1 image pixel per drawing unit, lower-left origin (Y flipped); never SPLINE; filled regions and text become unfilled closed contours | `ApproxTolerance` 0.1 px (bounded subdivision, explicit failure if unmeetable) | DxfWriter.cs · `DxfWriter.Write` / `WriteContour` / `TryConstruction` |

Huge-sheet scaling (VEC-53): the 5c weld and snap passes find candidates through spatial
hashes — an endpoint grid with `MERGE_GAP` cells for the weld, an 8-px
segment-crossing grid for the snap — instead of O(n²) scans. On the 14,444×9,632 bridge
sheet this went from >20 min to 34.5 s with equivalent output (VEC-53 measurement, dated
2026-10-19 — a historical figure, not a guaranteed current runtime).

Rows 5b and 5c see only what the ruler (2a) left: free curves, thick short pieces and whatever is ambiguous. They
stay conservative about lettering.

Circle/arc intent on real drawings (recorded; no code change here): the Kåsa fitter
preserves shared endpoints exactly even at differing radii, so noisy rims come out as
near-circular generic cubic pieces, and only clean supported rings become canonical/exact
circles. Canonical circular construction on noisy connected real drawings remains an open
LineArt issue. The DXF writer correctly refuses arbitrary cubic-to-arc conversion; a
perspective ellipse is not forced to a circle, and no real rim is claimed to be circular
without support.

## Color space
sRGB → Oklab (Ottosson), LUT-accelerated: color.rs · `Lab::from_rgb`. Distances in Oklab;
display colors stay sRGB. A solid colour is drawn as the mean of its own tight core; every
other palette entry averages only flat (non-edge) pixels, so AA fringes can't tint fills
(tracer.rs · `compact_palette`). `Vecto.Core/OklabColor.cs` keeps a C# copy for the ΔE figures
of `vecto bench`.

## Speed
Whole traces on a 16-core PC, engine only (2026-12-30): 512×512 icon 0.02 s, 1600×900 banner
about 0.3 s, 12 megapixels 1.5 s. The C# engine it replaced took 0.37, 1.2 and 7.7 s. `--stats`
prints the time per stage group. Rows are handed out to threads by `par.rs`, which `pool.rs` keeps between the steps; sums of floats
are formed in blocks of a fixed size, so the result never depends on the machine.

## Evaluation harness (ground-truth round trip)
`Rasterizer` (Core) renders any `VectorDocument` to pixels (nonzero scanline, supersampled);
`SvgReader` (Cli) parses M/L/H/V/C/Z path SVGs back into documents. `vecto bench <svg...>
[--scale s]` runs original vector → raster → trace → re-render → per-pixel Oklab ΔE vs the
raster, writing `.in.png` / `.out.svg` / `.out.png` / `.diff.png` (heatmap) next to each
input. This is the tuning loop: change a constant, re-bench VM's sample SVGs, compare
meanΔE / >JND% / node counts against ground truth.

Scope limit of that harness (recorded; no code fix here): `SvgReader` parses only flat
filled `path` elements and skips `fill="none"` — stroked centerline paths are dropped. A
stored showcase PNG, a CLI re-render, or a `vecto bench` round trip that goes through
`SvgReader` is therefore unreliable for stroke fidelity. Validating strokes requires
`Rasterizer.Render` directly on the traced document (as
`CadScanBenchmark_RecallAndPrecisionAtLeast95` does, holding recall/precision ≥ 0.95) or a
faithful independent SVG renderer.

## Invariants the tests enforce (Vecto.Tests/TracerTests.cs)
The .NET tests drive the engine through `Tracer.Trace`, the same door the app uses. Tests of single stages
(circles, junctions, scan clean-up, regions, colours, maths, odd pictures, cancelling) are Rust tests in
`engine/src/tests.rs` and `engine/src/centerline/tests.rs`.
- Planar partition: Σ region areas == opaque pixel count (exact in polygon mode,
  ≤0.5% in curve mode; boundary shifts cancel between neighbors).
- Corners of axis-aligned rectangles stay exact lattice points in both modes.
- A circle r=90 fits in ≤16 cubics with ≤1.6 px radial error.
- Same input + seed → byte-identical SVG; output is culture-invariant (de-DE guard).
- An anti-aliased axis-aligned box with sub-pixel borders traces to exactly 4 lines that
  are *exactly* horizontal/vertical (1e-6) at the encoded sub-pixel positions (±0.2 px).

VEC143 fragmented hatch members (`centerline/hatch.rs` · `propose`, LineArt local path only): a
one-pixel source width step leaves no ridge local maximum, so a drawn line can trace as crumb,
main chain and crumb, and the main chain alone can miss the unchanged length gate
(`LONG_FACTOR` × global median). A chain at least `LONG_FACTOR` × its own width, straight within
1.5 px and uniform (`UNIFORM_LOW/HIGH`) walks source cross-sections along its axis; the walk
ends at paper, a solid, a wall or a crossing because the section leaves the uniform band. The
measured span must itself pass the length gate and reach `MIN_ASPECT` (12) own widths. It is
then recovered only inside a regular parallel family: same direction (`ANGLE_TOL_DEG` 1°),
width within 0.75–1.33×, span within `SPAN_TOL` (30 %), overlapping at least half, adjacent
gaps within `PITCH_TOL` (12 %) of the nearest gap, pitch at least 2.5 widths, at least
`TEXT_PEER_MIN` (4) members of which at least two passed admission independently. More than
`MAX_MEMBERS` (256) straight candidates in a component keeps every fill. Ends grow into the
component's own ink (same limit as chain tips); a line already emitted is never redrawn; the
existing angle, junction and ink-release passes then run unchanged.
VEC146: family overlap and deduplication align the peer signed walk interval to the seed
direction: a negative direction dot product maps `[Lo,Hi]` to `[-Hi,-Lo]`, including the
near-vertical PCA seam. Source walks, endpoints and family thresholds are unchanged.

VEC147/149/151 junction-split chain weld (`centerline/local.rs` · `weld_split_chains`, LineArt local
path only, before arc recovery and admission): a stem terminating on a line raises the distance
transform on the line's axis, so the ridge drops there and the line traces as facing fragments.
Two facing chain ends weld when the gap is at most 2 × global median; both end pieces (2 × median
pixels) are thin, long enough for a straightness test (`STRAIGHT_MIN_POINTS`) and pass the
residual and bow gates; they are collinear within `MERGE_ANGLE_DEG` and laterally within
`line_tol`; a third open chain of at least half the admission length ends transversely within
2 × median of the gap; and every half-step of the chord is this component's ink whose cross
section stays uniform or, for at most 2 × line width, keeps the line's half band on one side.
Far ends may not touch (no ring). The first weldable sorted end pair wins and the scan restarts,
so the result is deterministic. A solid, a perpendicular crossing and paper fail the walk;
a short walk beside an oblique through-line of similar width can pass (one such weld on the
frozen real scan keeps the through-line intact).
Endpoint limit: a weld never moves the merged chain's outer ends. The frozen 600-DPI
`V91-housing-bottom` becomes one straight line with truth coverage 1.0 but stays not two-anchor:
fitted ends are about 8 px inside the theoretical corner axes. The source corners are butt
joints, so a round cap at those axes would paint paper; the grader and tolerances are unchanged.

VEC114 local junction finishing (`centerline/junctions.rs` · `repair`): after legacy final
snapping, before local ink release, spatially indexed same-component painted
line/circle bands may shorten finite local line endpoints to their centerline.
Original component cross-sections and the complete removed centerline interval
must support the join; parallel, foreign, unsupported and crossing ends stay.
Accepted circle proposals retain their measured geometry and source identity.

Local analytic arc endpoints use source tangent-side cross-sections beyond the join,
with observation reach `max(6 × width, 3 × sqrt(radius × width))`. At least 12 of
17 sections must fit a straight centreline (0.75 px residual); isolated remote
branch sections may be omitted, but the attachment must contain continuous source
ink. Tangent estimates require a coherent central population (interquartile spread
≤2 px along the circle). Only a verified tangent permits a width-long endpoint
section contaminated by the attachment; interior gaps retain the strict section
check. Output angles use `math.rs`. Final curved ownership releases only the painted
half-width, retaining boundary source ink as fill instead of using the straight
line's extra 0.5 px release margin. Anchors: `centerline/arcs.rs` · `recover`,
`centerline/local.rs` · `release_ink`.

VEC122 local curve ownership retains the half-pixel raster release margin in
curve interiors and closed loops. Beyond an open curved endpoint's tangent
plane, only the painted half-width round cap releases source ink. Tangent
recovery targets advance from the source-supported trimmed seed angle unless
the seed already overruns into the verified straight attachment: backward
correction requires the overrun centerline to remain in that painted side and
no distinct circular section four widths beyond the foot. Crossing-contaminated
sections may retain source fill rather than claim a complete arc. The four-width
probe is a local heuristic: a genuine circular continuation can still overlap
the straight band at that distance, so a failed uniform section does not prove
that the circle ends at the fitted foot. Such continuation can remain editable
only as source fill; the backward guard does not guarantee a complete analytic
arc across this join. A farther probe alone also leaves the intervening
nonuniform sections unsupported by the current sweep validation.

VEC133 whole-primitive continuation: at a verified tangent end, the arc may
continue through the merged arc+line band. Up to three circle hypotheses (the
accepted fit; radial midpoints of the near arc with and without its last
`sqrt(2 × radius × width)` px, where the coincident side biases sections) each
get up to three refits that include the far run. The walk along the circle
(≤90°, ≤4096 half-pixel steps) passes thin coincident sections, then a painted
band (centreline ±0.4 width inked; radial ink run ≤2.2 × width + 1, each side
≤2 × width + 1; at most `3 × sqrt(2 × radius × width)` px), and takes the last
thin centred run before paper; a contaminated tail ≤1 width still ends it. Accept
only a far run ≥3 × width with ≥2 × width midpoint samples, all near and far
midpoints within 1.5 px of the refit circle (centre/radius ≤3 px from the
accepted fit), invented paper ≤1% of the added sweep's band samples, and newly
explained far ink − 2 × invented ≥ 10 × width. Bridged intervals replace the thin
section requirement with an inked centreline in sweep validation. Gaps, walls,
transverse crossings, parallel sides, different radii and tangent stops keep
fill. Anchors: `centerline/arcs.rs` · `go_on` / `attempt` / `far_run` / `painted`.
VEC134 ownership: a walk that ends still thin at its bound keeps stepping thin
sections on the confirmed circle to its own source end (total sweep ≤1.85π).
After a bridged arc is accepted, any open ridge chain lying wholly inside its
sweep, every pixel ≤1 width from the circle and at least half ≤width/2, is owned
by that arc, so the far ridge never becomes a second overlapping curve. The
straight side's ridge leaves the band and keeps its stroke; different radii
(off-centre >width/2 for most of the chain) and unbridged arcs are untouched.

VEC126 filled-wall cap fitting retains editable finite anchors unless outward
round-cap paint exceeds a two-pixel same-component source envelope (combined
raster-boundary and fitted-centerline uncertainty). The tested cap footprint
includes its half-pixel edge coverage. Only ends with long transverse filled-wall
support and continuous inward source ink qualify; open ends remain unchanged.
Search advances inward in quarter-pixel steps and accepts the first supported
position, bounded by the original half-width. Released source ownership is still
computed after final geometry, preserving uncovered filled-wall ink. Nonfinite
lengths/widths are rejected. Anchor: the second half of
`centerline/junctions.rs` · `repair`.

VEC140 attached side (`centerline/sides.rs` · `recover`): only for an accepted arc holding a
VEC133 bridge, the merged band's straight side is explained as the other half of a
line+arc union. Hypotheses come from source ink beyond the arc band (seeds within
one `sqrt(2rw)` of the bridge; 8-connected flood bounded by `2^14` px and
`max(3·sqrt(2rw), 16w)` around it; at most 4 clusters; `2^21` samples per arc). The
pixels at least `1.5w` from the circle give a principal direction (variance ratio
≥ 9, ≥ `4w²` px), refined over three passes on thin centred cross-sections followed
to the run's remote end (≥ 90 % sections, deviation ≤ 0.85 px, 10th–90th percentile
widths within `max(2, 15 %)`, run ≥ `max(minLen, 8w)`). The walk back toward the
arc requires painted centre and `±(w/2−1)` edges; paper or ink beside the band that
is neither side nor arc rejects it. The near end is the walk's end clamped to the
earlier of the line's backward circle crossing (else its foot) and the last ink
outside the arc band, and must touch the arc band with a crossing of at most about
25°. A tapering round end stops one half-width before its tip; a butt end at its
last full section. ≤ 1 % of the band may be paper. A ridge running along the side
and on past what the union explains rejects it, so nothing is retraced; otherwise
all ridges inside the union are owned and the side is one two-anchor stroke.
Rejected sides leave chains and fill exactly as they were. `rationalize_angles`
still applies, so the direction is the drafting angle within its 1.5° grid snap.
