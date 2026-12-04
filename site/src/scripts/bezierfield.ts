// Background motif: a few cubic Bézier curves with their control lines and handles, drifting slowly.
// Canvas 2D, transparent over the band colour, faded towards the text by a radial mask around the focus
// ([data-bf-anchor], e.g. the hero stage). Paused offscreen and in hidden tabs, at most 30 fps,
// one still frame with reduced motion. Host: data-bf="active" | "calm".

type V = [number, number];
interface Curve { p: V[]; amp: V[]; w: number[]; ph: number[] }
interface Field {
  host: HTMLElement; canvas: HTMLCanvasElement; ctx: CanvasRenderingContext2D;
  calm: boolean; visible: boolean; curves: Curve[]; rgb: string; gain: number; dpr: number;
}

// Small deterministic PRNG so every load draws the same composition.
function rng(seed: number) { return () => ((seed = (seed * 1664525 + 1013904223) >>> 0) / 4294967296); }

function makeCurves(n: number, seed: number): Curve[] {
  const r = rng(seed);
  const out: Curve[] = [];
  for (let i = 0; i < n; i++) {
    const y = 0.12 + (0.76 * (i + 0.5)) / n + (r() - 0.5) * 0.08;
    const x0 = -0.05 + r() * 0.25, x3 = 0.75 + r() * 0.3;
    const p: V[] = [
      [x0, y + (r() - 0.5) * 0.3],
      [x0 + 0.2 + r() * 0.2, y - 0.35 + r() * 0.2],
      [x3 - 0.2 - r() * 0.2, y + 0.15 + r() * 0.2],
      [x3, y + (r() - 0.5) * 0.3],
    ];
    const amp: V[] = p.map((_, k) => (k === 0 || k === 3 ? [0.01, 0.04] : [0.08, 0.14]) as V);
    out.push({ p, amp, w: p.map(() => 0.05 + r() * 0.07), ph: p.map(() => r() * Math.PI * 2) });
  }
  return out;
}

function init() {
  const hosts = Array.from(document.querySelectorAll<HTMLElement>('[data-bf]'));
  if (!hosts.length) return;
  const reduced = matchMedia('(prefers-reduced-motion: reduce)');
  const fields: Field[] = [];
  hosts.forEach((host, i) => {
    const canvas = host.querySelector<HTMLCanvasElement>('canvas.bf');
    const ctx = canvas?.getContext('2d');
    if (!canvas || !ctx) return;
    const calm = host.dataset.bf !== 'active';
    fields.push({ host, canvas, ctx, calm, visible: true, curves: makeCurves(calm ? 4 : 6, 7 + i * 31), rgb: '63,164,238', gain: 1, dpr: 1 });
  });
  if (!fields.length) return;

  const readColour = () => {
    for (const f of fields) {
      const cs = getComputedStyle(f.host);
      f.rgb = cs.getPropertyValue('--motif').trim() || '63,164,238';
      f.gain = parseFloat(cs.getPropertyValue('--motif-gain')) || 1;
    }
  };
  readColour();

  const resize = () => {
    let changed = false;
    for (const f of fields) {
      const r = f.canvas.getBoundingClientRect();
      f.dpr = Math.min(window.devicePixelRatio || 1, 1.5);
      const w = Math.max(2, Math.round(r.width * f.dpr)), h = Math.max(2, Math.round(r.height * f.dpr));
      if (f.canvas.width !== w || f.canvas.height !== h) { f.canvas.width = w; f.canvas.height = h; changed = true; }
    }
    return changed;
  };

  const focus = (f: Field): { x: number; y: number; r: number } => {
    const W = f.canvas.width, H = f.canvas.height;
    const a = f.host.querySelector<HTMLElement>('[data-bf-anchor]');
    const wide = W / f.dpr >= 1024;
    if (a) {
      const hr = f.canvas.getBoundingClientRect(), ar = a.getBoundingClientRect();
      const x = ((ar.left + ar.width / 2 - hr.left) / hr.width) * W, y = ((ar.top + ar.height / 2 - hr.top) / hr.height) * H;
      // Narrow screens stack the stage under the text: keep the field low and away from the headline.
      return { x, y, r: (wide ? 0.62 : 0.55) * Math.max(W * (wide ? 0.6 : 1), ar.height * f.dpr) };
    }
    // Calm band: a low pool along the bottom edge, below the text.
    return { x: W * 0.62, y: H * 1.1, r: Math.max(W * 0.55, H * 0.95) };
  };

  const draw = (f: Field, t: number) => {
    const { ctx, canvas } = f;
    const W = canvas.width, H = canvas.height, s = f.dpr;
    ctx.clearRect(0, 0, W, H);
    const k = (f.calm ? 0.4 : 1.2) * f.gain;
    const c = (a: number) => `rgba(${f.rgb},${(a * k).toFixed(3)})`;
    const tt = f.calm ? t * 0.6 : t;
    for (const cv of f.curves) {
      const P = cv.p.map((p, i) => [
        (p[0] + cv.amp[i][0] * Math.sin(tt * cv.w[i] * 2 + cv.ph[i])) * W,
        (p[1] + cv.amp[i][1] * Math.sin(tt * cv.w[i] * 2.6 + cv.ph[i] * 1.3)) * H,
      ]);
      ctx.lineWidth = 1.25 * s; ctx.setLineDash([]);
      ctx.strokeStyle = c(0.34);
      ctx.beginPath(); ctx.moveTo(P[0][0], P[0][1]); ctx.bezierCurveTo(P[1][0], P[1][1], P[2][0], P[2][1], P[3][0], P[3][1]); ctx.stroke();
      // Control lines
      ctx.lineWidth = 1 * s; ctx.strokeStyle = c(0.22);
      ctx.beginPath(); ctx.moveTo(P[0][0], P[0][1]); ctx.lineTo(P[1][0], P[1][1]); ctx.moveTo(P[3][0], P[3][1]); ctx.lineTo(P[2][0], P[2][1]); ctx.stroke();
      // Handles: control points as dots, anchors as small squares
      ctx.fillStyle = c(0.4);
      for (const i of [1, 2]) { ctx.beginPath(); ctx.arc(P[i][0], P[i][1], 2.6 * s, 0, Math.PI * 2); ctx.fill(); }
      ctx.strokeStyle = c(0.42); ctx.lineWidth = 1 * s;
      const q = 3.2 * s;
      for (const i of [0, 3]) ctx.strokeRect(P[i][0] - q, P[i][1] - q, q * 2, q * 2);
    }
    // Fade towards the text: keep only a soft pool around the focus.
    const fc = focus(f);
    const g = ctx.createRadialGradient(fc.x, fc.y, 0, fc.x, fc.y, fc.r);
    g.addColorStop(0, 'rgba(0,0,0,1)'); g.addColorStop(0.55, 'rgba(0,0,0,0.6)'); g.addColorStop(1, 'rgba(0,0,0,0)');
    ctx.globalCompositeOperation = 'destination-in';
    ctx.fillStyle = g; ctx.fillRect(0, 0, W, H);
    ctx.globalCompositeOperation = 'source-over';
  };

  const t0 = performance.now();
  let raf = 0, last = 0;
  const still = () => { for (const f of fields) draw(f, 14); };
  const frame = (now: number) => {
    raf = 0;
    if (document.hidden || !fields.some((f) => f.visible)) return;
    if (now - last >= 1000 / 30 - 2) {
      last = now;
      for (const f of fields) if (f.visible) draw(f, 14 + (now - t0) / 1000);
    }
    raf = requestAnimationFrame(frame);
  };
  const kick = () => {
    if (reduced.matches) { if (raf) cancelAnimationFrame(raf); raf = 0; still(); return; }
    if (!raf && !document.hidden) raf = requestAnimationFrame(frame);
  };
  const redraw = () => { const now = reduced.matches ? 14 : 14 + (performance.now() - t0) / 1000; for (const f of fields) draw(f, now); };
  const retheme = () => { readColour(); redraw(); };
  document.addEventListener('vecto-theme', retheme);
  matchMedia('(prefers-color-scheme: light)').addEventListener?.('change', retheme);
  new ResizeObserver(() => { if (resize()) redraw(); }).observe(document.documentElement);
  const io = new IntersectionObserver((es) => {
    for (const e of es) { const f = fields.find((x) => x.host === e.target); if (f) f.visible = e.isIntersecting; }
    kick();
  });
  for (const f of fields) io.observe(f.host);
  document.addEventListener('visibilitychange', kick);
  reduced.addEventListener?.('change', kick);
  resize(); redraw(); kick();
}

init();
