# more_shapes — More Shape Tools

## What this adds

The Shapes tool group now has five more shapes, for ten in all:

- **Triangle** — an upright triangle filling the drag box.
- **Diamond** — a rhombus filling the drag box, with points at the top,
  right, bottom and left.
- **Heart** — a heart with two round lobes, a center notch and a bottom
  point, made of smooth Bezier curves.
- **Arrow** — a solid block arrow pointing right.
- **Plus** — a plus sign with arms of equal thickness.

The existing shapes stay unchanged: **Rectangle**, **Ellipse**, **Polygon**,
**Star** and **Line**.

Overlay folder: `modifications/more_shapes/`

The overlay contains full copies of four changed files:

- `modifications/more_shapes/src/editor/tools/shapes.rs`
- `modifications/more_shapes/src/editor/icon.rs`
- `modifications/more_shapes/src/studio/shapes.rs`
- `modifications/more_shapes/src/studio/teach.rs`

## How the new shapes work

- Drag from a corner to draw the shape in that box. It is added as a closed,
  filled object and selected, like Rectangle and Ellipse.
- Hold **Shift** while dragging to make the box square (equal width and
  height).
- Hold **Option** while dragging to draw from the center.
- Click without dragging to open the size window and type an exact **Width**
  and **Height** in millimeters. The last typed size is offered again next
  time, as it is for Rectangle and Ellipse.
- The new shapes have no extra settings in the shape bar. Their icons sit
  in the shape bar and the Shape Tools flyout, in this order: Rectangle,
  Ellipse, Triangle, Diamond, Heart, Arrow, Plus, Polygon, Star, Line.
- They appear in Keyboard Shortcuts like the other shapes, with no default
  key. A person can give any of them a key there.
- **Arrow** points right in its box. Rotate it with the Rotate tool or the
  Transform panel to point another way.
- **Plus** keeps its arms the same thickness when the box is not square.
- **Heart** uses six anchors with Bezier handles. Its curve stays inside the
  drag box, so the typed width and height match the finished heart.
- Saving and exporting need no special handling: the new shapes are stored
  as normal filled paths.

## Changes in `src/editor/tools/shapes.rs`

- `ShapeKind` gains `Triangle`, `Diamond`, `Heart`, `Arrow` and `Plus`;
  `KINDS` grows from 5 to 10 entries.
- `ShapeKind::box_sized()` names the shapes whose dialog asks for width and
  height: Rectangle, Ellipse and the five new shapes.
- `box_shape()` builds the five new paths from a box. `drag_box()` handles
  Shift and Option for every box shape, and `closed_corners()` builds a
  closed path from corner points.
- Shift-dragging exactly across or exactly down now gives a square with
  area. Before, the zero axis stayed zero and made a flat shape. This fixes
  the new shapes and the existing Rectangle and Ellipse.
- `ShapeState::build()` and `build_exact()` handle the new shapes for drags
  and typed sizes.
- `describe()` shows width × height for the new shapes.
- `add_shape()` adds the new status messages:
  `Drew a triangle ({what}).`, `Drew a diamond ({what}).`,
  `Drew a heart ({what}).`, `Drew an arrow ({what}).` and
  `Drew a plus sign ({what}).`
- New tests:
  - `box_shapes_fit_their_box_and_close` checks bounds, closed paths,
    Shift squares and Option centering for all five shapes.
  - `axis_aligned_shift_drags_still_make_squares` checks exact horizontal
    and vertical Shift drags for the five new shapes, Rectangle and Ellipse.
  - `exact_sizes_and_names_cover_the_new_shapes` checks typed sizes and
    centers, names, icons and descriptions.

## Changes in `src/editor/icon.rs`

- New icons: `ShapeTriangle`, `ShapeDiamond`, `ShapeHeart`, `ShapeArrow` and
  `ShapePlus`. Each is added to `Icon::named` and drawn with the same thin
  outline style as the existing shape icons.

## Changes in `src/studio/shapes.rs`

- The exact-size window shows **Width** and **Height** for all box-sized
  shapes, including the five new ones.
- The last typed size is saved for every box-sized shape.
- New tests:
  - `every_shape_kind_is_in_the_bar_and_the_flyout` checks that all ten
    shapes have a bar choice with the right icon and translated name, a
    flyout entry, and a working choice change.
  - `clicking_a_new_shape_asks_for_width_and_height` clicks the canvas with
    Heart selected, checks the two size fields, types 12 × 8 mm, clicks OK,
    and checks the filled object and status message.
  - `new_shapes_draw_filled_objects_of_the_dragged_size` draws each new
    shape in the Studio harness and checks the filled object, its bounds and
    its status message.

## Translation catalogs

The shared catalogs in `modifications/top_wisdom/po/` are updated with 9 new
strings:

- `Diamond`, `Heart`, `Arrow`, `Plus`
- `Drew a triangle ({what}).`
- `Drew a diamond ({what}).`
- `Drew a heart ({what}).`
- `Drew an arrow ({what}).`
- `Drew a plus sign ({what}).`

`Triangle` already had an entry in `src/studio/settings.rs`. As with the
other fork-added strings, the new entries use the English text as the
placeholder translation in every language. `zigzag.pot` and all 16 `po/*.po`
files were regenerated and now match the source.

## Tests and verification

With all overlays applied and the translated catalogs in place:

- `cargo test --locked --profile trial -p zigzag-editor --features editor shapes`
  — 6 passed, 0 failed.
- `cargo test --locked --profile trial --features gui --bin zigzag-studio shapes::`
  — 8 passed, 0 failed.
- `cargo test --locked --profile trial --features gui --bin zigzag-studio language::`
  — 15 passed, 0 failed. This includes `translation_files_are_current`,
  `every_string_is_translated`, `each_translation_fits` and
  `translated_text_fits`.
- `modifications/apply.sh apply` / `revert` round trip works with more_shapes added.
- `cargo build --locked --profile trial --features gui --bin zigzag-studio`
  built `target/trial/zigzag-studio.exe` with the final more_shapes files.

## Live window check

A rebuilt `target/trial/zigzag-studio.exe` was opened in a new window. The
shape bar showed all ten icons in order, and each new shape was dragged onto
the canvas at 18 × 18 mm:

- Triangle — `Drew a triangle (18 × 18 mm).`
- Diamond — `Drew a diamond (18 × 18 mm).`
- Heart — `Drew a heart (18 × 18 mm).`
- Arrow — `Drew an arrow (18 × 18 mm).`
- Plus — `Drew a plus sign (18 × 18 mm).`

All five appeared as closed filled stitch objects with the expected shapes:
the heart had two round lobes and a clean notch, the arrow pointed right,
and the plus had even arms. The test window was closed without saving its
temporary drawing.

## Upstream 0.1.29 sync (2026-12-30)

Merged upstream 0.1.29 into the overlay copy of `src/editor/icon.rs`. The five
added shape icons stay beside upstream's new `Shapes` icon. The
`modifications/more_shapes/src/studio/teach.rs` copy keeps the test expectation
listing the five added shape names.
