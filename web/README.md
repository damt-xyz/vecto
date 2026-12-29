# Vecto in the browser

An experiment: the tracing engine (`engine/`) compiled to WebAssembly, in one page that needs no server. Drop, paste or
open a picture, compare it with the drawing, download or copy the SVG. The picture never leaves the tab.

```bash
rustup target add wasm32-unknown-unknown   # once
node web/build.mjs                         # writes web/dist/vecto.html
```

Open `web/dist/vecto.html` with a double click. It is not deployed anywhere.

- `index.html` page and styles, `page.js` its behaviour, `worker.js` runs the engine, `build.mjs` puts them into one file
- the engine's side of the door is `engine/src/web.rs`
- the drawing is byte for byte the one of the app for the same pixels. JPEGs can differ a little, because the browser
  decodes them itself.
- no PDF input, and no PDF or DXF output: those writers are part of the app
