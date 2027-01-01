# print_split — Split Print Template across pages

## What this adds

**File › Print › Template…** now splits a design that is too big for one
page across several pages of the chosen paper:

- **Pages › Split across pages** is on by default. A design that fits one
  page still prints as one ordinary template sheet. A design that does not
  fit is cut into a grid of rows and columns, one tile per page.
- **Overlap** sets how much neighbouring pages share, 0–100 mm in 0.1 mm
  steps. The default is 1 mm. The overlap is printed on both pages so the
  pieces can be lined up and joined.
- The pages use the chosen paper at real size (A4 or Letter, upright or
  turned to use fewer pages). Each page has the same layout as the
  single-page template: the tile's stitches, a border and clipped outline,
  the center cross, rulers, and the header and footer. The split area covers
  the stitches, the outline and margin, and the start point, so the cut
  line is printed on the outer pages. The header adds the page number and
  tile size. A page with only the chosen start point is kept so its cross
  prints.
- The preview has **Previous page** and **Next page** buttons when there is
  more than one page, and shows `Page X of Y`.
- **Print…** writes all pages into a temporary PDF and opens it in the
  system's PDF viewer to print. **Save PDF…** writes all pages into one
  multi-page PDF at a chosen place.
- The multi-page caption under the preview says to join the pages at the
  overlap and names the small circled cross that marks the design's sewing
  start.
- Old temporary template PDFs (a day old) are removed quietly on the next
  Print.

### Start-point cross

Each split page that contains the design's sewing start marks it with a
small cross and circle. The start point comes from the **Start & End**
modification's **Start point** when one is selected (a preset box point or
a picked point). When Start is **Off**, the design's first stitch is used.
The End point is not marked.

The single-page template is unchanged; it still shows only the cross at the
hoop's center.

### Agent export

`export` with `format: "template"` accepts:

- `split_pages` (boolean, default `true`): split a design too large for one
  page, or refuse it with the old "does not fit" error when `false`.
- `overlap_mm` (number, 0–100, default 1): overlap between split pages.

The answer says `Split across N pages.` when more than one page is written.
The agent uses the same Start & End start point for the cross.

## Files

Overlay folder: `modifications/print_split/`.

- `src/formats/pdf.rs` — adds `pdf::write_pages(&[Sheet])`; `write` keeps
  the exact one-page object order and calls `write_pages`.
- `src/formats/template.rs` — adds `OVERLAP_DEFAULT_MM`,
  `OVERLAP_MAX_MM`, `SplitPages`, `SheetError::SplitOverlap`,
  `SheetError::SplitTooLarge`, `design_start`, `pages`, and `pdf_pages`.
  `Stitches` gains `first`; `TemplateOptions` gains `start`.
- `src/formats/template/split.rs` (new) — tile grid from the paper's usable
  room, clipping of stitches and outline by tile (Liang–Barsky), page
  layout, start-point marker, and tests.
- `src/studio/template_ui.rs` — Split across pages checkbox, Overlap field
  (units-aware `drag_mm`), page preview and navigation, Print to temporary
  PDF, Save PDF, join-at-overlap caption, warnings for split errors, and
  tests.
- `src/studio/tools.rs` — `export` template schema and descriptions with
  `split_pages` and `overlap_mm`, validation, and a test.
- `src/studio/guide.rs`, `docs/agents.md` — describe split printing and
  the agent options.
- Shared overlay files also updated:
  - `modifications/canvas_cursor/src/studio/app.rs` — `write_template`
    takes `split` and `overlap_mm`, uses `template::design_start` and
    `template::pages`, writes with `pdf::write_pages`, and returns the page
    count.
  - `modifications/canvas_cursor/docs/studio.md`, `CHANGELOG.md` — describe
    the split template option.
  - `modifications/hoop_shapes/src/studio/settings.rs` — saves
    `template_split` and `template_overlap_mm` preferences.
  - Shared `modifications/top_wisdom/po/*` and `po/*` — new interface
    strings and English placeholder translations.

## Tests

- `formats::template::split::tests` covers overlap geometry, start marker
  on the chosen start tile or first-stitch tile, the outline on outer pages,
  a start point outside the stitches, other-paper fit not splitting,
  invalid overlap and over-limit designs, and multi-page PDF output with a
  valid xref.
- `template_ui::tests` covers splitting a large design, page navigation,
  printing one multi-page PDF to the viewer, saving one multi-page PDF, the
  join-at-overlap and start-cross caption, keeping the window when the viewer
  cannot open, and the old warning when split is off.
- `tools` tests cover agent split options and bad input.

## Verification

With overlays applied:

- `cargo test --locked --features gui,connect-direct --bin zigzag-studio template_ui::`
  — 15 passed (split, page navigation, Print to a temporary multi-page PDF,
  Save PDF, join-at-overlap and start-cross caption, viewer failure, and
  split-off warning).
- `cargo test --locked --features gui,connect-direct --bin zigzag-studio guide::`
  — 11 passed.
- `language::` (studio) — 17 passed; the new strings are translated in all
  16 languages.
- `cargo test --locked --features gui,connect-direct --no-fail-fast` — run
  before the final caption, pointer, and viewer edits: all targets passed
  except one unrelated flaky library test in the studio run
  (`library::tests::cloud_double_click_opens_one_in_both_views_and_return_opens_the_selection`,
  "Badge" instead of "Leaf"); it passed alone. Studio: 2015 passed, 1 failed,
  38 ignored; core library: 1575 passed, 16 ignored; all other targets passed.
  After the final edits, `template_ui::` (15), `split_large::` (7), `guide::`
  (11), and `language::` (17) passed.
- `modifications/apply.sh` apply/revert round trip passed.

Not viewed in a running desktop app; the PDF and window are covered by unit
and kittest tests.

## Limits

- Up to 20 rows and 20 columns (400 pages). A design that needs more, or an
  overlap that leaves no room for a tile, shows "The design is too large to
  split across pages."
- The split pages keep the template's rulers and center cross, so the tile
  size leaves room for them; the split grid uses fewer pages when the paper
  is turned only if that makes fewer pages.
