import type { APIRoute } from 'astro';
import { REPO_URL, RELEASES_URL, STORE_URL } from '../lib/site';

// Generated so the Store link comes from the single STORE_URL constant.
const body = `# Vecto

> Vecto traces PNG and JPG logos, icons and illustrations into clean, editable SVG for Windows (Microsoft Store, free for 10 pictures a day), with a command-line tool for Linux and macOS. Every border between two colors is fitted once and shared by both sides, so the output has no gaps and no overlaps; straight edges come out as true lines and circles as exact arcs. It runs on your PC with no account and uploads nothing. Open source (AGPL-3.0).

- Site: https://vecto.damt.xyz/
- Get it: Microsoft Store, ${STORE_URL}
- Price: free for 10 different exported pictures a day, without an end; unlimited exports by monthly subscription or one-time purchase. No ads. The builds on GitHub are free and have no limit.
- Command-line tool for Linux and macOS: ${RELEASES_URL}
- Source code: ${REPO_URL} (AGPL-3.0)
- Support: support@damt.xyz
- Author: damt.xyz (https://damt.xyz)
- Development: built by damt.xyz with extensive use of generative AI tools (code, tests, documentation, packaging, website, store listing and marketing materials, maintenance),
  steered by a real person who decides what is released. Vecto itself runs no AI model.

## Tech Stack
* Language: C# / .NET 8
* Engine: Vecto.Core — zero-dependency planar vectorization pipeline (Oklab weighted k-means++ palette inference, crack-following shared boundary graph, corner detection with sub-pixel validation, clamped smoothing, sub-pixel edge refinement from anti-aliasing, simplest-model-first fitting: line → circular arc → least-squares Bezier)
* App: WPF, Windows 10/11 (64-bit); CLI: Windows, Linux, macOS

## Key Features & Differentiators
* **Planar shared-boundary tracing:** every boundary between two shapes is fitted once and used by both sides — gaps and overlaps are structurally impossible, the same property Vector Magic's output has and stacked-layer tracers (potrace, Inkscape) don't.
* **Geometric intelligence:** straight edges become true straight lines; circles, dots and round caps become mathematically exact arcs.
* **Sub-pixel precision:** anti-aliasing is read to place boundaries between pixels instead of snapping to the pixel grid.
* **Live side-by-side compare:** the original and the vector next to each other with synced zoom; changing colors, style or detail re-traces on the spot.
* **Deterministic and tested:** same input → byte-identical SVG; geometric-invariant test suite; round-trip quality benchmark (\`vecto bench\`).
* **Private:** no account, no upload; traces fully offline.
* **Best for:** flat-color graphics (logos, icons, badges, stickers, flags, flat illustrations, clean line drawings and scans). Smooth gradients become bands of color, small text can lose its shape, and photos come out posterized.

## Install & Run from Source
\`\`\`bash
git clone https://github.com/damt-xyz/vecto.git
cd vecto
dotnet build -c Release
\`\`\`
`;

export const GET: APIRoute = () =>
  new Response(body, { headers: { 'Content-Type': 'text/plain; charset=utf-8' } });
