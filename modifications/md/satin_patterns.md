# satin_patterns — 22 fill patterns as Flexi Split for satin

## What this adds

Satin fills can choose a pattern in the **Stitch** panel. The pattern is
laid inside the column like Boldbobbin's **Flexi Split**: along the column
and repeated across it, with a needle point wherever a top stitch crosses
one of its lines. The satin stays solid. **Default** at the top of the
pattern list and **Remove** both return the satin to plain.

**Columns** is hidden for a satin because its lines run the same way as the
satin's stitches. The panel warns when a pattern will barely show, and when
the settings leave it no room (the satin is then sewn plain).

Satin pattern controls:

- **Layout**: Single line, Single line (scaled), Rows, Rows (scaled)
- **Size X**, **Size Y**: copy size along and across the column
- **Indent**: distance from the column's first stitch to the first pattern
- **Column spacing**, **Row spacing**: space between copies; below 0 they
  overlap
- **Column offset**, **Row offset**: slide the line and shift rows

The pattern library now includes all 22 fill patterns:

- Diamond
- Circle
- Spiral
- Brick
- Star
- Clamshell
- Lattice
- Herringbone
- Chevron
- Wave
- Heartbeat
- Zigzag
- Columns
- Heart
- Triangle
- Staircase
- Rainfall
- Basket weave
- Honeycomb
- Chain
- Seigaiha
- Ogee

They are in the **Texture** folder and are also available for **Pattern
Fill** textures and motifs.

Overlay folder: `modifications/satin_patterns/`

## Files in this modification

- `src/document/patterns.rs`: adds the 20 new built-in patterns (ids 49–68)
  to `STARTERS`; **Herringbone** and **Basket weave** already existed as
  ids 21 and 22; clears `flexi` with `clear_pattern`. Adds a test that
  checks all 22 names and that satin pattern settings change the stitches
  and report no room.
- `src/stitch/satin.rs`: adds `FlexiLayout`, `FlexiSplit`, `FlexiFit`,
  `flexi_warnings` and `flexi_segments`, which lay the pattern out in the
  column. Adds `SatinParams::pattern` and splits the finished top stitches
  by it. Adds unit tests for the layouts, warnings and params round trip.
- `src/params.rs`: adds the `flexi` field, SVG token `flexi=…`, merging,
  clearing and cache hashing.
- `src/issue_text.rs`: adds the two Flexi warning messages.
- `src/design.rs`: computes the column's pattern segments via
  `satin::flexi_segments`; pads stay plain.
- `src/studio/patterns.rs`: adds the **Default** choice, hides **Columns**
  for a satin, and keeps the gallery on the chosen folder.
- `src/studio/dock.rs`: shows the Flexi Split controls for a satin and the
  Flexi warnings.
- `src/studio/dock/tests/pattern.rs`: tests the satin pattern control and
  **Default**.
- `src/studio/app.rs`: shares the Flexi settings between shapes.
- `src/editor/tools/agent.rs`: exposes Flexi Split settings and problems in
  the object schema and settings.
- `docs/stitches.md` and `docs/studio.md`: describe Flexi Split.
- `po/*.po` and `po/zigzag.pot`: add the new strings, with the English text
  as the placeholder translation.
- `CHANGELOG.md` and `modifications/canvas_cursor/CHANGELOG.md`: add an
  Unreleased bullet.

## Tests and verification

With all overlays applied:

- `cargo test --locked --features gui,connect-direct --lib document::patterns::tests::`
  — 6 passed, 0 failed.
- `cargo test --locked --features gui,connect-direct --lib stitch::satin::tests::flexi`
  — 3 passed, 0 failed.
- `cargo test --locked --features gui,connect-direct --bin zigzag-studio dock::tests::pattern::`
  — 29 passed, 0 failed.
- `cargo test --locked --features gui,connect-direct --bin zigzag-studio language::`
  — 17 passed, 0 failed.
