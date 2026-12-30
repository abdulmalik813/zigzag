# split_large — Split Large Design

## What this adds

**File › Export › Split Large Design…** splits a design into a grid of rows
and columns, with an overlap between neighbouring tiles. It writes one file
for each tile, so a design larger than the hoop can be sewn in pieces and
joined. The default overlap is 1 mm.

The PDF templates and the 1 mm default overlap are part of this modification,
together with the original split feature.

- **Rows** and **Columns** set the grid (1 to 20 each). The window opens with
  the fewest rows and columns whose tiles fit the current hoop with a 1 mm
  overlap.
- **Overlap** is the shared width between neighbouring tiles, in the person's
  chosen display unit (0 to 100 mm, in 0.5 mm steps). It must be less than the
  design's width when there is more than one column, and less than its height
  when there is more than one row.
- **Format** offers every Export format: PES, DST, EXP, JEF, VP3 and PEC,
  plus **PDF**. It starts with the document's machine format, else PES. EXP
  also writes its `.inf` thread file beside each tile.
- **PDF** writes one to-scale template page for each non-empty tile
  (`Rose_row1_col1.pdf`, `Rose_row2_col3.pdf`, …) for digitizing and placing
  hoops:
  - The page size is the tile's real size plus 10 mm side margins and 8 mm
    header/footer bands (at least 100 mm wide), so printing at actual size
    gives 1:1 scale. The header names the design, tile and tile size in mm;
    the footer says to print at actual size and measure the border to check
    the scale.
  - A single-line 0.3 mm border goes round each tile rectangle.
  - The tile's stitches are drawn at 0.4 mm line width in their thread
    colors; single-point runs (dots) are filled circles.
  - A 6 mm square with an X (0.25 mm lines) marks the **starting point of the
    next drawing** on the current tile: the top-left corner of the tile to
    the right and/or the tile below. That corner lies in the overlap strip,
    so the mark sits on the tile's border. The last tile has no such mark,
    and a neighbour tile with no stitches is not marked because no file is
    made for it.
  - Tile contents, clipping, trimming, row/column naming and skipping empty
    tiles are unchanged. Each tile's middle is still the origin used by its
    machine files.
- **Machine files** (PES, DST, EXP, JEF, VP3 and PEC) also carry alignment
  marks: each is one removable 2 mm straight stitch, sewn first in the first
  thread color and trimmed before the design. Every tile of a split with more
  than one tile gets a mark at its own top-left corner (a diagonal stitch
  down-right), and gets a mark at the top-left corner of each non-empty right
  or below neighbour (a vertical stitch down for a right neighbour, a
  horizontal stitch right for a below neighbour). Every mark starts at that
  corner and stays inside the tile; marks in neighbouring tiles meet at the
  shared corner when the tiles are hooped. A mark is left out if its tile is
  too small to hold the 2 mm stitch from that corner. A single-tile split has
  no marks, and PDF pages are unchanged.
- **Folder** starts with a `{design} split` folder beside the design (or in
  the last export folder). **Choose…** changes it. The folder is made when
  export starts.
- Files are named `{stem}_row{row}_col{col}.{ext}`, for example
  `Rose_row1_col1.pes`. Row 1 is the top row and column 1 is the left column.
  The stem is the design's sanitised file stem, as Export All Formats uses.
- Tiles with no stitches inside them are skipped and counted in the summary.
- The window shows the tile size and overlap. If a tile is still larger than
  the current hoop, a warning says to add rows or columns.
- If files of those names are already in the folder, the window says how many
  will be replaced before Export is clicked.
- Export runs on a worker thread. The window shows progress, can be stopped
  between tiles, and prints the result under the form. Closing it puts the
  result in the status bar. The open design is not changed.
- **Upload to Printer** exports DST tiles and pushes them to Top Wisdom
  Connect, which takes DST. This export uses DST even when another Format is
  chosen in the window. The files on disk keep their long names; the printer
  receives short 8.3 names `R{row}C{col}.dst` (for example `R1C1.dst`),
  because its name field cannot hold more. A real printer at 192.168.2.43
  refused a PES tile and closed the connection; the same tiles exported as
  DST uploaded and appeared in its file list as `R1C1.dst` to `R2C2.dst`.
  If no printer is connected, Top Wisdom Connect opens and searches; the
  queued tiles upload when a printer connects. Conflicts and invalid names
  still use the rename or override dialog.

## How the split works

- The planned stitches are clipped to each tile's rectangle. A run that
  crosses a boundary is cut at the boundary: the parts in different tiles each
  keep the stitches that lie inside them, and a run that leaves a tile and
  comes back is cut into separate runs with a trim before the later piece.
  The original first run keeps its own trim setting. Thread colors, block
  order, stitch order and VP3 thread records and PES appliqué step marks are
  kept.
- Neighbouring tiles share a strip of the chosen overlap, so the stitches in
  that strip appear in **both** tiles. That overlap gives room to hoop and line
  up the pieces and is sewn twice at the join.
- Each tile is shifted so the middle of its tile rectangle sits at the origin,
  not so its own stitch bounding box is centered. This keeps every tile's
  place in the grid: when each tile is hooped at its middle, the pattern lines
  up across the join. Single-point runs (dots) inside a tile are kept.
- Because the files are ordinary machine files cut from the planned stitches,
  the result works with every writer and with designs made from shapes, text,
  manual stitches or machine files.
- Machine alignment marks are added only in `write` to a copy of the tile
  design, never in `tile_design` or PDF tile sheets. `write` computes
  `filled_tiles` once and shares it with the machine marks and the PDF
  next-start marks, so tile occupancy is not clipped again for each
  neighbour. The marks are prepended to the first block's runs with trims
  between marks and before the original first run, so the block count, thread
  colors, VP3 threads, applique steps and design stitches are unchanged. The
  machine writer's usual tie-in and tie-off locks apply to each mark; the
  mark path itself stays inside the tile, and `mark_stitch` leaves a mark out
  when the tile has no room for its full 2 mm length.
- PDF tiles use the existing single-page PDF sheet writer
  (`formats::pdf::Sheet`). `split::write` sends the `pdf` extension to
  `safe_write::write` instead of a machine writer. PDF page header/footer text
  stays English in the written file, like other files ZigZag writes; it is
  built in `split.rs`, outside the UI translation scanner.

## Agents

The `export_split` tool is the same action for agents:

- `rows`, `columns`, `overlap_mm` (default 1), `format` (including `pdf`) and
  `folder` (absolute, or a name alone for the exports folder).
- With no `rows` or `columns`, it uses the same default grid that fits the
  document's hoop.
- `dry_run: true` returns the tile size, whether the tiles fit the hoop,
  `design_mm`, `hoop_mm` and each tile's row, column and file name, without
  writing. If `folder` is given in a dry run, each tile also says
  `"replaces": true` when that file is already there.
- A real run returns `written`, `skipped`, `files`, `folder`, `format`,
  `rows`, `columns`, `overlap_mm`, `tile_mm` and `fits_hoop`. It replaces
  files of the same names. The tool is marked destructive with the other
  export tools and is in the choices exclusion list. It works on the
  person's own design, not a lesson's copy.

## Overlay files

Overlay folder: `modifications/split_large/`

This folder also owns the shared combined copies of `src/core.rs`,
`src/studio/main.rs` and `src/studio/file_dialog.rs`, which keep start_end's
and top_wisdom's changes on top. `src/studio/app.rs`, `docs/studio.md` and
`CHANGELOG.md` are shared with `canvas_cursor`, whose copies keep this
modification's changes on top.

- `src/split.rs` (new): grid planning, clipping, tile designs and writing;
  `mark_stitch` and `add_alignment_marks` add the removable machine marks,
  `filled_tiles` finds which tiles have stitches once, and `Plan::index` and
  `Plan::tile` look up grid tiles. `tile_sheet` with helpers (`mm_label`,
  `pdf_caption`, `next_start_marks`) builds a `formats::pdf::Sheet` for a
  tile. Tests cover the grid, the machine mark geometry, tiny tiles, empty
  neighbours and 1x1 splits, and a written PES file's mark runs and trims,
  plus PDF tiles: page scale, borders, next-start marks, dots and empty
  tiles.
- `src/core.rs`: adds `pub mod split` (on top of start_end's `start_end`).
- `src/studio/split_large.rs` (new): the window, worker export, folder
  choice and `export_split` tool, with the 1 mm default, `split_formats()`
  adding `pdf`, the PDF hint and Studio tests.
- `src/studio/app.rs`: `split_window` field, opening, drawing in each frame,
  modal state and initial value.
- `src/studio/commands.rs`: `Action::ExportSplit`, **File › Export › Split
  Large Design…** menu item, enabled state and dispatch.
- `src/studio/main.rs`: adds `mod split_large` (on top of start_end's
  version).
- `src/studio/file_dialog.rs`: `Then::SplitFolder` and folder-chosen handler
  (on top of top_wisdom's version).
- `src/studio/template_ui.rs`: the export-menu test includes the new action.
- `src/studio/teach.rs`: the new action is treated as a file/document action,
  not carried out on a lesson's copy.
- `src/studio/tools.rs`: `export_split` schema with 1 mm default, `pdf`
  format and the removable machine alignment stitches, destructive hint,
  choices exclusion and dispatch.
- `src/studio/guide.rs`: the by-hand guide entry for `export_split` with the
  1 mm default, PDF template pages and the removable machine alignment
  stitches.
- `src/studio/agent.rs`, `src/studio/agent_turn.rs`: `export_split` is shown
  as a saving action with the other export tools.
- `docs/agents.md`: describes `export_split` with the 1 mm default, PDF and
  the removable machine alignment stitches.
- `docs/studio.md`: describes **Export › Split Large Design…**, the machine
  alignment stitches, the PDF template pages and the 1 mm default.
- `CHANGELOG.md`: keeps the fork release entries on top of upstream's
  changelog, including 0.1.37 (PDF templates and 1 mm default overlap),
  0.1.38 (removable machine alignment stitches) and 0.1.39 (Linux downloads
  and tests); root `CHANGELOG.md` matches the final overlay copy when the
  overlays are applied.
- Shared catalogs `modifications/top_wisdom/po/*.po` and `zigzag.pot`:
  updated with the split strings; `modifications/md/top_wisdom.md` notes the
  catalog updates.

## Translation strings

New entries in the shared catalogs:

- `Split Large Design…`
- `Split Large Design`
- `One file for each tile in a grid, with overlapping edges to line up and
  join. Each tile is centered on the hoop.` (replaces the old caption that
  said "One machine file…")
- `The design has no stitches to split.`
- `The files go here, named with their row and column`
- `Rows: {rows} · Columns: {cols} · Each tile {size} · Overlap {overlap}`
- `Tiles are {size}, larger than the hoop ({hoop}): add rows or columns.`
- `Can't split: {error}`
- `Stopped: {n} file was written` / `Stopped: {n} files were written`
- `{n} empty tile left out` / `{n} empty tiles left out`
- `Exported {n} split file to {folder}` / `Exported {n} split files to {folder}`
- `PDF writes a to-scale template page for each tile: a single-line border,
  with a square and X on the previous tile where the next tile starts.`

## Tests and verification

With all overlays applied:

- `cargo test --locked --features gui,connect-direct --lib split::tests::` —
  13 passed (including the machine alignment stitch geometry, tiny tiles,
  empty neighbours and a written PES file's mark runs and trims).
- `cargo test --locked --features gui,connect-direct --bin zigzag-studio
  split_large::tests::` — 6 passed.
- `cargo test --locked --features gui,connect-direct --bin zigzag-studio
  language::tests::` — 12 passed.
- `cargo build --locked --profile trial --features gui --bin zigzag-studio` —
  passed.
- Earlier checks on the first split feature: `cargo test --locked --profile
  trial -p zigzag-core split::` — 7 passed; `template_ui::` — 10 passed;
  guide and tool checks passed.
- `cargo test --locked --features gui,connect-direct --no-fail-fast` was run
  before the final empty-neighbour marker refinement: Studio 2,004 passed /
  1 failed / 38 ignored; Core 1,567 passed / 16 ignored; all other targets
  passed. The one failure was the unrelated
  `library::tests::cloud_double_click_opens_one_in_both_views_and_return_opens_the_selection`
  timing test; it passed when run alone. All Split Large Design and language
  tests passed in that run.

## Not checked

- The Split Large Design window and the PDF pages were not viewed in a
  running desktop app or sent to a printer; the PDF output and UI strings are
  covered by unit/widget tests, including the PDF structure/MediaBox and the
  tile geometry. An earlier live window check was done when the default was
  10 mm and PDF was not offered yet.
- Real printer scaling behaviour depends on the print dialog's **actual
  size / 100%** setting, as with the existing Print Template PDF; the PDF
  footer tells the person to check the border's measured size.

## Upstream 0.1.29 sync (2026-12-30)

Merged upstream 0.1.29 into the overlay copies of `docs/agents.md`,
`docs/studio.md`, `CHANGELOG.md`, `src/studio/agent.rs`,
`src/studio/agent_turn.rs`, `src/studio/app.rs`, `src/studio/commands.rs`,
`src/studio/file_dialog.rs`, `src/studio/guide.rs`, `src/studio/main.rs`,
`src/studio/teach.rs` and `src/studio/tools.rs`, with this modification's
changes kept on top. Kept `export_split`, `save_to_library` and
`edit_library`, the split dialog paths, the split menus and commands, and the
split lesson steps. In `teach.rs`, the tool-list test now includes
more_shapes' five added shape names.

## Upstream metadata sync and overlap check (2026-12-30)

Updated this modification's `CHANGELOG.md` copy with upstream commits
`df58c66` and `d5d1689` (2026-12-29): the reorganized 0.1.29 section and the
dependency and notices updates. The fork's 0.1.37 and older entries stay on
top. Root `Cargo.lock`, `THIRD-PARTY-NOTICES.md` and
`packaging/releases/0.1.29.md` were synced to upstream at the same time.
Also checked all overlays against upstream main `d5d1689`: none of the
fork's remaining modifications duplicates a feature upstream now provides.
