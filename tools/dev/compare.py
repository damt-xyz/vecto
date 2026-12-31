"""compare.py <old vecto.exe> <new vecto.exe> <empty folder> <pictures or folders ...> [-- options for vecto trace]

Traces pictures with two builds and says where the drawings differ, and which one is closer to the picture. For every change
of the engine: numbers first, then look at the pictures *-both.png (original | old | new).

Keep the old build before you change anything: cp -r Vecto.Cli/bin/Release/net8.0 ../vecto-before
Needs Python with pillow and numpy."""
import hashlib, subprocess, sys
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
import numpy as np
from PIL import Image

args, options = sys.argv[1:], []
if '--' in args:
    options = args[args.index('--') + 1:]
    args = args[:args.index('--')]
old, new, out = args[0], args[1], Path(args[2])
out.mkdir(parents=True, exist_ok=True)
pictures = [p for a in args[3:] for p in (sorted(Path(a).iterdir()) if Path(a).is_dir() else [Path(a)]) if p.suffix.lower() in ('.png', '.jpg', '.jpeg', '.webp')]


def on_white(path):
    picture = Image.open(path).convert('RGBA')
    white = Image.new('RGBA', picture.size, 'white')
    white.alpha_composite(picture)
    return white.convert('RGB')


def one(numbered):
    number, picture = numbered
    name, result = f'{number:03}-{picture.stem}', []
    source = on_white(picture)
    for exe, which in ((old, 'old'), (new, 'new')):
        for kind in ('svg', 'png'):
            run = subprocess.run([exe, 'trace', str(picture), '-o', str(out / f'{name}-{which}.{kind}'), *options], capture_output=True, text=True)
            if run.returncode:
                return name, None, run.stderr.strip()
        drawn = on_white(out / f'{name}-{which}.png').resize(source.size)
        off = np.abs(np.asarray(drawn, float) - np.asarray(source, float)).mean()
        svg = (out / f'{name}-{which}.svg').read_bytes()
        result.append((hashlib.sha256(svg).digest(), off, len(svg), drawn))
    a, b = result
    if a[0] != b[0]:
        both = Image.new('RGB', (source.width * 3 + 20, source.height), 'red')
        for k, p in enumerate((source, a[3], b[3])):
            both.paste(p, (k * (source.width + 10), 0))
        both.save(out / f'{name}-both.png')
    return name, (a[0] != b[0], a[1], b[1], a[2], b[2]), ''


with ThreadPoolExecutor(4) as pool:
    results = list(pool.map(one, enumerate(pictures)))
for name, _, trouble in (r for r in results if r[1] is None):
    print(f'{name}: {trouble}')
good = [(n, r) for n, r, _ in results if r]
for name, (_, a, b, x, y) in sorted((g for g in good if g[1][0]), key=lambda g: g[1][1] - g[1][2]):
    print(f'{name[:44]:44} off {a:7.3f} -> {b:7.3f}   size {x:>8} -> {y:>8}')
if good:
    print(f'{len(good)} pictures, {sum(r[0] for _, r in good)} changed; off on average {np.mean([r[1] for _, r in good]):.4f} -> {np.mean([r[2] for _, r in good]):.4f} (of 255, smaller is better)')
