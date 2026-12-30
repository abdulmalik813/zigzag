# canvas_cursor — Tool cursors only over the canvas

## What this fixes

Tool cursors used to change over the whole window. With the Type tool, the
pointer was an I-beam even over the menus and side panels. With the Hand tool
or Space held, the pointer was a grab hand over the whole app. The note
annotation crosshair also showed over the panels.

Now these cursors show only over the canvas (or while a drag that began on the
canvas is active):

- Type and Type on Path: the I-beam.
- Hand tool: Grab / Grabbing.
- Space pan: Grab / Grabbing.
- Note annotation: Crosshair, Grab / Grabbing.
- System cursors requested by canvas tools (`apply_ws_cursor`).
- Custom canvas cursors (Pen, Measure, Shape, Rotate, Fill Angle and others)
  keep their existing canvas-only rule in `paint_cursor`.

Over the panels, windows and other parts of the app, the pointer is whatever
that part asks for, or the normal arrow.

Overlay folder: `modifications/canvas_cursor/`

## Files in this modification

- `src/studio/cursors.rs`: adds `pointer_on_canvas(input)`: the pointer is
  dragging or pressing from the canvas, or hovering in the canvas rectangle
  (not on a ruler strip or panel). Reuses it in `paint_cursor`.
- `src/studio/snap.rs`: makes `apply_ws_cursor` discard tool cursors when the
  canvas is not active. Also has widget tests for the Type, Hand, Pen,
  Measure and Space pan cursors over the canvas, over a panel, over the ruler
  strip, and while dragging from the canvas onto a panel.
- `src/studio/app.rs`: adds `Studio::canvas_active`, set each frame from the
  canvas pointer state, and gates the Space pan cursor on it. Also resets it
  at the start of each frame.
- `src/studio/lettering.rs`: sets the Type cursor only when
  `pointer_on_canvas(input)` is true.
- `src/studio/review.rs`: sets the note annotation Crosshair / Grab only when
  `pointer_on_canvas(input)` is true. Also has a widget test for the crosshair
  over the canvas and over a panel.
- `docs/studio.md`: notes that tool cursors show only over the canvas.
- `CHANGELOG.md`: adds the 0.1.38 cursor fix line and keeps the 0.1.39
  release lines.

The `src/studio/app.rs`, `docs/studio.md` and `CHANGELOG.md` copies start from
the combined copies owned by `split_large` and keep its split changes on top.
The `src/studio/lettering.rs` copy starts from the combined copy owned by
`google_fonts` and keeps its font changes on top. `src/studio/cursors.rs`,
`src/studio/snap.rs` and `src/studio/review.rs` are new overlay copies with no
earlier owner.

## Tests and verification

With all overlays applied:

- `cargo test --locked --features gui,connect-direct --bin zigzag-studio snap::tests::`
- `cargo test --locked --features gui,connect-direct --bin zigzag-studio review::tests::the_annotation_crosshair_shows_only_over_the_canvas`
- Existing route/cursor tests in `app.rs` and review tests.

The tests use `egui_kittest` and check `platform_output.cursor_icon` while the
pointer is over the canvas and while it is over the panel beside it.
