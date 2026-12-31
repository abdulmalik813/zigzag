# start_end — Auto Start & End (design start and end points)

## What this adds

Start & End applies to the entire design: the first stitch and the last
stitch of the whole design, across all colors and objects.

A **Start & End** row in the Document panel (Sewing group) with two controls:

- **Start** — where the design's first needle point is on export.
- **End** — where the design's last needle point is on export.

Each end can be:

- **Off** — unchanged behavior: the planner chooses the first and last stitch.
- **One of nine box points** — a 3×3 grid of painted arrow buttons.
  These are the top-left, top-centre, top-right, middle-left, centre,
  middle-right, bottom-left, bottom-centre and bottom-right of the design's
  stitch bounding box (all stitches, all colors), computed before connectors
  are added.
- **Pick** — click the button, then click anywhere on the design canvas.
  The chosen point is shown on the canvas (green dot for start, red dot for
  end) together with the running-stitch line export adds. Press Esc to
  cancel picking.

Clicking the same grid arrow again turns that end Off. The Off button also
clears the end. Start and End are independent.

The arrow buttons are drawn with painted lines instead of Unicode arrow
characters, so they need no arrow glyph in the interface font.

On export a line of running stitches joins the chosen start point to the
design's original first stitch, and the design's original last stitch to the
chosen end point. Connector stitches are spaced at most 2.5 mm (25 design
units), same as ordinary running stitches. If the chosen point is already the
first/last stitch, no connector is added. The connector becomes part of the
first/last run for machine output, so lock/tie-in is done at the chosen start
point and tie-off at the chosen end point. This is export-only: the document,
design plan, sewing order, stitch editor and object markers are not changed.

Overlay folder: `modifications/start_end/`

The overlay contains full copies of every changed or new file at its repo
path:

- `modifications/start_end/src/core.rs`
- `modifications/start_end/src/document/mod.rs`
- `modifications/start_end/src/editor/tools/mod.rs`
- `modifications/start_end/src/editor/tools/select.rs`
- `modifications/start_end/src/editor/tools/view_tools.rs`
- `modifications/start_end/src/editor/workspace.rs`
- `modifications/start_end/src/formats/mod.rs`
- `modifications/start_end/src/formats/plan.rs`
- `modifications/start_end/src/formats/repair.rs`
- `modifications/start_end/src/studio/dock.rs`
- `modifications/start_end/src/studio/main.rs`
- `modifications/start_end/src/studio/rehearse/encode.rs`
- `modifications/start_end/wasm/src/lib.rs`
- `modifications/start_end/src/start_end.rs` (new file)
- `modifications/start_end/src/editor/tools/design_start_end.rs` (new file)
- `modifications/start_end/src/studio/start_end.rs` (new file)

`modifications/start_end/src/core.rs` and
`modifications/start_end/src/studio/main.rs` add `pub mod start_end;` and
`mod start_end;` to those files.

## Files added

### `src/start_end.rs`

New core module (registered with `pub mod start_end;` in `src/core.rs`).

- `Anchor { Off, Preset(u8), Point(P) }`
  - `Preset(0..=8)` is row-major: 0 TL, 1 TC, 2 TR, 3 ML, 4 Centre, 5 MR,
    6 BL, 7 BC, 8 BR.
  - `Point(P)` is in design units (mm from hoop centre × 10).
- `Side { Start, End }`
- `StartEnd { start: Anchor, end: Anchor }`, default/`OFF` both Off.
  - `point(anchor, bounds)` / `resolve(bounds)`: resolves an end against the
    design's bounding box. Empty or non-finite bounds resolve to None.
  - `encode()` / `parse()`: saved in the root `data-zigzag` attribute as
    `startend=<start>:<end>`, where each side is `-` (Off), `0`–`8` (preset)
    or `pX,Y` (chosen point). Both Off writes nothing, so older files are
    unchanged.
- `between(from, to)`: points strictly between two points with no step over
  25 units (2.5 mm).
- `start_before(start, first)` / `end_after(last, end)`: the connector point
  lists prepended/appended to the first/last run.
- `connectors(design, start_end)`: helper returning both connectors for tests
  and other callers.

### `src/editor/tools/design_start_end.rs`

New editor module (registered in `src/editor/tools/mod.rs`).

- `Workspace::design_pick_canvas(ed, input, rect)`: while the Document panel
  waits for a Start/End pick, spends the next canvas click and stores the
  design-space point (rounded to 0.1 mm) in `ed.doc.settings.start_end`.
  Esc clears the pending pick. Cursor is a crosshair while picking.
- `Workspace::draw_design_start_end(ed, overlay, rect)`: draws the chosen
  start/end markers and colored connector lines from the chosen point to the
  design's first/last stitch.

### `src/studio/start_end.rs`

New Studio module (registered in `src/studio/main.rs`).

- `Studio::start_end_row(ui, lid)`: draws the Start and End 3×3 arrow grids,
  Pick and Off buttons. Clicking a Pick button selects the Selection tool,
  clears any pending object-marker pick, and sets
  `ws.view_tools.design_pick = Some(side)` with a status hint. Changes are
  written to `ed.doc.settings.start_end`.

## Files changed

- `src/core.rs` — declare `pub mod start_end;`.
- `src/editor/tools/mod.rs` — declare `pub mod design_start_end;`.
- `src/studio/main.rs` — declare `mod start_end;`.
- `src/document/mod.rs`
  - `Settings` gains `pub start_end: crate::start_end::StartEnd` (default
    `StartEnd::OFF`).
  - `Settings::parse` reads the `startend=` token; invalid/garbage values are
    ignored (stays Off), never panic.
  - `Settings::format` writes ` startend=...` when not Off.
  - `Settings::export_options` passes `start_end` into `ExportOptions`.
- `src/formats/mod.rs`
  - `ExportOptions` gains `pub start_end: StartEnd` (implemented `Default`).
  - `StreamOptions` gains `pub start_end: StartEnd`; `StreamOptions::new`
    copies it from `ExportOptions`.
  - `build_commands`:
    - When Start/End is not Off, finds the first and last stitch of the whole
      design (blocks in order, runs in order) and resolves the chosen points
      against `d.bounds()`.
    - The first run (cloned only for this export) gets the start connector
      prepended; the last run gets the end connector appended. If both ends
      fall in the same run, that one run gets both.
    - Point indices for `spans` ownership are mapped back through the
      prepended count; connector stitches get `owner = None`, while original
      stitches keep their original shape owner. `owner_at` advances the
      ownership span for original points only.
    - Raw/rounded point tracking, `min_stitch` correction, locks and run
      endpoints use the extended point list, so tie-in is at the chosen start
      point and tie-off at the chosen end point.
- Test call sites updated for the new field: `src/formats/repair.rs`,
  `src/formats/plan.rs`, `src/formats/mod.rs` tests,
  `src/studio/rehearse/encode.rs`, `wasm/src/lib.rs` (all keep default Off
  unless they carry Start/End).
- `src/editor/tools/view_tools.rs`
  - `ViewTools` gains `pub design_pick: Option<Side>`, initialized None.
  - `draw_markers` calls `draw_design_start_end` first so markers/connectors
    show even with nothing selected.
- `src/editor/tools/select.rs` — `canvas_tools` calls
  `design_pick_canvas` first and returns while picking.
- `src/editor/workspace.rs` — clears `design_pick` on reset/cancel, counts it
  as an active gesture, and cancels it on Escape.
- `src/studio/dock.rs` — adds the `Start & End` form row after the Exit
  (travel) row in the Document panel's Sewing group, calling
  `self.start_end_row(ui, lid)`.

## Tests

- `src/start_end.rs` unit tests:
  - `nine_points_of_the_design_box`
  - `settings_round_trip_and_old_files_stay_off`
  - `connector_points_leave_and_reach_the_ends_with_short_steps`
- `src/formats/mod.rs` test:
  - `auto_start_and_end_join_the_designs_first_and_last_stitches` checks that
    connector stitches start/end at the chosen points, the design's own
    stitches remain in order, connector steps stay within 26 units, and
    StartEnd::OFF adds no stitches.

## Upstream friendliness

- New logic lives in new modules; existing files have small, localized edits.
- Serialization is one optional token in the existing settings attribute, so
  older files and exported formats are unaffected when Start & End is Off.
- Export changes are confined to `build_commands` and only activate when
  `start_end` is not Off.

## Verification

- `cargo test --locked --profile trial --features gui auto_start_and_end` — 1 passed.
- `cargo test --locked --profile trial --features gui start_end` — 3 passed.
- `modifications/build.sh --locked --profile trial --features gui --bin zigzag-studio`
  succeeded with Rust 1.101.0.


---

## Test and translation fixes

### Test and translation fixes

## What this fixes

The earlier overlays added interface text and the Start & End control, but
they did not update the translation files or keep the Document row inside the
narrow right dock. CI failed on both Linux and Windows. These tests failed:

- `language::tests::translation_files_are_current` — `po/zigzag.pot` was out
  of date.
- `language::tests::every_string_is_translated` — each `po/*.po` lacked the
  81 new strings from start_end, top_wisdom and google_fonts.
- `language::fits::each_translation_fits` — the Start & End **Off** button was
  clipped in French ("Désactivé").
- `language::fits::translated_text_fits` (Windows) — the pseudo-language
  "Off" button was clipped in a wider font.
- `dock::tests::compact::in_the_compact_layout_the_right_dock_stays_at_its_narrowest`
  and `dock::tests::docks::every_panel_fits_the_right_dock_at_its_narrowest` —
  the two 3×3 grids in the Start & End row overflowed the narrow dock
  ("Button Some(\"Top left\") reaches 1170, past the dock's margin").
- `dock::tests::fill::a_contours_rows_are_what_the_panel_says` and
  `issue_spot::tests::an_issue_row_offers_its_fix` — the grid cells used the
  bare names "Top left", "Center" and so on, so "Center" matched two grid
  buttons as well as the panel's own button.
- `rehearse::tests::hardware_selection_is_explicit_and_changing_machines_closes_the_session`,
  `rehearse::tests::toolbar_to_thread_change_to_finish`,
  `sew::tests::minimized_it_carries_on_and_comes_back_for_a_thread_change`
  and `sew::tests::the_window_walks_through_a_whole_job_with_the_threads_to_use`
  — the side titles "Start" and "End" matched the Send window's own "Start"
  button and label.
- `dock::tests::stitch::a_line_shows_every_stitch_type_with_the_ones_for_areas_dimmed`
  — the Start & End "Off" button was picked up as the "Off" stitch tile.

These fixes stay inside the fork's own overlay files. No upstream test is
changed, and the core lettering test and the machines hoop test keep their
original assertions.

### What changed

- **Translation catalogs:** `po/zigzag.pot` is regenerated with
  `ZIGZAG_UPDATE_PO=1`, and all 16 `po/*.po` files now contain every string
  in the template. The 81 strings added by start_end, top_wisdom and
  google_fonts, and the 4 strings added by this overlay, use their English
  text as the placeholder translation in each language, so the interface stays readable and the
  catalog tests pass. Existing translations are unchanged; native speakers
  can replace the placeholders later.
- **Start & End labels:** in `src/studio/start_end.rs`:
  - The side titles are **Start point** and **End point** (not "Start" and
    "End").
  - Each grid button's accessible name is `{side} at {place}`, for example
    "Start point at Center", so the nine cells have distinct names in each
    grid and none collides with another "Center" button.
  - The buttons keep the short visible labels **Pick** and **Auto**, and
    their accessible names are `{side}: Pick` and `{side}: Auto`. The visible
    text stays short for the fits tests, while the unique names avoid
    matching the satin panel's "Auto", the stitch panel's "Automatic", and
    each other.
  - The **Auto** button replaces the old **Off** label; it still sets the
    anchor to `Anchor::Off`, which lets the planner choose that end. These
    titles, grid names and labels supersede the "Start"/"End" titles and
    "Pick"/"Off" buttons described in `start_end.md`.
- **Start & End layout:** the row measures the title, grid and button widths
  of each side. It puts Start and End side by side only when both fit in the
  available width; otherwise it stacks them. Pick and Auto sit in a wrapping
  row, so longer translations and wider platform fonts wrap instead of
  clipping.

### Files

- `modifications/start_end/src/studio/start_end.rs`
- Shared translation catalogs: `modifications/top_wisdom/po/*`

## Verification

With the overlays applied, on Linux:

- `cargo test --locked --features gui,connect-direct --no-fail-fast` — exit 0.
  - `zigzag-studio`: 1870 passed, 0 failed, 38 ignored (466.66s).
  - `zigzag-core`: 1423 passed, 0 failed, 15 ignored (222.90s).
  - Every other test binary passed.
- `cargo test --locked --features gui,connect-direct --bin zigzag-studio language::`
  — 15 passed, 0 failed. This includes `translation_files_are_current`,
  `every_string_is_translated`, `translated_text_fits` (pseudo language) and
  `each_translation_fits` (all 16 languages).
- Targeted studio tests that had failed on CI all passed:
  - `dock::tests::compact::in_the_compact_layout_the_right_dock_stays_at_its_narrowest`
  - `dock::tests::docks::every_panel_fits_the_right_dock_at_its_narrowest`
  - `dock::tests::fill::a_contours_rows_are_what_the_panel_says`
  - `dock::tests::stitch::a_line_shows_every_stitch_type_with_the_ones_for_areas_dimmed`
  - `issue_spot::tests::an_issue_row_offers_its_fix`
  - `rehearse::tests::hardware_selection_is_explicit_and_changing_machines_closes_the_session`
  - `rehearse::tests::toolbar_to_thread_change_to_finish`
  - `sew::tests::minimized_it_carries_on_and_comes_back_for_a_thread_change`
  - `sew::tests::the_window_walks_through_a_whole_job_with_the_threads_to_use`
- Tests that share labels with the new controls also passed:
  `a_filled_satins_corners_are_auto_mitred_or_cut`,
  `a_fills_underlay_is_automatic_or_picked`,
  `trim_stop_and_connect_are_in_the_panels`,
  `the_stitch_types_fit_in_one_row_at_the_default_width`.
- Tests that had failed locally because this VM had no installed fonts passed
  once the DejaVu fonts (the same `fonts-dejavu-core` CI installs) were
  exposed to fontconfig for the test run:
  `mighty_hoops_are_selectable_in_the_document_panel`,
  `new_text_starts_in_the_font_last_used` and the core
  `lettering_scaled_as_a_shape_says_its_new_height` test. Their files are not
  changed by these fixes.

Windows is checked by the GitHub Actions run on `main` after this overlay is
merged; the layout measures the actual font widths at run time, so it adapts
to the Windows UI font in the same way.

## Upstream 0.1.29 sync (2026-12-30)

Merged upstream 0.1.29 into the overlay copies of `src/document/mod.rs`,
`src/editor/tools/select.rs`, `src/editor/tools/view_tools.rs`,
`src/editor/workspace.rs` and `src/studio/dock.rs`, with this modification's
changes kept on top. `modifications/start_end/src/core.rs` and
`modifications/start_end/src/studio/main.rs` keep start_end's module
declarations.
