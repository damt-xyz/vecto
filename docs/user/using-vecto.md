# Using the app

![The Vecto app with a sunset picture: the original on the left of the divider, the drawing on the right, and the settings beside it](../../assets/readme/app.png)

1. **Drop in a picture,** or several. Open a file, drag it in or paste it with Ctrl + V. You can also drag a picture straight out of a web
   browser. PNG, JPG, WebP, BMP, GIF, TIFF and PDF work, and transparency is kept. You can also open pictures with Vecto from File Explorer; they land in the window that is
   already open. No picture at hand? Try one of the four examples.
2. **Look at the result.** Pull the divider across the picture to compare the original with the drawing. Change a setting
   and it traces again.
3. **Take it with you.** Choose SVG, PNG, PDF, EPS or DXF and press **Export**, or press **Copy** and paste it into Word, PowerPoint, Figma,
   Illustrator, Inkscape, Affinity or your cutting software.

## What you see

| View | Key | Shows |
|---|---|---|
| Compare | 1 | original and drawing behind a divider |
| Side by side | 2 | both, zoomed and moved together |
| Result | 3 | the drawing alone |
| Outlines | 4 | every line and point of the drawing |

- **Zoom** with the mouse wheel, **move** by dragging, **0** or a click on the percentage fits the picture into the window.
  Hold the **space bar** to see the original.
- **Light or dark:** the half circle at the top right. Until you use it, Vecto follows Windows.
- **Language:** the globe at the top right. Vecto speaks 25 languages and starts in the one Windows uses.
- **Tour** (the question mark, or F1): a walk of about a minute through the window, in which you try everything once. It
  opens by itself on the very first start. When it is over, all settings are as they were before.
- **Tips** appear under the colors when something would make this picture come out better, for example a larger version
  of a small picture, or "Line drawing" for a plan.

## Settings

- **What kind of picture is it?** Vecto can decide. *Logo, drawing* is for shapes with soft edges, *Pixel art* keeps every
  pixel a square, *Line drawing* turns lines into real lines (plans, technical drawings, patents), *Photo* gives a
  poster.
- **Detail:** simple, balanced or fine.
- **Colors:** automatic, or a number from 2 to 32.

## Size

Under the file types you see how large the drawing comes out. Type a width or a height, the other side follows; *mm*, *cm* and
*in* are real sizes that cutters, printers and CAD programs use. A real size stays for the next pictures, a number of
pixels is for this one. An empty box brings back the size of the picture.

- **Cut off the empty edge** (under Background, when there is one) makes the file end where the drawing ends. Then *100 mm* is
  the width of the drawing itself.
- **PNG:** pixels are exactly what you type, up to 20,000 on the longer side, with sharp edges at every size. With a real size
  it has 300 pixels per inch; the number is written below.
- **DXF** is in millimeters, or in inches when you chose *in*. Some programs ask when they open the file.

## Light lines between shapes

Browsers and many other programs show a hair-thin light line where two shapes meet, although the shapes touch exactly. With
**No light lines between shapes** Vecto puts a thin line in the same color under each shared border, and they are gone. In an
SVG they are one group called *under-the-edges* at the very bottom, which you can delete.

Leave it off for cutting machines: they would follow these lines. With a size in *mm*, *cm* or *in* it is off unless you turn it
on.

## Into other programs

**Copy** puts the drawing on the clipboard as a graphic. In Word and PowerPoint it can be enlarged without getting blurred, and *Convert to
Shape* there makes it editable. You can also drag the **Export** button into a folder, a mail or another program: it takes the file
type you have chosen.

## Several pictures

Drop or choose several pictures, or drop a folder. The first one opens: choose your settings with it. The arrows at the bottom
left (or Page up and Page down) show the others. **Export all** writes one file for each into a folder you choose, with the
settings you see and the file type you picked. Colors you change belong to the picture you change them in. Existing files are
never replaced; a second *logo* becomes *logo (2)*.

A PDF with several pages is several pictures: go through the pages with the arrows, and **Export all** makes one file of each.

## Changing colors

- **Transparent background:** tick **Make it transparent**. If the same color also lies inside the drawing, for example in
  the hole of an O, Vecto asks whether that should go as well.
- **One color:** point at it to see where it is, click it to change it. Make it one of the other colors, choose a new one,
  type its number (#rrggbb), or **Remove** it. Shapes that touch and get the same color become one shape.
- **One area:** click it in the drawing, then choose *This area* or *All of this color*.
- **Undo** or Ctrl + Z takes back one change at a time, **Original colors** all of them. Your changes stay when you try other
  settings, and end when you open another picture.

Vecto remembers your last settings; see [Install](install.md#where-your-settings-live).

## Pictures a day (Microsoft Store version)

Without paying you can export or copy 10 different pictures a day; how many are left is written under the export button. The
same picture again, in another format or with other settings, does not count, and neither do the four examples. The
download from GitHub has no limit.

## Speed

A 512 px picture traces in about 0.02 seconds and a 12-megapixel one in about 1.5 seconds on a 16-core PC, so you can
tune by eye.

For what works best, see [Best results](best-results.md).
