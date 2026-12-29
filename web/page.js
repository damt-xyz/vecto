'use strict';
const $ = (id) => document.getElementById(id);
const STAGES = ['Finding the colours', 'Finding the shapes', 'Finding the shapes', 'Drawing the outlines', 'Smoothing the curves', 'Finishing'];
const MAX_PIXELS = 40e6;

// ------------------------------------------------------------------------------------- engine

const bytes = Uint8Array.from(atob($('engine').textContent), (c) => c.charCodeAt(0));
const workerUrl = URL.createObjectURL(new Blob([$('worker-source').textContent], { type: 'text/javascript' }));
const compiled = WebAssembly.compile(bytes);
let worker = null;

/** Traces the open picture with the chosen options. A newer trace replaces a running one. */
async function trace() {
  if (!picture) return;
  worker?.terminate();
  const mine = (worker = new Worker(workerUrl));
  const { pixels, width, height } = picture;
  const job = { pixels, width, height, style: +$('style').value, detail: +$('detail').value, colors: +$('colors').value };
  const started = performance.now();
  $('note').textContent = '';
  // a quick trace needs no progress bar
  const show = setTimeout(() => ($('busy').hidden = false), 250);
  progress(0, 0);
  mine.onmessage = ({ data }) => {
    if (mine !== worker) return;
    if ('stage' in data) return progress(data.stage, data.done);
    clearTimeout(show);
    $('busy').hidden = true;
    mine.terminate();
    worker = null;
    if (data.failed) {
      return ($('note').textContent = data.failed === 'memory' ? 'This picture needs more memory than the browser gives. Make it smaller.' : 'That did not work: ' + data.failed);
    }
    finished(data, performance.now() - started);
  };
  try {
    mine.postMessage({ ...job, engine: await compiled });
  } catch {
    mine.postMessage({ ...job, engine: bytes }); // some browsers do not pass compiled modules on
  }
}

function progress(stage, done) {
  $('stage').textContent = STAGES[stage] ?? '';
  $('busy').style.setProperty('--done', done);
}

// ------------------------------------------------------------------------------------ picture

let picture = null;
let drawing = null;

async function open(blob, name) {
  let image;
  try {
    image = await createImageBitmap(blob);
  } catch {
    return problem('This browser cannot open that file as a picture.');
  }
  const { width, height } = image;
  if (width * height > MAX_PIXELS) return problem(`That picture is too large for a browser tab (${width} × ${height}). The Windows app can trace it.`);
  const canvas = new OffscreenCanvas(width, height);
  const context = canvas.getContext('2d', { willReadFrequently: true });
  context.drawImage(image, 0, 0);
  picture = { pixels: context.getImageData(0, 0, width, height).data, width, height, name: name.replace(/\.[^.]*$/, '') || 'picture' };
  drawing = null;
  $('copy').disabled = $('save').disabled = true;
  $('facts').textContent = '';
  $('palette').replaceChildren();
  $('after').removeAttribute('src');
  setSource($('before'), blob);
  $('name').textContent = `${name} · ${width} × ${height}`;
  $('start').hidden = true;
  $('view').hidden = $('tools').hidden = false;
  place(0.5);
  fit();
  trace();
}

function problem(text) {
  if (picture) return ($('note').textContent = text);
  $('problem').textContent = text;
  $('problem').hidden = false;
}

function setSource(img, blob) {
  if (img.src) URL.revokeObjectURL(img.src);
  img.src = URL.createObjectURL(blob);
}

function finished({ svg, palette, regions, nodes }, ms) {
  drawing = new Blob([svg], { type: 'image/svg+xml' });
  setSource($('after'), drawing);
  $('copy').disabled = $('save').disabled = false;
  const count = (n, one, many) => `${n.toLocaleString('en')} ${n === 1 ? one : many}`;
  const size = svg.length < 1e6 ? `${Math.max(1, Math.round(svg.length / 1024))} KB` : `${(svg.length / 1048576).toFixed(1)} MB`;
  $('facts').textContent = `${count(regions, 'shape', 'shapes')} · ${count(nodes, 'point', 'points')} · ${size} · ${(ms / 1000).toFixed(1)} s`;
  $('palette').replaceChildren(...Array.from({ length: palette.length / 4 }, (_, i) => {
    const [r, g, b, gradient] = palette.subarray(i * 4, i * 4 + 4);
    const hex = '#' + [r, g, b].map((v) => v.toString(16).padStart(2, '0')).join('');
    const chip = document.createElement('button');
    chip.style.background = hex;
    chip.title = chip.ariaLabel = gradient ? `Gradient, ${hex} on average` : hex;
    chip.onclick = () => copyText(hex);
    return chip;
  }));
}

async function copyText(text) {
  try {
    await navigator.clipboard.writeText(text);
  } catch {
    $('note').textContent = 'The browser did not allow copying.';
  }
}

$('save').onclick = () => {
  const link = document.createElement('a');
  link.href = $('after').src;
  link.download = picture.name + '.svg';
  link.click();
};
$('copy').onclick = async () => {
  await copyText(await drawing.text());
  $('copy').textContent = 'Copied';
  setTimeout(() => ($('copy').textContent = 'Copy SVG'), 1500);
};

for (let n = 2; n <= 32; n += n < 12 ? 1 : 4) $('colors').add(new Option(n, n));
for (const id of ['style', 'detail', 'colors']) $(id).onchange = trace;

$('open').onclick = $('drop').onclick = () => $('file').click();
$('file').onchange = ({ target }) => {
  if (target.files[0]) open(target.files[0], target.files[0].name);
  target.value = '';
};
addEventListener('paste', (e) => {
  const file = [...e.clipboardData.files].find((f) => f.type.startsWith('image/'));
  if (file) open(file, file.name || 'pasted.png');
});
addEventListener('dragover', (e) => {
  e.preventDefault();
  document.body.classList.add('over');
});
addEventListener('dragleave', (e) => e.relatedTarget || document.body.classList.remove('over'));
addEventListener('drop', (e) => {
  e.preventDefault();
  document.body.classList.remove('over');
  const file = e.dataTransfer.files[0];
  if (file) open(file, file.name);
});

/** A small landscape with a gradient, thin lines and lettering, drawn on the spot. */
$('example').onclick = async () => {
  const canvas = new OffscreenCanvas(960, 640);
  const c = canvas.getContext('2d');
  const sky = c.createLinearGradient(0, 0, 0, 470);
  sky.addColorStop(0, '#1b2a6b');
  sky.addColorStop(0.6, '#e4577a');
  sky.addColorStop(1, '#ffb86b');
  c.fillStyle = sky;
  c.fillRect(0, 0, 960, 640);
  const fill = (color, draw) => {
    c.fillStyle = color;
    c.beginPath();
    draw();
    c.fill();
  };
  fill('#fff3d6', () => c.arc(650, 330, 78, 0, 7));
  fill('#4b2a6e', () => { c.moveTo(0, 470); c.lineTo(190, 250); c.lineTo(330, 400); c.lineTo(480, 210); c.lineTo(740, 480); c.lineTo(860, 380); c.lineTo(960, 460); c.lineTo(960, 640); c.lineTo(0, 640); });
  fill('#f7e9ff', () => { c.moveTo(480, 210); c.lineTo(537, 269); c.lineTo(500, 258); c.lineTo(476, 280); c.lineTo(449, 250); });
  fill('#2a1a4a', () => { c.moveTo(0, 530); c.bezierCurveTo(240, 440, 420, 600, 640, 520); c.bezierCurveTo(780, 470, 880, 520, 960, 500); c.lineTo(960, 640); c.lineTo(0, 640); });
  c.strokeStyle = '#2a1a4a';
  c.lineWidth = 4;
  c.lineCap = 'round';
  for (const [x, y, s] of [[300, 140, 1], [350, 175, 0.7], [250, 185, 0.6]]) {
    c.beginPath();
    c.moveTo(x - 26 * s, y - 8 * s);
    c.quadraticCurveTo(x - 10 * s, y - 14 * s, x, y);
    c.quadraticCurveTo(x + 10 * s, y - 14 * s, x + 26 * s, y - 8 * s);
    c.stroke();
  }
  c.fillStyle = '#ffd9a0';
  c.font = '700 44px "Segoe UI", system-ui, sans-serif';
  c.fillText('Pixels in, curves out', 48, 600);
  open(await canvas.convertToBlob(), 'example.png');
};

// --------------------------------------------------------------------------------- the two views

let zoom = 1;
let left = 0;
let top_ = 0;
let split = 0.5;

function draw() {
  const sheet = $('sheet');
  sheet.style.cssText = `left:${left}px;top:${top_}px;width:${picture.width * zoom}px;height:${picture.height * zoom}px`;
  sheet.classList.toggle('near', zoom * devicePixelRatio >= 2);
  // the divider belongs to the window, so it stays put while the picture moves
  const x = split * $('view').clientWidth;
  const at = Math.min(Math.max((x - left) / (picture.width * zoom), 0), 1) * 100;
  $('before').style.clipPath = `inset(0 ${100 - at}% 0 0)`;
  $('after').style.clipPath = `inset(0 0 0 ${at}%)`;
  $('split').style.left = x + 'px';
  $('percent').textContent = Math.round(zoom * 100) + '%';
}

function fit() {
  const { clientWidth: w, clientHeight: h } = $('view');
  zoom = Math.min((w - 40) / picture.width, (h - 40) / picture.height, 8);
  left = (w - picture.width * zoom) / 2;
  top_ = (h - picture.height * zoom) / 2;
  draw();
}

function zoomAt(factor, x = $('view').clientWidth / 2, y = $('view').clientHeight / 2) {
  const to = Math.min(Math.max(zoom * factor, 0.02), 64);
  left = x - ((x - left) * to) / zoom;
  top_ = y - ((y - top_) * to) / zoom;
  zoom = to;
  draw();
}

function place(share) {
  split = Math.min(Math.max(share, 0), 1);
  $('split').ariaValueNow = Math.round(split * 100);
  if (picture) draw();
}

const pointers = new Map();
$('view').onpointerdown = (e) => {
  if (e.target.closest('.zoom')) return;
  $('view').setPointerCapture(e.pointerId);
  pointers.set(e.pointerId, { x: e.clientX, y: e.clientY, split: e.target === $('split') });
  $('view').classList.toggle('drag', e.target !== $('split'));
};
$('view').onpointermove = (e) => {
  const from = pointers.get(e.pointerId);
  if (!from) return;
  const box = $('view').getBoundingClientRect();
  const to = { ...from, x: e.clientX, y: e.clientY };
  const other = [...pointers].find(([id]) => id !== e.pointerId)?.[1];
  pointers.set(e.pointerId, to);
  if (from.split) return place((e.clientX - box.left) / box.width);
  if (other && !other.split) {
    const gap = (p) => Math.hypot(p.x - other.x, p.y - other.y) || 1;
    return zoomAt(gap(to) / gap(from), (to.x + other.x) / 2 - box.left, (to.y + other.y) / 2 - box.top);
  }
  left += to.x - from.x;
  top_ += to.y - from.y;
  draw();
};
$('view').onpointerup = $('view').onpointercancel = (e) => {
  pointers.delete(e.pointerId);
  $('view').classList.remove('drag');
};
$('view').addEventListener('wheel', (e) => {
  e.preventDefault();
  const box = $('view').getBoundingClientRect();
  zoomAt(Math.exp(-e.deltaY * (e.deltaMode ? 0.05 : 0.0015)), e.clientX - box.left, e.clientY - box.top);
}, { passive: false });
$('split').onkeydown = (e) => {
  const step = { ArrowLeft: -0.02, ArrowRight: 0.02, Home: -1, End: 1 }[e.key];
  if (step) {
    e.preventDefault();
    place(split + step);
  }
};
$('in').onclick = () => zoomAt(1.5);
$('out').onclick = () => zoomAt(1 / 1.5);
$('percent').onclick = fit;
addEventListener('resize', () => picture && fit());
