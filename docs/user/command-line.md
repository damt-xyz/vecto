# Command line

The `vecto` command-line tool uses the same tracing engine as the app. It comes in the Windows zip and as single
files for Linux and macOS; see [Install](install.md#github-downloads). It is deterministic: the same input always
gives the byte-identical SVG.

## Examples

```bash
vecto trace logo.png -o logo.svg --stats          # vectorize an image and print the stats
vecto trace photo.jpg --style photo --colors 24   # a photo with a larger palette
vecto trace *.png --out-dir out                   # trace a batch
vecto trace icon.png --check                      # verify the no-gaps guarantee
vecto trace scan.png --style lineart -o cad.dxf   # CAD linework (ASCII DXF R12)
vecto trace logo.png --no-background --trim --width 100mm -o cut.dxf   # for a cutter, exactly 100 mm wide
vecto trace drawing.pdf --pages 1-2 --out-dir out # trace PDF pages (rasterized at 600 DPI)
vecto bench original.svg --scale 2                # round-trip quality benchmark vs the original vector
vecto samples out/                                # write test images
```

## Commands

| Command | What it does |
|---|---|
| `vecto trace <images...> [options]` | Vectorize images (also `vecto <image>`). Wildcards work. PDF input is rasterized in memory (PDFium) and traced page by page. |
| `vecto samples [dir]` | Write procedural test images. |
| `vecto render <svg> [-o png] [--scale s]` | Rasterize an SVG made of M/L/H/V/C/Z paths. Refuses to write over its input. |
| `vecto bench <svg...> [--scale s] [--out-dir d] [trace options]` | Ground-truth round trip: rasterize the original vector, trace it and compare the result. Writes next to each input or into `--out-dir`, never over an input. |
| `vecto --version` | Print the version. |

## Trace options

| Option | Meaning |
|---|---|
| `-o, --out <file>` | Output path, single input only: `.pdf` writes a vector PDF, `.eps` an EPS, `.dxf` an ASCII DXF R12 (CAD linework), `.png` a picture, anything else SVG (default: the input name with `.svg`) |
| `--out-dir <dir>` | Output folder for batches (default: next to each input) |
| `--colors <n\|auto>` | Fixed palette size, or automatic (default `auto`) |
| `--max-colors <n>` | Cap for the automatic palette (default 32) |
| `--detail <level>` | `low`, `medium` or `high` (default `medium`) |
| `--style <style>` | `auto`, `crisp`, `blended`, `photo` or `lineart` (default `auto`) |
| `--flat` | Flat colors only: smooth fades become bands instead of gradients. A fixed `--colors` number does the same |
| `--no-background` | Leave out the color along the picture's edge, if one holds at least half of it. The same color inside the drawing stays, except between the lines of a line drawing |
| `--trim` | Cut off the empty edge around what is drawn, for example together with `--no-background` |
| `--width <size>` | How wide it comes out: `100mm`, `10cm`, `4in` or `800px`; the height follows. A PNG with a real size has 300 pixels per inch |
| `--height <size>` | The same by its height |
| `--close-seams` | SVG, PDF and EPS without the hair-thin light lines that browsers show between shapes: thin lines in the same color lie under the shared borders. Not for cutting machines, which would follow them |
| `--polygons` | Skip curve fitting and write simplified polygons |
| `--epsilon <px>` | Polygon simplification tolerance (0 = exact pixel lattice) |
| `--seed <n>` | Random seed for palette clustering (default 1) |
| `--pdf-dpi <n>` | Rasterization DPI for PDF pages (default 600) |
| `--pages <range>` | PDF pages to trace: `1`, `2-4`, comma lists (default `1`) |
| `--seg-png <file>` | Also write the segmentation as a PNG (single input only) |
| `--check` | Verify the planar partition: region areas must tile the canvas. Failures give exit code 2. |
| `--stats` | Print the resolved parameters and stage timings |

## Stats

`--stats` prints the resolved parameters, stage timings and shape counts
(chains, regions, strokes, nodes, palette) to the console — the exported
file is byte-for-byte identical with or without it.

## DXF export

**DXF export** (also in the app: Export DXF…) writes ASCII DXF R12 — the one dialect
virtually every CAD tool reads. Region outlines and holes become closed zero-width
polyline contours (R12 has no region fill — a hole is simply a second closed contour);
line-art strokes become polylines carrying the stroke width, with circular pieces as
vertex bulges and recovered full circles as CIRCLE entities where no width is attached.
Circular recovery checks the fitter’s endpoint, tangent and control construction,
recovering the intended analytic circle even when its cubic approximation differs
by more than 0.1 px at large radii. Other cubics use control-hull-bounded subdivision
and cleanup checked against all subdivision vertices (combined error ≤0.1 px).
Export fails explicitly if the bounded subdivision budget cannot meet tolerance.
With `--width` or `--height` the drawing is in millimeters, or in inches when the size was given
in inches; without one, 1 image pixel = 1 drawing unit. `$INSUNITS` says which (4, 1 or 0), as
advisory metadata: strict R12 readers ignore it, and some programs ask for the unit when they
open the file.
Colours map to the nearest standard ACI pen on one layer per palette colour
(`VECTO_0`, `VECTO_1`, …), so traces toggle per colour. The complete conventional 255-colour palette
is searched by squared RGB distance, with ties going to the lower index; ACI 7
changes between black and white with the CAD background.
