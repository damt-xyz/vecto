# Microsoft Store listing

Built like the Store page of Eqho, our sister app. The texts are in [`listing/`](listing/), one file for each of the 25
languages the app speaks, English is the source. The eight pictures are drawn in every language, see
[`pictures/README.md`](pictures/README.md); the English ones are in [`store-pictures/`](store-pictures/).

**Owner rules:** no repository addresses and no names of competitors anywhere on the page.

## How to write it

The rule of Eqho's style guide: after reading, people have fewer questions than before.

- First say what the app does. Then what I have to do, and where it happens (on my PC, no cloud, no upload to a server).
- Real things instead of praise: logo, T-shirt, 100 mm. No "powerful", no "seamless".
- Short sentences, everyday words, one name for one thing: a *picture* goes in, a *drawing* comes out.
- Every sentence is true in the app. Say what does not come out well, too.
- "No" and "not" need a name: no account, no ads, not uploaded *to a server*.

## All languages at once

Partner Center can read all pages from one table with pictures. Nobody has to paste 25 pages by hand.

1. Partner Center → Vecto → the new submission → **Store listings** → **Export listing**. Keep the `.csv`.
2. Draw the pictures (or take finished ones), then:

   ```
   py docs/store/fill.py exported.csv <folder with the pictures> vecto-listing
   ```

   It fills in every language and says which fields the table did not have. The name of the product is taken over from the
   language that is already there.
3. **Import listings** → choose the folder `vecto-listing`. Look at two or three languages before you submit.

Not tried with the real Partner Center yet; tested with a table made after Microsoft's description. If a language is refused,
leave it out: one is enough, and people with other languages see English.

## The other fields

| Field | Value |
|---|---|
| Product name | Vecto - Image to Vector |
| Category | Photo & video |
| Copyright and trademark info | © 2026 damt.xyz |
| Developed by | damt.xyz |
| Additional license terms | see `LICENSE` in `fill.py`: AGPL-3.0, no warranty, address for questions |
| Support contact | support@damt.xyz |
| Privacy policy | `https://vecto.damt.xyz/privacy/` |
| Accesses, collects or transmits personal information | **No.** Pictures never leave the PC. The app asks Windows' own Store interface for the licence and the prices. |
| Age rating (IARC) | No violence, no user content, no data collection: everyone / 3+ |
| Price | **$29.99 USD** (lifetime), **free trial: Unlimited**, and one add-on, the monthly subscription at **$3.99 USD**: [SUBMISSION.md](SUBMISSION.md#4-pricing-and-availability) |

## The pictures

3840×2160, PNG. Every picture has its own composition: no laptops, no badges, no flags, no names of other apps, no small
texts. Everything in them is what Vecto really makes of the pictures it comes with.

1. **Turn pictures into sharp drawings.** A word, half pixels and half drawing. The right half is traced from exactly the
   pixels on the left.
2. **Pull the line to compare.** The app's window, in the language of the page.
3. **Sharp at any size.** One sign four times, from tiny to larger than the picture.
4. **Change any color.** The sign in four sets of colors.
5. **Remove the background.** With the tick from the app.
6. **Turn plans into real lines.** The house, with the points of its lines, exactly 100 mm wide.
7. **Works without the cloud.** The crossed-out cloud of Eqho.
8. **Works in 25 languages.** Their names, the most spoken first.

## Notes for certification (the free-text box)

Desktop app that turns pictures into vector drawings (win32 full trust). It works offline; only the Store interface of
Windows (Windows.Services.Store) is asked for the licence and prices.
To test: start the app and press "Show me around" for a tour of one minute, or click one of the four pictures on the start
page. Pull the line to compare; "Export SVG" saves the file.
With a trial licence, 10 different pictures a day can be exported (the four on the start page do not count). The line under
the export button shows how many are left, and "Get unlimited" opens the two purchase options: the full app, and the monthly
subscription add-on.
