# top_wisdom — Top Wisdom Connect (Top Wisdom / RICOMA printers)

## What this adds

**Top Wisdom Connect** manages the files on a Top Wisdom / RICOMA embroidery
printer over the network on TCP port 222, using the protocol decoded from
the supplied EMB Link installer (`TopEmbLink.exe`).

You can open it in three ways:

1. **Settings › Top Wisdom Connect** — a summary of the selected printer and an
   **Open Top Wisdom Connect…** button.
2. The **Top Wisdom Connect** link in the **Send to Machine** window's bottom band.
3. The **Top Wisdom Connect** page itself in the Send window (its title bar says
   “Top Wisdom Connect” and has the usual Back button).

When the page opens it searches for a printer automatically (unless one is
already selected, in which case it reads that printer's file list again).

### Searching and connecting

- **Search Network** probes TCP port 222 on every address of this computer's
  local `/24` subnet (found from the default route) and on `192.168.2.x`
  (EMB Link's printer network). A host counts as a printer when it answers
  the connection with a command 3 status frame.
- You can type an IP address (or `host:port`, or a pasted URL) and press
  **Connect**. The `:222` suffix is stripped; port 222 is always used.
- Found printers appear as a list with their ready state and file count; if
  exactly one is found it is connected automatically. A new scan replaces
  the old list (a manually addressed, selected printer is kept in it).
- A search can be cancelled by connecting to a typed address. Progress is
  shown as a bar.
- Search covers the computer's default-route `/24` and `192.168.2.x`. On a
  computer with several network interfaces, a printer on another subnet is
  reached by typing its IP address.

### Reading and downloading files

- Connecting sends the session start (command 12), reads the directory in
  pages (command 8 → command 9) until the reported total is reached, and
  ends the listing (command 5).
- Each file row shows the name and size, with **Download**.
- Download asks where to save through ZigZag's file dialog, requests the
  file with command 11 using its stored ID, and writes command 0 data
  chunks until the final-chunk flag is set. Bytes go to a `.top-wisdom-part`
  temporary file first and replace the chosen destination only after the
  received length matches the listing; an existing destination is moved to
  a `.top-wisdom-old` backup until the new file is in place and put back if the
  final rename fails, so a failed read leaves the old file untouched and
  nothing half-written under the chosen name.

### Uploading files and conflicts

- **Upload Files…** picks one or more local files.
- Before each upload the chosen name is checked against the printer's file
  list (case-insensitive, using the same 14-byte name field rule as EMB
  Link). A file already on the printer is not overwritten without asking.
- If the name is already present, a warning dialog says “File Already on
  Printer” and asks whether to override it. **Override** uploads the new
  contents under the existing name; the text field instead suggests a free
  name such as `design-2.dst`, and **Upload** checks the new name again
  before accepting it. Cancel cancels the remaining upload queue.
- If the name cannot fit the printer's name field (more than 8 base
  characters before a 3-letter extension, or more than 14 characters
  without one, non-ASCII characters, etc.), the same dialog asks for a new
  name and does not offer Override.
- Uploads send the file in command 0 chunks of at most 1024 bytes, with the
  counter starting at 1, total size in header bytes 4..=7, filename in
  bytes 13..=26, and the final chunk flagged in byte 12; chunks are paced
  10 ms apart like EMB Link. Afterwards the directory is requested again
  to refresh the list.
- The printer's listing is read one more time immediately before the first
  data chunk. If a conflicting file appeared in the meantime, the protocol
  returns the fresh listing and the window asks whether to override it or
  use a new name. Choosing Override sends the same name with the overwrite
  flag, skipping that check.
- Multiple selected files are queued; each one is checked in turn against
  the refreshed list.
- Split Large Design's **Upload to Printer** exports DST tiles (Top Wisdom
  printers take DST) and queues them with short printer names (`R1C1.dst`,
  `R1C2.dst`, …) while the files on disk keep their
  `{stem}_row{row}_col{col}.dst` names. A queue can wait before a printer is
  connected: Top Wisdom Connect opens, searches or connects, and starts the
  upload when a printer answers. Waiting files do not block the search or
  connection.
- Real printer check at `192.168.2.43:222`: uploading a split folder as PES
  (`R1C1.pes`) failed: the printer closed the connection on the first chunk
  and port 222 stopped answering until the printer was restarted. The same
  split exported as DST uploaded all four tiles (`R1C1.dst` to `R2C2.dst`)
  and the refreshed file list showed them beside `mosaic.dst`.

## Decoded EMB Link protocol (for reference)

Raw TCP on port 222, big-endian, 50-byte header followed by at most 1024
bytes of payload:

| Header bytes | Meaning |
| --- | --- |
| 0..=1 | command |
| 4..=7 | whole file size for command 0 data packets |
| 8..=11 | packet counter: chunks start at 1; command 11 download request uses a counter starting at 1; simple commands use 0 |
| 12 | final-chunk flag for command 0 (1 on the last chunk, 0 otherwise); 1 on commands 2, 5, 8, 12; 0 on command 11 |
| 13..=26 | filename field: first 8 base bytes at 13..=20 plus 3 extension bytes at 21..=23 when the name is longer than 4 and has a dot 4 from the end; otherwise up to 14 bytes |
| 27..=28 | directory total count in command 9 |
| 29..=30 | payload length |
| 31..=32 | auto-incrementing global sequence number |
| 33..=49 | zero |
| 50.. | payload |

Commands:

- `0` — file data, in either direction, payload ≤ 1024 bytes; the printer
  does not acknowledge chunks.
- `2` — keep-alive (printer answers 3); not needed by Top Wisdom Connect.
- `3` — status, also sent by the printer as soon as the socket opens:
  file count in bytes 13..=14, state code in byte 16 (1 and 8 mean ready),
  informational values in bytes 19..=22 and 23..=26.
- `5` — directory listing finished.
- `8` — request one page of the directory listing.
- `9` — one page of the directory listing: 20-byte entries at payload
  offset 0: name in 12 bytes (trimmed of NULs and spaces), stored ID in
  bytes 12..=13 (actual ID is that value + 1), 32-bit size in bytes
  14..=17. The client requests pages until the parsed entry count reaches
  the total count, then sends command 5.
- `11` — request a download: stored file ID in header bytes 13..=14,
  counter 1, flag 0; the printer replies with command 0 chunks until the
  final-chunk flag is set.
- `12` — start a session, sent once after connecting and before the first
  command 8.

Session order: connect → receive unsolicited command 3 → command 12 →
command 8/9 pages → command 5. Uploads add command 0 chunks and then
another command 8/9/5 listing pass (no second command 12). The decoded
reverse-engineering files (the EMB Link installer, extracted program
files and disassembly dumps) were temporary and were removed after the
protocol implementation was written.

Assumption not testable without the printer: sequence numbers start at 0,
keep-alive command 2 is not sent (the printer's status frames are skipped
whenever they arrive), and the post-upload refresh uses command 8 without a
second command 12. These follow the EMB Link disassembly but were only
exercised against mock servers, not a physical printer.

## Overlay files

Overlay folder: `modifications/top_wisdom/`

New files:

- `modifications/top_wisdom/src/studio/wlan/top_wisdom.rs` — the panel state, worker
  threads, page UI, rename warning dialog, Settings section, open/upload/
  download Studio methods, and UI-level tests.
- `modifications/top_wisdom/src/studio/wlan/top_wisdom/protocol.rs` — the EMB Link wire
  protocol: framing, status, paginated listing, download with safe
  replacement, upload, name rules/canonicalisation/suggestions, network
  search, probe. Tests use local mock TCP servers on ephemeral ports.

Changed files (full copies, overlaid on the upstream files):

- `modifications/top_wisdom/src/studio/wlan.rs`
  - declares `pub(crate) mod top_wisdom;`
  - adds `Page::TopWisdom` with title “Top Wisdom Connect”
  - adds `WlanSend::top_wisdom` and grows `heights` to 5
  - lets the Send window stay open on `Page::TopWisdom` and draws the panel
  - adds the **Top Wisdom Connect** link to the main Send window's bottom band
- `modifications/top_wisdom/src/studio/settings.rs`
  - adds `Section::TopWisdom` (label “Top Wisdom Connect”, in `Section::ALL`)
  - draws `Studio::settings_top_wisdom` in the settings pane
  - (`hoop_shapes` now owns the combined `src/studio/settings.rs` copy and
    keeps these changes on top.)

Shared file, owned by `split_large`:

- `src/studio/file_dialog.rs` keeps the Top Wisdom handlers:
  - adds `Then::TopWisdomUpload` (multi-file open) and `Then::TopWisdomDownload`
    (single save)
  - routes multiple picked paths to `Studio::top_wisdom_upload_files`, and
    save-dialog cancellation/success to `Studio::top_wisdom_download_chosen`
  - marks both as callers that do not change or teach a document

`Panel` keeps its port in a field (default 222) so tests can point the page
at a mock server on an ephemeral localhost port; no production code changes
it from 222.

## CI changes

The upstream workflows in `.github/workflows/` are kept word for word,
with two steps added to each build workflow: one applies the overlays
(`bash modifications/apply.sh apply`) before the build, and one restores
the original files after (`if: always()`). No workflow files were added.
The workflow changes keep macOS builds disabled: `tests.yml` runs on
Linux and Windows, `linux-release.yml` builds and publishes Linux downloads,
and `mac-app-store.yml` has its jobs disabled.

- `tests.yml` — applies the overlays before building and running the test
  suite on Linux and Windows, then restores the files. The Linux job installs
  the studio's X11, Wayland and OpenGL build libraries first.
- `windows-release.yml` — applies the overlays before the Windows release
  build, restores them after.
- `linux-release.yml` — applies the overlays before the Linux release build,
  restores them after, and attaches the tested tarball and checksums to the
  release. It builds in an Ubuntu 22.04 container for glibc 2.35.
- `web-release.yml` — applies the overlays inside the `source` checkout
  before building, testing and packing the web package, restores them after.
- `mac-app-store.yml` — keeps the apply/restore steps, but the workflow changes disable its
  jobs (`if: false`).

`audit.yml`, `microsoft-store.yml` and the packaging jobs do not build
Rust with the overlays and are unchanged. The apply step has no skip
guard: if a tag has no `modifications/`, the build fails instead of
silently building an unmodified app.

`release-on-push.yml` starts the Windows and Linux release workflows and
waits for both before it publishes the release. Tests run at the same time
and do not block the release. The Windows, Linux and test jobs use
`Swatinem/rust-cache@v2` with workspace-crate caching, so repeated builds
reuse compiled dependencies. The web package release workflow remains for
manual runs only.

## Tests

Protocol tests (mock TCP servers on `127.0.0.1` ephemeral ports, since a
non-root test process cannot bind port 222):

- `wlan::top_wisdom::protocol::tests::frame_layout_and_names_match_emb_link`
- `wlan::top_wisdom::protocol::tests::upload_names_are_checked_and_suggestions_are_free`
- `wlan::top_wisdom::protocol::tests::fetch_files_handles_pages_and_ids`
- `wlan::top_wisdom::protocol::tests::upload_chunks_data_and_refreshes_the_listing`
- `wlan::top_wisdom::protocol::tests::upload_refuses_a_name_that_appears_on_the_printer`
- `wlan::top_wisdom::protocol::tests::upload_with_override_replaces_a_name_that_is_on_the_printer`
- `wlan::top_wisdom::protocol::tests::download_streams_all_chunks_to_the_chosen_file`
- `wlan::top_wisdom::protocol::tests::download_replaces_an_existing_file_and_keeps_it_on_failure`
- `wlan::top_wisdom::protocol::tests::search_finds_only_the_answer_on_port_222`
- `wlan::top_wisdom::protocol::tests::probe_handshake_and_clean_host`

Panel and interface tests:

- `wlan::top_wisdom::tests::conflicting_upload_waits_for_a_new_name`
- `wlan::top_wisdom::tests::a_conflict_found_by_the_printer_reopens_the_rename_warning`
- `wlan::top_wisdom::tests::names_the_printer_cannot_hold_also_ask_for_a_rename`
- `wlan::top_wisdom::tests::a_new_scan_replaces_the_old_results`
- `wlan::top_wisdom::tests::the_rename_warning_checks_names_and_uploads_the_new_one`
  — kittest drives the real warning dialog against a mock printer: a name
  already on the printer is refused with a message, then a free name is
  accepted, the file bytes are uploaded, and the refreshed listing shows
  the new file.
- `wlan::top_wisdom::tests::the_conflict_warning_can_override_the_existing_file`
  — kittest checks the “Do you want to override it?” warning, clicks
  Override, verifies the same name is uploaded again, and checks that the
  refreshed listing shows the replaced file.
- `wlan::top_wisdom::tests::settings_opens_the_top_wisdom_window`
  — kittest opens Settings › Top Wisdom Connect and clicks the button, checking
  the Send window opens on the Top Wisdom Connect page and Settings closes.

## Verification

- `cargo test --locked --profile trial --features gui --bin zigzag-studio top_wisdom`
  — 15 passed, 0 failed.
- `cargo test --locked --profile trial --features gui --bin zigzag-studio settings_fits_the_smallest_window`
  — 1 passed.
- `modifications/build.sh --locked --profile trial --features gui --bin zigzag-studio`
  — succeeded; original files restored afterwards.
- The real printer was offline, so the protocol was verified with the mock
  servers above rather than against physical hardware. The network search
  itself is covered with a localhost listener on an ephemeral port; a real
  port-222 printer search could not be exercised here. The full test suite
  and the GitHub workflows were not run in this environment.


---

## Top Wisdom Connect name and printer search

## Rename

The printer file manager added in `top_wisdom.md` is now called **Top Wisdom
Connect** in the window:

- `modifications/top_wisdom/src/studio/wlan/top_wisdom.rs`
  - `NAME` (the page title and the Settings section label) is
    `Top Wisdom Connect`.
  - The button is `Open Top Wisdom Connect…`.
  - The Settings explanation starts with `Top Wisdom Connect finds the
    printer…`.
  - The conflict note says `… Top Wisdom Connect shows a warning and asks
    you to rename the file.`
  - The module and test comments use the new name, and the Settings test
    looks for the new button label.
- `modifications/top_wisdom/src/studio/wlan.rs`
  - The **Send to Machine** link reads `Top Wisdom Connect`; its hover text
    still says it finds a Top Wisdom / RICOMA printer, which names the
    printers it works with.
- `modifications/top_wisdom/po/zigzag.pot` and the 16 `modifications/top_wisdom/po/*.po`
  files
  - The four changed strings were regenerated from the source. Their
    translations are English placeholders, as the old strings were before.

The visible descriptions now use `Top Wisdom / RICOMA` as the printer name.
See `archive/top-wisdom-rename.md`: later work renamed the internal names (`top_wisdom` module and
widget IDs) to match.

## Printer search

`modifications/top_wisdom/src/studio/wlan/top_wisdom/protocol.rs`:

- The search probe now reads frames the same way as the normal connection
  handshake: it skips up to seven other frames until the printer's status
  frame (command 3) arrives. Before, the probe accepted only the first frame,
  so a printer that sent another frame first could connect by IP address but
  never appear in a search.
- The search timeouts are longer: 1 second to connect (was 250 ms) and 3
  seconds to read the status (was 1 second). A slow Wi-Fi printer can answer
  the normal connection but miss the old short search timeouts.
- New test `search_skips_frames_before_the_status_answer` covers a mock
  printer that sends another frame before its status frame.

The search still covers this computer's default-route `/24` subnet and
`192.168.2.x`. A printer on another subnet is reached by typing its IP
address and pressing **Connect**.

## Top Wisdom link style

`modifications/top_wisdom/src/studio/wlan.rs` now draws the **Top Wisdom Connect**
link with the same 11.5 px accent-coloured clickable label as **Use ZigZag
Connect**, instead of the default link font. It keeps the same text, hover
tip and button role for accessibility.

## Verification

- `language::` (studio): 15 passed, 0 failed.
- `wlan::top_wisdom::` (studio): 16 passed, 0 failed.
- Overlay apply/revert round trip checked with `modifications/apply.sh`.
- `rustfmt --edition 2024 --config skip_children=true --emit stdout` parsed
  `wlan.rs`; the link was not visually checked here.


---

## Real printer protocol, live subnet search, ZigZag Connect style

This change ships in version 0.1.31; see `packaging/releases/0.1.31.md`.

## What changed

### Printer protocol (`src/studio/wlan/top_wisdom/protocol.rs`)

Packet capture of EMB Link talking to the real printer at `192.168.2.43:222`
showed four differences from the old code:

- **Status handshake.** The printer sends nothing when the TCP socket opens.
  It answers command 2 (keep-alive, flag 1) with command 3 (status). The
  search probe and `Client::handshake` now send command 2 before reading
  command 3. The real printer reports status code 0, so `ready()` now accepts
  0, 1 and 8.
- **Upload chunks.** EMB Link opens a new TCP connection for each command 0
  chunk and waits for the printer's command 4 acknowledgement on that
  connection before sending the next chunk. `upload_data` now does the same,
  checks the acknowledged counter and final flag, and reads the refreshed
  listing on a fresh session.
- **Download chunks.** Each chunk is requested on its own TCP connection with
  command 11, the chunk number in bytes 8..=11 and the file ID in bytes
  13..=14. The printer answers with command 0 carrying the chunk and flag 1 on
  the final chunk. The printer sometimes resets or drops these connections,
  so each request is tried up to four times. `download_file` now uses
  `fetch_files` for the listing and downloads chunk by chunk this way.
- **Tests.** Mock servers now answer command 2 with command 3, acknowledge
  upload chunks with command 4 on separate connections, and serve download
  chunks on separate command 11 connections.

### Live subnet search (`protocol.rs`, `top_wisdom.rs`)

- Removed the hard-coded probe targets (`192.168.2.1`, `192.168.1.1`,
  `192.168.0.1`, `8.8.8.8`) and the hard-coded `192.168.2.x` scan fallback.
- `local_ipv4()` now asks the OS for the active default-route IPv4 address
  with a broadcast UDP route lookup (`255.255.255.255:9` with broadcast
  enabled). No printer or subnet address is hard-coded.
- `search_hosts()` scans only port 222 on the `/24` of that current address.
  If no local IPv4 address is found it returns no hosts, and the window shows
  its existing "No printers found…" message.
- The search tooltip is now `Look for a printer on this network`, and the
  address field hint is `Printer IP address` (no example IP).
- New test `search_hosts_use_only_the_current_subnet` covers the subnet list.

### Style (`top_wisdom.rs`, `wlan.rs`)

The Top Wisdom Connect page now uses the same text and button styles as the
ZigZag Connect setup window:

- Section headings use `RichText::size(16.0).strong()` instead of the old
  `semibold(13.0)` font.
- Body text, status lines, notices and file names use the default body font
  instead of 11.5–12.5 pt overrides; vertical spacing is 8 pt, like ZigZag
  Connect setup.
- Buttons use `dialog::primary` (accent) and `dialog::secondary` (quiet)
  instead of default egui buttons; disabled quiet buttons use the disabled
  primary style.
- Errors use the same colored label as ZigZag Connect instead of a callout.
- Section separators are plain `theme::hline(ui)`, with no extra large gaps.
- The address field uses the same margin as ZigZag Connect's address field.
- Settings › Top Wisdom Connect body text also uses the default font.

### Catalogs

Replaced the two hard-coded strings in `po/*.po` and
`modifications/top_wisdom/po/*.po`, plus their `.pot` files, with translations
for `Look for a printer on this network` and `Printer IP address` in all 16
languages. The obsolete entries with `192.168.2.x` / `192.168.2.50` are gone.

## Verification

- Read-only check against the real printer at `192.168.2.43:222`: command 2
  returned status code 0 with 19 files; command 12 then command 8 returned all
  19 listing entries; command 11 chunks on fresh connections returned a
  4781-byte file with final flag 1 on chunk 5 (with retries where the printer
  dropped a connection).
- `rustc --edition=2024 --test --emit=metadata` passed on `protocol.rs`.
- Protocol unit tests in WSL: 11 passed, 0 failed.
- `rustfmt --edition 2024 --emit stdout` parsed `top_wisdom.rs` and
  `protocol.rs` without errors.
- `modifications/apply.sh` revert/apply round trip succeeded and left every
  overlay applied, with `po/*.po` matching `modifications/top_wisdom/po/*.po`.
- The full Windows GUI build could not be linked on this PC (no MSVC linker),
  and the restyled page was not viewed; the rest of the studio unit tests and
  the visual layout still need a build in CI or on a machine with the linker.

## Slow and flaky printer connections

Live checks against `192.168.2.43:222` showed the printer can take up to
3.45 s to accept TCP, sometimes ignores the first keep-alive (command 2), and
occasionally drops a handshake. The existing protocol now handles that:

- `CONNECT_TIMEOUT` is 6 s.
- `SCAN_CONNECT` is 5 s and `SCAN_READ` is 2.5 s; `scan_hosts` probes every
  host at once (up to 256 workers), so a full /24 scan finishes in about one
  TCP timeout instead of many timeout waves.
- `Client::handshake` waits up to 4 s for status and resends the keep-alive
  up to 3 times, restoring the normal 10 s I/O timeout after success. Tests
  use a 150 ms handshake timeout.
- `fetch_files` retries once on a fresh connection after a dropped or ignored
  session, with a 250 ms pause. Connect, lookup and empty-host errors are not
  retried.
- `probe_host` sends up to 3 keep-alives per connection.

New tests in `protocol.rs`:
`handshake_resends_keep_alive_when_the_first_gets_no_answer` and
`fetch_files_retries_after_a_dropped_handshake`. These changes live in the
existing `top_wisdom` modification. `rustfmt` parsed the file and
`rustc --edition=2024 --test --emit=metadata` type-checked it; tests could
not be linked/run on this PC.

## Upstream sync (commit 9448c1e)

The top_wisdom overlay was updated for the upstream screen-size change from
`9448c1e` (`Set a monitor's size in inches for Actual Size`):

- `modifications/top_wisdom/src/studio/settings.rs` is now based on the new
  upstream file and keeps the four Top Wisdom settings additions
  (`Section::TopWisdom`, the 8-entry section list, its name and its panel).
- All `modifications/top_wisdom/po/*.po` files and `zigzag.pot` include the new
  upstream screen-size strings and source references, plus the existing
  Top Wisdom and fork strings.
- No new overlay folder was added for this upstream update.

## Override confirmation

An upload whose name is already on the printer now opens a warning that asks
“File Already on Printer” and ““{name}” is already on the printer. Do you want
to override it?”:

- **Override** uploads the new contents under the existing canonical name.
  `upload_file` takes an `overwrite` flag that skips the pre-upload conflict
  check; the listing is still refreshed afterwards.
- The suggested free name (such as `design-2.dst`) remains in the **New name**
  field, and **Upload** still checks it. Names the printer cannot hold offer
  only **Upload** and **Cancel**.
- New tests: `wlan::top_wisdom::protocol::tests::upload_with_override_replaces_a_name_that_is_on_the_printer`
  and `wlan::top_wisdom::tests::the_conflict_warning_can_override_the_existing_file`.
- `cargo test --locked --profile trial --features gui --bin zigzag-studio top_wisdom -- --skip download_`:
  19 passed, 0 failed. `translation_files_are_current` and
  `every_string_is_translated` passed after regenerating the catalogs.
- In the built local app against a mock printer on `127.0.0.1:222`, the
  real UI connected, listed `DESIGN.DST` and `LOGO.DST`, uploaded
  `newfile.dst` as `NEWFILE.DST`, refused a conflicting `design.dst` with
  the override prompt, uploaded it as `DESIGN-2.DST` after choosing Upload,
  then overrode `DESIGN.DST` with Override and showed the new 34-byte size.
  No download was run.

## Upload the open design

The Top Wisdom Connect page no longer shows or downloads the printer's file
list. The list is still read in the background only to detect name conflicts.

- The upload button is **Upload Design** with the tip "Upload the design you
  are editing to the printer".
- When the open design has unsaved changes, ZigZag asks "Do you want to save
  the changes you made to “{name}”?" with **Save**, **Cancel**, and **Upload
  Without Saving**. Save with an existing path writes the SVG and then
  uploads; Save with no path opens the SVG save dialog and continues with
  `Then::TopWisdomSaveAndUpload` after a successful save.
- Upload exports a temporary DST for `self.ed.doc.name` in
  `temp_dir()/zigzag-top-wisdom` with `export_to("dst", ...)` and sends that
  file. Export, save, and upload failures show an error notice; a finished
  upload shows the existing success notice.
- Removed the file-list, download, refresh, download-target and save-target
  UI and file-picker code from `top_wisdom.rs` and `file_dialog.rs`. Protocol
  download code and tests remain.
- New tests: `the_page_hides_the_printers_files`,
  `upload_design_exports_the_open_design_and_notifies_when_done`,
  `save_prompt_saves_the_open_design_then_uploads_it`, and
  `an_empty_design_reports_an_upload_error`.

## Real printer check (192.168.2.43)

The printer at `192.168.2.43:222` answered the status handshake but ignored
the directory request when it was sent right after the status frame or right
after the session command. `protocol.rs` now waits `SESSION_PAUSE` (700 ms)
after the handshake and `LIST_PAUSE` (300 ms) after command 12 before command
8. `fetch_files` then reads the listing successfully and the upload refresh
works.

The new test `listing_waits_after_the_status_frame_before_asking` checks both
pauses. The full focused suite passed: 24 tests.

In the built local app on Windows, opened a temporary copy of
`examples/mosaic.svg` named `zztest`, drew a rectangle (the tab showed
unsaved changes), connected to `192.168.2.43` from Top Wisdom Connect, and
clicked **Upload Design**. The save prompt appeared; **Save** wrote
`zztest.svg` and started `Uploading “zztest.dst”…`. The page showed
`Uploaded zztest.dst to the printer`. A fresh directory read then returned 21
entries, including `zztest.dst` at 14513 bytes. No printer file list was shown
in the window and no download was used.

## Upstream 0.1.29 sync (2026-12-30)

Merged upstream 0.1.29 into the overlay copies of
`src/studio/settings.rs`, `src/studio/file_dialog.rs`, all 17 `po/*.po` files
and `po/zigzag.pot`, with this modification's changes kept on top:

- `settings.rs` keeps the Top Wisdom settings section.
- `split_large`'s `file_dialog.rs` copy keeps the Top Wisdom save-and-upload
  dialog and also carries upstream's agent attachment dialog.
- The translation catalogs were regenerated with `ZIGZAG_UPDATE_PO=1`. They
  keep the fork's strings, add upstream 0.1.29's strings and use the merged
  template order.

Focused checks passed with overlays applied: `language::` (17 tests),
`top_wisdom::` (27 tests) and the split tests (5 tests).

## split_large catalog update

split_large adds two interface strings for Split Large Design (the neutral
"One file for each tile…" caption and the PDF template hint). The shared
catalogs in `modifications/top_wisdom/po/` were regenerated with
`ZIGZAG_UPDATE_PO=1` and the new entries filled with English placeholder
translations in all 16 languages. The template now has 4,001 active entries.

## Freebuff strings removed

The Freebuff CLI connection was removed from the fork. Its seven interface
strings (from the deleted `freebuff.rs` and the extra `mcp_chip.rs` strings)
were deleted from `zigzag.pot`, and their translations were removed from all
16 `po/*.po` files. The catalogs match the source again.
