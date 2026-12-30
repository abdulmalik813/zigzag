# Use the Top Wisdom name everywhere

The old printer name is gone from the window, the code, the file names, and
the catalogs. Everything uses **Top Wisdom** or **Top Wisdom Connect**.
This change ships in version 0.1.30; see `packaging/releases/0.1.30.md`.

## Visible text

- The Settings description now says `Manage the files on a Top Wisdom /
  RICOMA embroidery printer over the network on port 222.`
- The page description says `Find a Top Wisdom / RICOMA printer on port 222,
  download files from it, or upload files to it.`
- The **Send to Machine** hover text says `Find a Top Wisdom / RICOMA
  printer and manage the files on it`.
- The 16 `.po` files and `zigzag.pot` were regenerated. The three changed
  strings have English placeholders. Obsolete catalog entries for the old
  strings were removed.

## Code and files

- The printer module is now `src/studio/wlan/top_wisdom.rs`, and its
  protocol is in `src/studio/wlan/top_wisdom/protocol.rs`.
- `Page::TopWisdom`, `Section::TopWisdom`, `Then::TopWisdomUpload`,
  `Then::TopWisdomDownload`
- `WlanSend::top_wisdom`, `open_top_wisdom_connect`, `top_wisdom_panel`,
  `settings_top_wisdom`, `top_wisdom_upload_files`,
  `top_wisdom_download_chosen`
- Widget IDs and thread names use `top-wisdom-*`. Temp files use
  `.top-wisdom-part` and `.top-wisdom-old`, and test temp folders use
  `top-wisdom-*`.
- The overlay copies in `modifications/top_wisdom` were renamed to match.
  The `modifications/top_wisdom/po` catalogs were also updated so no file in
  the repo keeps the old name. Empty directories in
  `modifications/overlay_system` were removed.
- `modifications/md/top_wisdom.md` uses the new names.
  `packaging/releases/0.1.29.md` no longer mentions the old name.

## Verification

- `language::` (studio): 15 passed, 0 failed.
- `wlan::top_wisdom::` (studio): 16 passed, 0 failed.
- Overlay apply/revert round trip checked with `modifications/apply.sh`.
