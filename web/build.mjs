// Builds the engine for the browser and puts everything into one page that needs no server:
//   node web/build.mjs        ->  web/dist/vecto.html
import { execFileSync } from 'node:child_process';
import { existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { homedir } from 'node:os';
import { join } from 'node:path';

const web = import.meta.dirname;
const root = join(web, '..');
const target = 'wasm32-unknown-unknown';
const home = join(process.env.CARGO_HOME ?? join(homedir(), '.cargo'), 'bin', process.platform === 'win32' ? 'cargo.exe' : 'cargo');
try {
  execFileSync(existsSync(home) ? home : 'cargo', ['build', '--release', '--locked', '--lib', '--target', target], { cwd: join(root, 'engine'), stdio: 'inherit' });
} catch {
  console.error(`The engine did not build. It needs Rust and, once, "rustup target add ${target}".`);
  process.exit(1);
}

const read = (...path) => readFileSync(join(...path));
const parts = {
  ICON: 'data:image/png;base64,' + read(root, 'assets/msix/Square44x44Logo.png').toString('base64'),
  WORKER: read(web, 'worker.js').toString(),
  PAGE: read(web, 'page.js').toString(),
  ENGINE: read(root, 'engine/target', target, 'release/vecto_engine.wasm').toString('base64'),
};
const page = read(web, 'index.html').toString().replace(/__(ICON|WORKER|PAGE|ENGINE)__/g, (_, part) => parts[part]);
mkdirSync(join(web, 'dist'), { recursive: true });
writeFileSync(join(web, 'dist/vecto.html'), page);
console.log(`web/dist/vecto.html: ${Math.round(page.length / 1024)} KB`);
