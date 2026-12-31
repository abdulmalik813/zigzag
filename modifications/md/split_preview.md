# split_preview — Split Large Design preview

## What this adds

**File › Export › Split Large Design…** again splits a design into a grid of
rows and columns with an overlap, using the restored `src/split.rs` tile
core. The window now opens on a preview before any files are written:

- Rows and Columns set the grid (1 to 20 each). The window opens with the
  fewest rows and columns whose tiles fit the current hoop with a 1 mm
  overlap.
- Overlap is the shared width between neighbouring tiles, in the person's
  display unit (0 to 100 mm, in 0.5 mm steps).
- **Preview** shows every non-empty tile in stitch order, numbered 1, 2, 3,
  ... with its picture and its row and column. Choose a tile to inspect a
  larger picture, its file name, stitch count and thread colors.
- Tiles are in row-major stitch order: left to right across the top row,
  then the next row down. Empty tiles are left out of the preview and the
  export.
- Opening the window and changing the grid never writes files. Files are
  written only when **Export** is clicked, with the format (PES, DST, EXP,
  JEF, VP3, PEC or PDF) and folder shown in the form. **Upload to Printer**
  still exports DST tiles and sends them to Top Wisdom Connect with short
  names (`R1C1.dst`, ...).
- The tile-size, hoop-fit and replacement warnings and the machine alignment
  stitches, PDF next-start marks, folder naming and agent `export_split` tool
  behave as before.

## Files

Overlay folder: `modifications/split_preview/` (applied after `print_split`).

- `src/split.rs` — restored tile planning, clipping, tile designs, machine
  alignment marks, PDF tile sheets and writing, with its tests.
- `src/studio/split_large.rs` — the Split Large Design window with the new
  tile preview, stitch-order labels, selected-tile details and rasterizer;
  old export and upload behavior kept. Tests include preview order and that
  opening the preview writes no files.
- `src/studio/app.rs` via `modifications/canvas_cursor/src/studio/app.rs` —
  `split_window` state, frame call and modal state.
- `src/studio/commands.rs`, `src/studio/main.rs`, `src/core.rs` — menu item,
  module registration and `pub mod split`.
- `src/studio/file_dialog.rs`, `src/studio/teach.rs` — Split folder dialog
  and teacher action list.
- `src/studio/guide.rs`, `src/studio/tools.rs`, `src/studio/template_ui.rs`
  — merged with the `print_split` changes; adds `export_split` and its
  documentation/tests plus the new split menu test.
- `src/studio/agent.rs`, `src/studio/agent_turn.rs` — `export_split` is a
  saving tool and not read-only.
- `src/studio/wlan/top_wisdom.rs` — restores the queued upload with chosen
  printer names used by Upload to Printer.
- `docs/studio.md`, `CHANGELOG.md` via `modifications/split_preview/` and
  `docs/agents.md` — describe the preview-first flow and agent tool.
- `modifications/top_wisdom/po/*` and `po/*` — regenerated catalogs with
  English placeholders for the restored and new strings.

## Verification

With overlays applied:

- `cargo test --locked --features gui,connect-direct --bin zigzag-studio
  split_large::` — 7 passed (including preview order and no-write check).
- `language::` (studio) — 17 passed.
- `guide::` (studio) — 11 passed.
- `cargo check --locked --features gui,connect-direct --tests` — passed.
- `cargo test --locked --features gui,connect-direct --no-fail-fast` —
  passed: studio 2014 passed, 38 ignored; core library 1578 passed, 16
  ignored; all other targets passed; EXIT 0.
- `modifications/apply.sh` apply/revert round trip passed.

Not viewed in a running desktop app; the preview layout and interaction
were exercised with widget tests, not a screenshot.
