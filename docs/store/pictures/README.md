# Store pictures

| File | What it does |
|---|---|
| `slides.html` | All eight pictures: `?s=1` to `?s=8`, `&l=de` for the language. Positions and colors are here; headlines get smaller until they fit. |
| `prepare.py` | Fills the folder `work`: traces Vecto's examples on the spot, takes the texts from `../listing` and the app, draws the cloud. |
| `draw.mjs` | Draws the pictures with Edge. |
| `cloud.py` | The crossed-out cloud, from Eqho. |

You need a Release build of the solution, Node, Python with `pillow` and `numpy`, Edge, and the font Inter.

```powershell
$env:VECTO_LANGUAGES = "en,de"; $env:VECTO_PICTURES = "C:\some\folder"   # the app's window in these languages
Start-Process Vecto.App\bin\Release\net8.0-windows\Vecto.exe --smoke -Wait
py docs/store/pictures/prepare.py C:\some\folder
node docs/store/pictures/draw.mjs C:\another\folder en,de                # or: all
```

All 200 take a few minutes.
