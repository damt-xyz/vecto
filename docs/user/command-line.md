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
vecto bench original.svg --scale 2                # round-trip quality benchmark vs the original vector
vecto samples out/                                # write test images
```

## Commands

| Command | What it does |
|---|---|
| `vecto trace <images...> [options]` | Vectorize images (also `vecto <image>`). Wildcards work. |
| `vecto samples [dir]` | Write procedural test images. |
| `vecto render <svg> [-o png] [--scale s]` | Rasterize an SVG made of M/L/H/V/C/Z paths. |
| `vecto bench <svg...> [--scale s] [--out-dir d] [trace options]` | Ground-truth round trip: rasterize the original vector, trace it and compare the result. |
| `vecto --version` | Print the version. |

## Trace options

| Option | Meaning |
|---|---|
| `-o, --out <file>` | Output SVG path, single input only (default: the input name with `.svg`) |
| `--out-dir <dir>` | Output folder for batches (default: next to each input) |
| `--colors <n\|auto>` | Fixed palette size, or automatic (default `auto`) |
| `--max-colors <n>` | Cap for the automatic palette (default 16) |
| `--detail <level>` | `low`, `medium` or `high` (default `medium`) |
| `--style <style>` | `auto`, `crisp`, `blended` or `photo` (default `auto`) |
| `--polygons` | Skip curve fitting and write simplified polygons |
| `--epsilon <px>` | Polygon simplification tolerance (0 = exact pixel lattice) |
| `--seed <n>` | Random seed for palette clustering (default 1) |
| `--seg-png <file>` | Also write the segmentation as a PNG (single input only) |
| `--check` | Verify the planar partition: region areas must tile the canvas. Failures give exit code 2. |
| `--stats` | Print the resolved parameters and stage timings |
