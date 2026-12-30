# fork_updates — Unsigned self-updates for Windows fork releases

This change first ships in version 0.1.31; see `packaging/releases/0.1.31.md`.

## What changed

The fork's Windows releases are unsigned, so the Windows updater refused to
install them. This overlay lets an unsigned installed copy update itself from
an unsigned release on `abdulmalik813/zigzag`.

Overlay folder: `modifications/fork_updates/`

The overlay contains full copies of two files:

- `modifications/fork_updates/src/studio/update/windows/trust.rs`
- `modifications/fork_updates/src/studio/update/windows.rs`

### `src/studio/update/windows/trust.rs`

- Added the `UNSIGNED` identity.
- `studio()` now checks the file version and `FileDescription` first. A
  signed copy still returns its Azure signing profile. An unsigned copy with
  the matching version and `ZigZag embroidery studio` description returns
  `UNSIGNED`.
- `installer()` now checks the version, `ZigZag Setup` description and
  checksum first. If the expected identity is `UNSIGNED`, it accepts an
  unsigned installer. If the expected identity is a signing profile, it
  still requires that exact signing profile.
- A signed copy therefore still rejects unsigned updates. An unsigned copy
  still rejects an installer with the wrong version, description, checksum
  or signer mismatch.
- Added a unit test for the signer identity rule.

### `src/studio/update/windows.rs`

- Updated comments from "signed" to "verified" where the updater now accepts
  verified unsigned copies.
- Replaced `unsigned_binaries_are_not_updates` with a test that checks an
  unsigned test binary gets `UNSIGNED` only with the matching version, and
  that the test binary is not accepted as an installer.

## Limits

- A copy already installed from the old unsigned 0.1.30 release cannot update
  itself to this change, because the old copy still runs the old strict
  check. Install the first release built with fork_updates manually. Later releases
  can update from inside the app.
- The update is still checked against the release's SHA-256 checksum,
  installer version and file description. Without a signature, GitHub
  release access is the trust anchor instead of a certificate.
- Portable ZIP copies still do not auto-update; only Setup installations do.

## Verification

- `modifications/apply.sh apply` applied both files with no conflict.
- `rustfmt --edition 2024 --emit stdout` parsed both files.
- `cargo check --locked --features gui --bin zigzag-studio` could not run on
  this PC because the MSVC linker is missing. The new Windows updater unit
  tests still need a run on a Windows machine or CI.


---

## Updates from this fork

### Updates from this fork (abdulmalik813/zigzag)

## What this changes

The app checks GitHub for its latest release and offers it when it is newer.
This mod points that check at this fork's repository instead of
`simpsoka/zigzag`, and lets normal builds from this fork check without
`ZIGZAG_OFFICIAL_BUILD` being set.

Overlay folder: `modifications/fork_updates/`

The overlay contains a full copy of one changed file at its repo path:

- `modifications/fork_updates/src/studio/update.rs`

## Changes in `src/studio/update.rs`

- The release feed and pages now name `abdulmalik813/zigzag`:
  - `LATEST` (GitHub API):
    `https://api.github.com/repos/abdulmalik813/zigzag/releases/latest`
  - `DOWNLOAD_PAGE`:
    `https://github.com/abdulmalik813/zigzag/releases/latest`
  - `RELEASES_PAGE`:
    `https://github.com/abdulmalik813/zigzag/releases`
- `feed()` no longer requires `crate::about::ONLINE` (which needs
  `ZIGZAG_OFFICIAL_BUILD`). It still:
  - returns `None` when updates are off (`platform::UPDATES` is false:
    iOS and Mac App Store builds),
  - uses `ZIGZAG_UPDATE_FEED` first when that variable is set,
  - returns `None` in tests (`cfg!(test)`), so tests never call GitHub.
- A test `updates_come_from_this_forks_releases` checks the three addresses
  above. The existing test
  `only_official_builds_have_a_server_and_an_update_feed` still passes
  because tests ask nowhere. The ignored network test's page check uses the
  fork's address.

## What stays the same

- Release parsing is unchanged. A release must not be a draft or prerelease,
  its tag must be `vX.Y.Z`, and asset names must match what upstream releases
  use (`ZigZag-X.Y.Z.dmg`, the Windows installer/zip with
  `SHA256SUMS-windows.txt`, or `ZigZag-X.Y.Z-x86_64-linux.tar.gz` with
  `SHA256SUMS-linux.txt`).
- Automatic installing keeps its safety checks:
  - **Linux** copies in a writable folder can install the update from the
    fork's tarball and checksums file.
  - **macOS** needs the update signed by the same Developer ID team as the
    running copy. (macOS builds are disabled in CI by the workflow changes.)
  - **Windows** needs a signed Studio and a signed installer
    (`update/windows/trust.rs`), and `update/windows::installed()` also needs
    `about::ONLINE`. An unsigned fork Windows build finds a newer release and
    offers its release page, but does not install it by itself.

## Verification

- `update::tests::` with the overlay applied — 40 passed, 3 ignored,
  including `updates_come_from_this_forks_releases` and
  `only_official_builds_have_a_server_and_an_update_feed`.

## Upstream 0.1.29 sync (2026-12-30)

Merged upstream 0.1.29 into the overlay copy of `src/studio/update.rs`, with
this modification's release-feed and update changes kept on top. The merged
`CHANGELOG.md` now has a 0.1.35 section for the current version.
