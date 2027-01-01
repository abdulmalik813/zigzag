# stitch_gaps — close gaps in wide satin shapes

## What this fixes

Wide satin shapes could show uncovered cloth or false seams even at the set
row spacing and thread width. The fixes are in the planner and preview:

- Turning rows measure row movement with each end's own row direction, not
  one average direction. On a bend the outer edge keeps the set spacing.
- Turning rows near a flat end follow the sides out to an end row just
  inside the end edge, instead of stopping short at a corner.
- Row sampling splits only the steps that open wider than the target spacing
  near an end or a bend. Extra rows go where fanning needs them.
- Zigzag underlay under turning satin steps one row of 0.40 mm spacing
  per needle point, with 11.8 mm maximum stitches, top pull compensation
  and no edge inset. These zigzag points alone do not close the cloth at
  the rails; the top rows cover it. The contour pass, when on, runs along
  both rails without an inset so the edges get running stitches too.
- A satin too wide or too curved for turning rows uses full-area row
  underlay at 0.40 mm spacing, 11 mm stitches, no edge inset, top pull and a
  staggered texture. Plain fills keep their old underlay defaults.
- Turning rows with padding keep the main full-area underlay; padding layers
  do not duplicate it.
- With split randomness on, row split points get a low-discrepancy phase
  shift by row, so splits do not line up down a column.
- The stitch preview draws the full nominal 0.40 mm thread. The software
  default thread width is 0.40 mm, the alpha silhouette is full width, and
  the realistic shader shades only with roundness and yarn detail.

## Files in this modification

- `src/formats/preview.rs`: default preview thread width 0.40 mm and test.
- `src/editor/stitches.rs`: full-width alpha silhouette and updated material
  test.
- `src/editor/render/stitches.rs`: realistic shader keeps coverage.
- `src/stitch/fill/texture.rs`: `needles_shifted` for an extra row phase.
- `src/stitch/satin.rs`: local rail-direction spacing, adaptive refinement,
  turning zigzag underlay with contour, split stagger, and fanning test.
  Includes the `satin_patterns` base because this overlay applies after it.
- `src/design.rs`: fallback satin underlay, padded turning row underlay,
  coverage tests. Includes the `satin_patterns` base.
- `src/stitch/turning.rs`: flat-end row reconstruction and outline helpers.
- `src/document/paths.rs`: leaves 0.4 mm under the satin width limit when
  narrowing a stroke, so fitted curves stay under 8 mm.
- `docs/stitches.md`: notes on row spacing, underlay and preview width.
- `CHANGELOG.md`: two entries for the visible changes.

## Checked

With spacing 0.40 mm, pull 0.15 mm and split randomness 25, measured bare
cloth is 0 for:

- test settings (default stitch length): turning arc 46.5 mm wide, 35430
  stitches (test bound 20000..=40000); fallback S-curve 42 mm wide, 8516
  stitches (test bound 5000..=12000); narrow 6 mm satin, at most 250
  stitches; plain 30 mm fill, 1470 stitches; patterned 30 mm fill, at most
  8000 stitches; tapered flat-ended satin, bare 0.
- probe with 5 mm maximum stitch length: round-ended arc 46.5 mm wide,
  27011 stitches (before 22601); flat-ended arc 46.5 mm wide, 23649
  stitches (before 22601); tight curve, 17422 stitches (before 13866),
  with a density warning at the inner edge; fallback S-curve 42 mm wide,
  6239 stitches (before 5647); fallback S-curve with live settings, 1904
  stitches (before 1633).

The new turning and design tests also cover a tapered flat end, whose cap
rows are rebuilt against the local end width instead of the widest row.

The new tests cover turning rows, fallback satin, turning rows with
padding, flat ends, fanning edges, narrow satin, plain fill, patterned fill,
preview width and the thread material. The full suite also checks that
Narrow to Satin Width stays under 8 mm on curved flat-ended strokes. The
live document was not changed.
