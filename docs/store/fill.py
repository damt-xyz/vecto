"""fill.py <exported.csv> <folder with the drawn pictures> <new folder>: all Store pages in one import.

Partner Center can export the Store listing of a submission as a table and read it again, with pictures. This fills such a
table: one column for each file in listing/, with its texts and its eight pictures. Nothing is sent anywhere; the result is
a folder to choose under "Import listings". Fields it does not know stay as they are, and it says what it did not find."""
import csv, re, shutil, sys
from pathlib import Path

here = Path(__file__).parent
# the languages as the package names them
CODES = dict(re.findall(r'^(\w+) = ([\w-]+)$', '''
en = en-us
de = de-de
es = es-es
fr = fr-fr
it = it-it
pt = pt-br
nl = nl-nl
pl = pl-pl
cs = cs-cz
sk = sk-sk
sr = sr-latn-rs
hr = hr-hr
sl = sl-si
mk = mk-mk
bg = bg-bg
sq = sq-al
ro = ro-ro
el = el-gr
tr = tr-tr
ru = ru-ru
uk = uk-ua
ar = ar-sa
ja = ja-jp
zh = zh-hans
ko = ko-kr''', re.M))
LICENSE = ('Vecto is open source software under the GNU Affero General Public License, version 3 (AGPL-3.0), without warranty: '
           'https://www.gnu.org/licenses/agpl-3.0.html. Questions about the source code: support@damt.xyz')


def parts(file):
    """The fields of a Store page, by the names Partner Center gives them in the table."""
    text = file.read_text(encoding='utf-8')
    part = {m[1]: m[2].strip() for m in re.finditer(r'(?ms)^## ([^\n]+)\n(.*?)(?=^## |\Z)', text)}
    lines = lambda name: [line[2:] for line in part[name].split('\n') if line.startswith('- ')]
    out = {'ShortDescription': part['Short description'], 'Description': part['Description'], 'ReleaseNotes': part["What's new"],
           'CopyrightTrademarkInformation': '© 2026 damt.xyz', 'AdditionalLicenseTerms': LICENSE, 'DevStudio': 'damt.xyz'}
    for name, most, items in (('Feature', 20, lines('Features')), ('SearchTerm', 7, lines('Search terms'))):
        out |= {f'{name}{i + 1}': items[i] if i < len(items) else '' for i in range(most)}
    captions = [line.split('. ', 1)[1].replace(' | ', '. ') for line in part['Pictures'].split('\n')]
    for i in range(10):
        out[f'DesktopScreenshot{i + 1}'] = f'vecto-store-{i + 1}.png' if i < len(captions) else ''
        out[f'DesktopScreenshotCaption{i + 1}'] = captions[i] if i < len(captions) else ''
    return out


def fill(table, pictures, target):
    with open(table, encoding='utf-8-sig', newline='') as f:
        rows = list(csv.reader(f))
    head = rows[0] if rows else ['nothing']
    if [h.lower() for h in head[:3]] != ['field', 'id', 'type']:
        sys.exit('This is no table exported from Partner Center: its first columns are ' + ', '.join(head[:3]))
    if target.exists():
        sys.exit(f'{target} is already there')
    target.mkdir(parents=True)
    rows = [r + [''] * (len(head) - len(r)) for r in rows]
    head = rows[0]
    place = {r[0].lower(): r for r in rows[1:]}
    title = next((c for h, c in zip(head[3:], place.get('title', [])[3:]) if c), '')
    missing = set()
    for file in sorted((here / 'listing').glob('*.md')):
        code = CODES[file.stem]
        names = [h.lower() for h in head]
        if code not in names:
            head.append(code)
            for r in rows[1:]:
                r.append('')
            names.append(code)
        column = names.index(code)
        fields = parts(file)
        if title and 'title' in place and not place['title'][column]:
            place['title'][column] = title
        (target / file.stem).mkdir()
        for field, value in fields.items():
            if field.lower() not in place:
                if value:
                    missing.add(field)
                continue
            if value.endswith('.png'):
                shutil.copy(pictures / file.stem / value, target / file.stem / value)
                value = f'{target.name}/{file.stem}/{value}'
            place[field.lower()][column] = value
    with open(target / 'listing.csv', 'w', encoding='utf-8-sig', newline='') as f:
        csv.writer(f).writerows(rows)
    print(f'{len(CODES)} languages in {target}')
    if missing:
        print('Not in the table, so not filled in: ' + ', '.join(sorted(missing)))


if __name__ == '__main__':
    fill(Path(sys.argv[1]), Path(sys.argv[2]), Path(sys.argv[3]))
