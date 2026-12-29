// Traces one picture and is then ended by the page: that also is how a trace is cancelled, and the
// only way to give WebAssembly memory back.
onmessage = async ({ data: { engine, pixels, width, height, style, detail, colors } }) => {
  try {
    const page = { progress: (stage, done) => postMessage({ stage, done }) };
    const made = await WebAssembly.instantiate(engine, { page });
    const { exports: e } = made.instance ?? made; // bytes give both a module and an instance
    const at = e.vecto_pixels(width, height);
    if (!at) throw new RangeError();
    new Uint8Array(e.memory.buffer, at, pixels.length).set(pixels);
    const drawing = e.vecto_draw(at, width, height, style, detail, colors, 1);
    if (!drawing) throw new RangeError();
    const [svg, length, regions, nodes, palette, count] = new Uint32Array(e.memory.buffer, drawing, 6);
    postMessage({
      svg: new Uint8Array(e.memory.buffer, svg, length).slice(),
      palette: new Uint8Array(e.memory.buffer, palette, count * 4).slice(),
      regions, nodes,
    });
  } catch (error) {
    // the engine stops with a trap when the tab's memory is used up
    postMessage({ failed: error instanceof RangeError || error instanceof WebAssembly.RuntimeError ? 'memory' : String(error) });
  }
};
