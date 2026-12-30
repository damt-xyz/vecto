// node draw.mjs <out folder> [languages, "en,de" or "all"] [pictures, "1,2,3"] [scale, 2 = 3840x2160]: draws slides.html with Edge.
import { execFile } from 'node:child_process';
import { existsSync, mkdirSync, mkdtempSync, readdirSync, rmSync, statSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

const here = dirname(fileURLToPath(import.meta.url));
const [out, which = 'en', list = '1,2,3,4,5,6,7,8', scale = '2'] = process.argv.slice(2);
const languages = which === 'all' ? readdirSync(join(here, '../listing')).filter((f) => f.endsWith('.md')).map((f) => f.slice(0, -3)) : which.split(',');
const edge = ['C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe', 'C:/Program Files/Microsoft/Edge/Application/msedge.exe'].find(existsSync);
const page = pathToFileURL(join(here, 'slides.html')).href;
const jobs = languages.flatMap((l) => list.split(',').map((n) => [l, n]));
let failed = 0;
const work = async () => {
  const profile = mkdtempSync(join(tmpdir(), 'vecto-slides-'));
  for (let job = jobs.shift(); job; job = jobs.shift()) {
    const [l, n] = job;
    mkdirSync(join(out, l), { recursive: true });
    const file = join(out, l, `vecto-store-${n}.png`);
    rmSync(file, { force: true });
    await new Promise((done) => execFile(edge, ['--headless=new', '--disable-gpu', '--hide-scrollbars', '--allow-file-access-from-files', `--user-data-dir=${profile}`, '--window-size=1920,1080',
      `--force-device-scale-factor=${scale}`, '--virtual-time-budget=4000', `--screenshot=${file}`, `${page}?s=${n}&l=${l}`], { timeout: 60000 }, done));
    if (!existsSync(file) || statSync(file).size < 20000) { failed += 1; console.error(`${l} ${n}: not drawn`); }
  }
  try { rmSync(profile, { recursive: true, force: true }); } catch { /* Edge may still hold it */ }
};
await Promise.all(Array.from({ length: Math.min(5, jobs.length) }, work));
process.exitCode = failed ? 1 : 0;
