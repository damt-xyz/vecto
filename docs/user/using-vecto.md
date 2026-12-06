# Using the app

![The Vecto app tracing a colourful landscape badge: the original image on the left, the vector result on the right, with the palette, style and detail settings](../../assets/readme/app.png)

1. **Drop in an image.** Open a file, drag it in or paste with Ctrl + V. PNG, JPG, BMP and GIF work, and transparency
   is kept. You can also open images with Vecto from File Explorer.
2. **Watch it trace.** The vector appears next to the original, with synced zoom and pan. Adjust colors, style or
   detail and it traces again instantly.
3. **Take your SVG.** Save it as a file or copy it to the clipboard, then paste it into Figma, Illustrator, Inkscape,
   Affinity or your cutting software. You can also export the traced result as a PNG.

## What you see

- **Side-by-side compare:** the original on the left, the result on the right, zoomed and panned together.
- **Views of the result:** the vector itself, the segmentation (which pixels went to which color), and the nodes view,
  which draws every path outline with its nodes.
- **Palette swatches:** the colors Vecto found in the image.
- **Tips:** a small picture (under 256 px on a side) gets a tip to use a bigger version, and a picture with smooth
  color fades gets a note that fades come out as bands of color. One line in the status bar; the result never
  changes.

## Settings

- **Colors:** automatic, or a fixed number of colors.
- **Style:** auto, crisp, blended or photo.
- **Detail:** low, medium or high.

Vecto remembers your last settings; see [Install](install.md#where-your-settings-live).

## Speed

A 250 px logo traces in about 60 ms, and a 4K photo is posterized in about 4.5 s, so you can tune by eye.

For what works best, see [Best results](best-results.md).
