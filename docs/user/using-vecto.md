# Using the app

![The Vecto app tracing a colourful landscape badge: the original image on the left, the vector result on the right, with the palette, style and detail settings](../../assets/readme/app.png)

1. **Drop in an image.** Open a file, drag it in or paste with Ctrl + V. PNG, JPG, BMP and GIF work, and transparency
   is kept. You can also open images with Vecto from File Explorer; they
   land in the window that is already open.
2. **Watch it trace.** The vector appears next to the original, with synced zoom and pan. Adjust colors, style or
   detail and it traces again instantly.
3. **Take your SVG.** Save it as a file or copy it to the clipboard, then paste it into Figma, Illustrator, Inkscape,
   Affinity or your cutting software. You can also export the traced result as a PNG.

## What you see

- **Side-by-side compare:** the original on the left, the result on the right, zoomed and panned together.
- **Views of the result:** the vector itself, the segmentation (which pixels went to which color), and the nodes view,
  which draws every path outline with its nodes.
- **Palette swatches:** the colors Vecto found in the image.
- **Help** (or F1): three short pages on what Vecto does and how to begin. They open by themselves on the very first
  start.
- **Tips:** a small picture (under 256 px on a side) gets a tip to use a bigger version. A picture with color fades
  gets a note when they come out as bands: because a fixed number of colors is set, or because they are too irregular
  for a gradient. One line in the status bar; the result never changes.

## Settings

- **Colors:** automatic, or a fixed number of colors.
- **Style:** auto, crisp, blended or photo.
- **Detail:** low, medium or high.

Vecto remembers your last settings; see [Install](install.md#where-your-settings-live).

## Speed

A 512 px picture traces in about 0.06 seconds and a 12-megapixel one in about 1.7 seconds on a 16-core PC, so you can
tune by eye.

For what works best, see [Best results](best-results.md).
