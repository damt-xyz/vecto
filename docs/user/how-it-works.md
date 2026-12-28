# How it works

Most tracers, potrace among them, turn each color into its own stacked layer, which leaves hairline gaps and overlaps
where colors meet. Vecto treats the traced image as a planar partition, one connected mosaic: every boundary between
two shapes is fitted once and shared by both sides, so the output cannot contain those gaps and overlaps. Vector Magic's
output has the same property.

## The pipeline

1. **Palette:** every color that really fills an area is kept exactly as it is. The shades that are left over are
   grouped with weighted k-means++ in the Oklab color space.
2. **Segmentation:** every pixel gets a color; very small regions join the neighbor they look most like.
3. **Planar boundary graph:** every chain of boundary between two junctions is traced once and shared by both regions.
4. **Corners:** detected, then validated at sub-pixel precision.
5. **Smoothing and edge refinement:** clamped smoothing, then each boundary slides to the sub-pixel position the
   anti-aliasing encodes.
6. **Fitting, simplest model first:** a straight line, then a circular arc (least-squares circle fit), then a
   least-squares Bézier curve.
7. **SVG:** compact output.

Smooth fades that a straight, round or oval gradient explains are taken out first and painted back as real gradients
at the end. Rows of small text are traced on their own at four times the resolution.

The engine is written in Rust and has no dependencies. The full stage-by-stage map with
parameters and code anchors is in the [algorithm index](../ai/ALGORITHM_INDEX.md).

Every algorithm is from the open literature (Schneider curve fitting, k-means++, Kåsa circle fit, Oklab,
Douglas–Peucker); no license-encumbered code is used anywhere in the engine.

## Tested

The same input always gives the byte-identical SVG, on Windows, Linux and macOS. Geometric-invariant tests check
exact area preservation, corner exactness, circle accuracy and culture safety, and the `vecto bench` harness measures
quality objectively against the original vector. See [Command line](command-line.md).
