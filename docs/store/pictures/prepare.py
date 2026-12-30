"""prepare.py <folder with pictures of the app>: fills the folder "work" with everything slides.html shows.

The drawings are what Vecto makes of its own examples, traced on the spot; the texts come from ../listing and the app.
Needs a Release build of the command line, and pillow and numpy for the cloud."""
import json, re, shutil, subprocess, sys
from pathlib import Path
from PIL import Image

here = Path(__file__).parent
root = here.parents[2]
work = here / 'work'
(work / 'app').mkdir(parents=True, exist_ok=True)
vecto = root / 'Vecto.Cli/bin/Release/net8.0/vecto.exe'
examples = root / 'Vecto.App/Examples'


def trace(picture, name, *options):
    subprocess.run([vecto, 'trace', picture, '-o', work / name, *options], check=True, stdout=subprocess.DEVNULL)
    return re.sub(r'(?s)^.*?<svg[^>]*>|</svg>.*$', '', (work / name).read_text(encoding='utf-8'))


# a logo half as large as the example: its pixels show, and the drawing beside it is made from exactly these pixels
logo = Image.open(examples / 'logo.png').convert('RGB')
logo.resize((480, 350), Image.LANCZOS).save(work / 'l480.png')
trace(work / 'l480.png', 'l480.svg')
clear = trace(examples / 'logo.png', 'logo-clear.svg', '--no-background')
house = trace(examples / 'house.png', 'house.svg', '--style', 'lineart', '--no-background')
# the inside of the ring is white in the picture and no part of the ring
clear = '\n'.join(p for p in clear.split('\n') if 'fill="#ffffff"' not in p)
ends = {(round(float(x)), round(float(y))) for d in re.findall(r'<path fill="none"[^>]* d="([^"]*)"', house) for x, y in re.findall(r'(-?[\d.]+) (-?[\d.]+)', d)}

texts = {}
for file in sorted((here.parent / 'listing').glob('*.md')):
    part = file.read_text(encoding='utf-8').split('## Pictures\n')[1]
    app = json.loads((root / f'Vecto.App/Texts/{file.stem}.json').read_text(encoding='utf-8'))
    texts[file.stem] = {'pictures': [[t.strip() for t in line.split('|')] for line in re.findall(r'^\d\. (.*)$', part, re.M)], 'clear': app['ground.clear']}
house = house.replace('#000000', 'currentColor')
(work / 'texts.js').write_text(f'const TEXTS={json.dumps(texts, ensure_ascii=False)};\nconst LOGO={json.dumps(clear)};\nconst HOUSE={json.dumps(house)};\nconst DOTS={json.dumps(sorted(ends))};\n', encoding='utf-8')
# takes most of a minute
if not (work / 'cloud.png').exists() or (work / 'cloud.png').stat().st_mtime < (here / 'cloud.py').stat().st_mtime:
    subprocess.run([sys.executable, here / 'cloud.py', work / 'cloud.png'], check=True)
for picture in Path(sys.argv[1]).glob('*-app-*.png'):
    shutil.copy(picture, work / 'app')
print(len(texts), 'languages,', len(ends), 'points')
