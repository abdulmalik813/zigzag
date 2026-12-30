# google_fonts — Google Fonts in the Font Explorer

## What this adds

A full Google Fonts list and a new **Google Fonts** section in the Font
Explorer:

- **Entire Google Fonts catalogue:** all 1,961 families from Google Fonts'
  public metadata (`fonts.google.com/metadata/fonts`), captured on
  2026-12-29 and bundled as `src/cloud/google-fonts.json`.
- **Weights and styles:** every family lists its weight/style faces (for
  example Roboto: 100–900 with italics; Bebas Neue: 400 only). The metadata
  also carries each family's category, variable-font axes, character
  subsets, designers, popularity and date added.
- **New Font Explorer library switch:** a segmented control at the top of
  Font Explorer chooses **On this computer** or **Google Fonts**. The local
  list works as before. The Google Fonts list shows all families with their
  weights and italic availability; search and the category filter
  (Serif, Sans serif, Script, Display, Monospace) work on it too.
- **Hover details:** hovering a Google family shows its full category,
  weight list, styles, axes, subsets, designers, popularity rank and date
  added.
- **Download on pick:** clicking a Google family downloads its TTF files
  from Google Fonts, shows its preview, and lets **Use Font** apply it.
  Downloaded files are kept in ZigZag's settings folder under
  `fonts/google/<family-slug>/<weight>.ttf` (or `<weight>i.ttf` for italic)
  and load at the next launch with the other kept fonts.
- **Documents and the main font menu:** a design or agent that names a
  Google family downloads it through the existing font pipeline. Once
  downloaded, the family is in the normal font menu like any other font
  here. Google families count as shared in the Share panel's "only on this
  computer" notice.

Overlay folder: `modifications/google_fonts/`

The overlay contains full copies of changed files and the new files:

- `modifications/google_fonts/src/cloud/google_fonts.rs` (new)
- `modifications/google_fonts/src/cloud/google-fonts.json` (new, 1,961 families)
- `modifications/google_fonts/src/cloud/mod.rs`
- `modifications/google_fonts/src/cloud/fonts.rs`
- `modifications/google_fonts/src/studio/fonts.rs`
- `modifications/google_fonts/src/studio/font_explorer.rs`
- `modifications/google_fonts/src/document/lettering.rs`
- `modifications/google_fonts/src/studio/lettering.rs`

## How downloads work

Google's metadata does not include file URLs, and bundling the font files
would add hundreds of megabytes. Instead, when a family is needed, ZigZag
asks Google Fonts' CSS API for the faces lettering uses:

- regular (400) and bold (700) normal,
- regular (400) and bold (700) italic, or the nearest weight the family
  has when 400 or 700 is missing.

The request is:

`https://fonts.googleapis.com/css2?family=<encoded family>:ital,wght@<faces>`

With ZigZag's user agent, Google answers with `format('truetype')` URLs on
`fonts.gstatic.com`. ZigZag downloads those TTF files, checks that each
file is readable and contains the requested family name, writes it whole
(next to it, then rename), and registers it with the existing font
database. Downloads only happen on first use; later launches reuse the
cached files.

The Google list needs no zigzag.diy server or account, so it also works in
builds made from source. A downloaded family needs
an internet connection only the first time.

## Changes in `src/cloud/google_fonts.rs`

New module declared in `src/cloud/mod.rs`:

- `GoogleFont`: family, category, faces (weight + italic), axes, subsets,
  designers, popularity, date added. A few variable families carry a stray
  `1` weight key from the axis minimum; keys below 100 are ignored so weight
  text reads `100–900` instead of `1, 100, …, 900`.
- `all()` / `find(family)`: the bundled list, parsed once and sorted by
  name; case-insensitive lookup.
- `weights()`, `weight_range()`, `weights_text()`, `has_italic()`, `slug()`.
- `files_to_fetch()`: picks the regular/bold/italic faces lettering uses.
- `css_url()` and `parse_css()`: builds the Google CSS request and reads
  each `@font-face` block's style, weight and HTTPS gstatic TTF address.
- `fetch_family()`: downloads missing faces into `dir/google/<slug>/`,
  checks each is a valid font of the family, writes it atomically, and
  returns the kept file paths.

## Changes in `src/cloud/fonts.rs`

- `FontStore` gains Google download tracking (`getting_google`,
  `google_getting()`, `Done::GoogleFamily`).
- `fetch(family)` checks the zigzag.diy catalogue first, then falls back to
  Google Fonts, so document fonts and agent-picked fonts can be Google
  families too.
- `fetch_google(family)` downloads one Google family in the background
  without requiring a zigzag.diy server.
- `poll()` registers downloaded Google fonts with `svg::add_fonts` and
  reports them through the existing `Arrived` result, so open documents
  redraw and the font menu updates.
- Each `Done::GoogleFace` carries its family name. `FontStore::take_face_updates()`
  returns the families whose files gained a face since the last call, so the
  Explorer refreshes only those rows.
- `busy()` includes Google downloads.
- `only_here()` treats a family in the Google list as shared.

## Changes in `src/studio/fonts.rs`

- `fetch_google_font(family)`: starts a Google download for the Explorer
  (or returns true when the family is already here) and sets the status
  line while downloading.

## Changes in `src/studio/font_explorer.rs`

- New `Library::{Local, Google}` state and an "On this computer" /
  "Google Fonts" segmented switch under the Font Explorer title.
- Local rows are built by the existing logic (moved into `local_rows()`).
  Google rows are built from the bundled metadata in `google_rows()`,
  including each family's available Regular/Bold/Italic/Bold Italic styles
  and category.
- The two row lists swap when the switch changes; switching back to local
  rebuilds local rows so newly downloaded fonts appear there.
- `sync_google()` keeps Google rows in step with download completion and
  failures from the font store. In one pass it changes only the rows whose
  state or faces changed, checks glyph support for a newly arrived family in
  place, and refreshes only that row's cached preview (via the row's
  `faces_rev` in `Key`). It never clears the whole preview cache, `supported`
  checks or the scroll state while automatic downloads finish.
- `Previews::poll()` ignores finished thumbnails whose `faces` generation is
  no longer current, so an old in-flight preview cannot replace a refreshed
  one.
- Google rows show `Download · <weights> · Italic` (or `Download`) until
  downloaded, `Downloading…` while fetching, then the normal stitch
  preview. Selecting a missing row starts the download.
- `google_details()` and `google_tip()` format weights and full metadata.
- Previews and glyph-compatibility checks run only for fonts that are here;
  missing Google families are listed without checking their glyphs.
- Clicking **Use Font** works with Google families; picking one starts its
  download and the existing stand-in/reload flow fills it in.

## Tests

- `src/cloud/google_fonts.rs`:
  - `the_whole_google_fonts_list_is_bundled_with_weights_and_categories`
    checks 1,900+ families, sorted order, Roboto weights 100–900 with
    italics, Playfair Display's `wght` axis, and lookup.
  - `a_familys_regular_and_bold_faces_are_chosen_and_listed_in_its_css_address`
    checks face selection and the CSS URL.
  - `google_css_gives_each_faces_weight_style_and_ttf_address` checks CSS
    parsing and rejects non-gstatic URLs.
  - `fetching_a_google_family_keeps_its_checked_ttf_files_and_reuses_them`
    checks validation, cache reuse and the no-network second call.
- `src/cloud/fonts.rs`:
  - `a_google_font_downloads_without_a_zigzag_catalogue` checks the
    `FontStore::fetch` Google fallback, background poll and cache file.
- `src/studio/font_explorer.rs`:
  - `font_explorer_has_the_whole_google_fonts_list_with_weights_and_categories`
    checks the Google switch, all families listed, Roboto's styles and
    weight text, search and category filter, and switching back.
  - `font_explorer_downloads_a_google_family_when_it_is_picked` checks
    clicking a Google row downloads it, keeps the TTF, marks the row here,
    and **Use Font** picks it.
  - `font_explorer_google_scrolling_keeps_previews_and_position_while_families_download`
    scrolls the Google list, waits for newly visible rows to download two
    faces each, and checks that all rows stay listed, the scroll position
    stays put, the revision does not change, cached previews stay cached,
    and a newly downloaded row receives its own refreshed preview.

## Verification

- `cargo test --locked --profile trial --features gui --no-run` succeeds
  with the overlays applied.
- Focused tests passed with the overlays applied:
  - `cloud::google_fonts` — 4 passed.
  - `cloud::fonts::tests` — 2 passed.
  - `font_explorer_` — 17 passed, 2 ignored (the pre-existing timing tests;
    before the scrolling fix added its regression test).
- The Google Fonts CSS/TTF responses for several families (Roboto,
  Playfair Display, ABeeZee, Noto Sans JP, Anton, M PLUS 1p) were checked
  with curl to confirm TTF format, face ordering, and family names.
- Not tested in a live running GUI or with a real network download inside
  the app; the download path was tested with mocked HTTP responses.

## Notes and limitations

- The app's lettering settings have Regular/Bold and Italic/Bold Italic
  styles. The Google list shows every weight from the metadata, while a
  download fetches the regular/bold and italic faces lettering can use.
- New interface text is wrapped in `tr`/`tr!`. The overlay does not update
  `po/zigzag.pot` or the `po/*.po` translations (the start_end and top_wisdom
  overlays did not either), so the language tests still report missing
  translations until that is done.

## All weights and live previews

The Google Fonts work now also covers:

- **Live previews while scrolling:** visible Google rows start downloading
  automatically as they enter the list, with at most two families at once.
  A failed family is not retried automatically until it is clicked again.
- **All faces:** `files_to_fetch` returns every weight, upright and italic.
  Faces download in priority order (400 upright, 700 upright, 400 italic,
  700 italic), and each saved face is registered and refreshes previews
  while the rest still download.
- **Style menu:** a Google row lists every weight and italic face the family
  offers. Picking a missing weight starts downloading it; older cached
  families are topped up when their style changes.
- **Text weight model:** `TextSpec` has an optional numeric `weight` field
  (100–1000), written to SVG as `font-weight="<number>"` and saved in
  lettering tokens. When unset, the old bold/normal output is unchanged.
  Toggling Bold in the lettering panel clears the numeric weight.

These changes live in the existing `google_fonts` files plus the two
lettering files listed above; they were folded here instead of adding a new
overlay folder.
The font files were parsed with `rustfmt --edition 2024 --config
skip_children=true --emit stdout`; the UI and previews were not visually
checked here.

## Scrolling fix

Scrolling the Google Fonts list starts automatic downloads for the rows that
come into view. Every downloaded face used to make `sync_google()` clear
`supported`, bump the preview revision, clear all cached preview pictures and
force a new glyph check for every font. While scrolling, previews blanked and
restarted repeatedly and the list could flicker or move as rows dropped out
of `filtered()` and came back.

Now `sync_google()` updates the affected rows in place in one pass: glyph
support is checked for the newly arrived family alone, only that row's
preview key changes (`faces_rev`), and other rows keep their previews and
list membership. `Previews::poll()` also drops finished thumbnails for a
stale `faces_rev`. The filtered list and scroll offset therefore stay put
while families download.

The changelog line is in `modifications/canvas_cursor/CHANGELOG.md`, the
final combined `CHANGELOG.md` copy. The `src/studio/lettering.rs` copy there
keeps the Google Fonts changes on top.

Checks run with the overlays applied:

- `cargo test --locked --profile trial --features gui --bin zigzag-studio font_explorer_`
  — 18 passed, 2 ignored.
- `cargo test --locked --profile trial -p zigzag-core cloud::` — 9 passed.

## Upstream 0.1.29 sync (2026-12-30)

Merged upstream 0.1.29 into the overlay copies of
`src/document/lettering.rs` and `src/studio/lettering.rs`, with this
modification's font changes kept on top. `lettering.rs` keeps the bold toggle
that clears the chosen weight.
