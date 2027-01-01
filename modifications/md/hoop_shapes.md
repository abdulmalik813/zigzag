# hoop_shapes — Add square, rounded square and circle hoops

## What this adds

In **Settings › Machines**, a machine's **Hoops** part can now add hoops as:

- **Square** — a plain rectangle, sized by width and height.
- **Rounded square** — a rectangle with rounded corners, sized by width,
  height and corner radius.
- **Circle** — a round hoop, sized by its diameter.

The shape menu sits in the **Add** row, followed by the size fields and the
**Add Hoop** button. Choosing **Circle** shows one **Diameter** field instead
of width and height. Choosing **Rounded square** shows a **Radius** field.
Hoops and the design board can be larger than 1000 × 1000 mm, up to
5000 × 5000 mm, and a rounded hoop's corner radius can be up to 2500 mm.

A square adds to the machine's plain hoop list. A rounded square or circle
adds to its shaped hoop list, so it appears in the Hoop menu and is used for
hoop fitting by its real outline. These hoops can be removed in the same
list. Rounded and round hoops show their shape in the list and the Hoop menu;
a rounded hoop also shows its corner radius.

Overlay folder: `modifications/hoop_shapes/`

## Overlay files

- `modifications/hoop_shapes/src/studio/settings.rs` is a combined copy of
  `modifications/top_wisdom/src/studio/settings.rs`, keeping the Top Wisdom
  settings section on top.
  - Adds `NewHoopKind` (`Square`, `Rounded`, `Circle`) and `NewHoop` (size,
    kind and radius) for the state of the Add row. Radius is clamped to
    0.5 mm through half the shorter side (at most 2500 mm).
  - The Add row has a **Shape** menu, width and height fields (or one
    **Diameter** field for a circle), a **Radius** field for a rounded square,
    and **Add Hoop**.
  - The Add button is disabled when the machine already has that hoop, shape
    and all.
  - New tests `a_circle_hoop_needs_only_its_diameter`,
    `settings_starts_the_hoop_form_from_the_documents_hoop` and
    `adding_hoops_can_make_a_rounded_square_or_circle` cover circle and
    rounded-square values, radius clamping, document defaults, and typed
    radius and diameter in the real Settings window.
- `modifications/hoop_shapes/src/machine/profile.rs`
  - Adds `same_shaped_hoop` to compare hoop size and shape (rounded radius
    within 0.005 mm).
  - Adds `Profile::has_exact_hoop` and `Profile::add_hoop`. Plain rectangles go
    to `hoops`; other shapes go to `shaped_hoops`. A duplicate changes
    nothing.
  - New test `adding_hoops_keeps_squares_and_shapes_apart`.
- `modifications/hoop_shapes/src/hoop.rs` — raises the hoop side range from
  10–1000 mm to 10–5000 mm and the rounded corner radius to 2500 mm, with
  `SIDE_MM` and `MAX_RADIUS_MM` as the shared limits. Tests cover hoops and
  radii above 1000 mm and reject those above the new maximum.
- `modifications/hoop_shapes/src/main.rs`, `src/studio/sizes.rs`,
  `src/editor/tools/agent.rs` — update the custom hoop error messages to
  10 to 5000 mm; `modifications/print_split/src/studio/tools.rs` updates the
  agent schema and its custom hoop test.
- `modifications/hoop_shapes/src/studio/view_tools.rs` extends
  `the_hoop_menu_has_the_standard_hoops_and_custom_takes_any_size` to check
  that a 2000 × 1500 mm custom board is saved and read back.
- `modifications/hoop_shapes/src/editor/machines.rs`
  - `shape_word` names a rounded hoop `rounded` in English and translated UI.
- `modifications/hoop_shapes/src/studio/machines.rs`
  - `shaped_hoop_name` shows `rounded (R{radius})` for a rounded hoop.
  - New test `a_rounded_hoop_says_its_radius_in_labels`.
- `modifications/apply.sh` adds `hoop_shapes` after `top_wisdom`.
- `modifications/canvas_cursor/CHANGELOG.md` and root `CHANGELOG.md` get the
  0.1.40 entry.
- `modifications/canvas_cursor/docs/studio.md` describes the new hoop shapes.
- `modifications/top_wisdom/po/zigzag.pot` and all 16 `po/*.po` files get the
  new strings.

## Translation strings

New entries in the shared catalogs:

- `Rounded square`
- `Diameter`
- `Diameter of the hoop's sewing field`
- `New hoop diameter`
- `Shape of the hoop's sewing field`
- `Corner radius of the hoop's sewing field`
- `New hoop radius`
- `{size} · rounded (R{radius})`
- `rounded` (context `hoop`)

As with the other fork-added strings, the new entries use the English text as
the placeholder translation in every language.

## Tests and verification

With all overlays applied:

- `cargo test --locked --profile trial --features gui --bin zigzag-studio a_circle_hoop_needs_only_its_diameter`
  — 1 passed, 0 failed.
- `cargo test --locked --profile trial --features gui --bin zigzag-studio settings_starts_the_hoop_form_from_the_documents_hoop`
  — 1 passed, 0 failed.
- `cargo test --locked --profile trial --features gui --bin zigzag-studio adding_hoops_can_make_a_rounded_square_or_circle`
  — 1 passed, 0 failed.
- `cargo test --locked --profile trial --features gui --bin zigzag-studio a_rounded_hoop_says_its_radius_in_labels`
  — 1 passed, 0 failed.
- `cargo test --locked --profile trial --features gui --lib adding_hoops_keeps_squares_and_shapes_apart`
  — 1 passed, 0 failed.
- `cargo test --locked --profile trial --features gui --bin zigzag-studio language::tests::`
  — 12 passed, 0 failed.
- `cargo test --locked --features gui,connect-direct --no-fail-fast`
  — passed (studio, library and crate tests).
