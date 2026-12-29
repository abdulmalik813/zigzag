# Workflow changes: release targets and official API builds

## Disabled builds

Linux and macOS builds are disabled in the GitHub Actions workflows:

- `.github/workflows/tests.yml` — the Linux and macOS entries are removed
  from the test matrix. Only Windows runs the tests and builds.
- `.github/workflows/mac-app-store.yml` — the `build` and `upload` jobs have
  `if: false`, so no macOS runner starts.
- `.github/workflows/linux-release.yml` — the `build` and `publish` jobs
  have `if: false` with the comment `Fork: Linux release is disabled.`, so
  no Linux release build starts.

Only the Windows release is started automatically. The web package release
workflow stays in the repository for manual runs. The apply/restore
modification steps in the other workflows are unchanged.

This change is in the workflow files directly, not in an overlay folder,
because a workflow must select its runner before it can apply overlays.

## Release builds use the official API

The Windows release builds this fork as an official copy, so the app uses
the official cloud API (`https://api.zigzag.diy`):

- `.github/workflows/windows-release.yml` — the `Build release binaries`
  step sets `ZIGZAG_OFFICIAL_BUILD: '1'` (was set only for
  `simpsoka/zigzag`). A comment above it says this is the fork building as
  official to use the official API.
- `.github/workflows/linux-release.yml` — has the same setting and comment,
  but its jobs are disabled.

The web package release builds the WebAssembly engine package and uploads
it as a release asset in this repository. Its npm staging
and web-app dispatch jobs only run on `simpsoka/zigzag`. `release-on-push.yml` no longer starts it.

## CI caching and parallel tests

- `tests.yml` and `windows-release.yml` both use `Swatinem/rust-cache@v2`
  with `cache-on-failure: true` and `cache-workspace-crates: true`. Each
  workflow keeps its own cache (debug tests versus release binaries).
- The action normalizes the workspace package version, so a version bump
  does not invalidate the dependency cache.
- A push to `main` starts the Tests workflow and `release-on-push.yml` at
  the same time. The release waits only for the Windows release build,
  never for Tests, so the installer is built while the tests run.

The app code in `src/cloud/` and `src/studio/share.rs` is unchanged. The
build flag sets `about::OFFICIAL` and `about::ONLINE` at compile time, so
`share::server()` returns `https://api.zigzag.diy`.

Note: with `about::ONLINE` true, the Windows update check also becomes
active for an installed copy (`update/windows.rs::installed()`). That path
checks the signed Studio and installer, so an unsigned fork release will
report that the update is not signed unless the Azure signing variables
are set for this repository.

## Verification

- `tests.yml` and `mac-app-store.yml` parse as valid YAML.
- `tests.yml` has the Windows entry only; both `mac-app-store.yml` jobs have
  `if: false`.
- `windows-release.yml` and `linux-release.yml` parse as valid YAML; the
  Windows `Build release binaries` step sets `ZIGZAG_OFFICIAL_BUILD: '1'`
  with the fork comment above it.
- `linux-release.yml` has `if: false` on both jobs with the fork comment.
- `release-on-push.yml` dispatches only `windows-release.yml` and waits for
  one workflow; a new GitHub Actions run was not observed after this change.
