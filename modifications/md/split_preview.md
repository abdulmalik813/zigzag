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
  written only when **Export** is clicked, with a machine format (PES, DST,
  EXP, JEF, VP3 or PEC) and folder shown in the form. **Upload to Printer**
  still exports DST tiles and sends them to Top Wisdom Connect with short
  names (`R1C1.dst`, ...).
- Split Large Design writes machine files only, and the window points to
  **File › Print › Template…** for paper printing. Print Template splits a
  large design across pages of the chosen paper into one PDF; **Print…**
  opens it in the PDF viewer to print, and **Save PDF…** keeps a copy.
- The tile-size, hoop-fit and replacement warnings, the machine alignment
  stitches, folder naming and agent `export_split` tool behave as before.

## Files

Overlay folder: `modifications/split_preview/` (applied after `print_split`).

- `src/split.rs` — restored tile planning, clipping, tile designs, machine
  alignment marks and writing, with its tests.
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
  — merged with the `print_split` changes; adds `export_split` as a machine
  file tool, the Print and Save PDF actions in Print Template, and their
  documentation/tests plus the new split menu test.
- `src/studio/agent.rs`, `src/studio/agent_turn.rs` — `export_split` is a
  saving tool and not read-only.
- `src/studio/wlan/top_wisdom.rs` — restores the queued upload with chosen
  printer names used by Upload to Printer.
- `docs/studio.md`, `CHANGELOG.md` via `modifications/split_preview/` and
  `docs/agents.md` — describe the preview-first flow, machine-only split
  export, printing through Print Template, and the agent tool.
- `modifications/top_wisdom/po/*` and `po/*` — regenerated catalogs with
  translations for the new Print Template strings.

## Verification

With overlays applied:

- `cargo test --locked --features gui,connect-direct --bin zigzag-studio
  split_large::` — 7 passed (including machine formats only, preview order and
  no-write check).
- `cargo test --locked --features gui,connect-direct --lib split::` — 16
  passed.
- `template_ui::` (studio) — 15 passed (including viewer failure and
  the updated split caption).
- `language::` (studio) — 17 passed.
- `guide::` (studio) — 11 passed.
- `cargo test --locked --features gui,connect-direct --no-fail-fast` — run
  before the final caption, pointer, and viewer edits: all targets passed
  except one unrelated flaky library test in the studio run
  (`library::tests::cloud_double_click_opens_one_in_both_views_and_return_opens_the_selection`,
  "Badge" instead of "Leaf"); it passed alone. Studio: 2015 passed, 1 failed,
  38 ignored; core library: 1575 passed, 16 ignored; all other targets passed.
  After the final edits, `template_ui::` (15), `split_large::` (7), `guide::`
  (11), and `language::` (17) passed.
- `modifications/apply.sh` apply/revert round trip passed.

Not viewed in a running desktop app; the preview layout and interaction
were exercised with widget tests, not a screenshot.
