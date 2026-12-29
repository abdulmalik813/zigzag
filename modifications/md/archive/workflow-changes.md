# Workflow changes: release targets and official API builds

## Disabled builds

macOS builds are disabled in the GitHub Actions workflows:

- `.github/workflows/tests.yml` — the macOS entry is removed from the test
  matrix. Only Linux and Windows run the tests and builds.
- `.github/workflows/mac-app-store.yml` — the `build` and `upload` jobs have
  `if: false`, so no macOS runner starts.

The Linux release is disabled:

- `.github/workflows/linux-release.yml` — the `build` and `publish` jobs
  have `if: false` with the comment `Fork: Linux release is disabled.`

Only the Windows release and the web package release stay active. The
apply/restore modification steps in the other workflows are unchanged.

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
it as a release asset in this repository (no Docker image). Its npm staging
and web-app dispatch jobs only run on `simpsoka/zigzag`.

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
- `tests.yml` has Linux and Windows entries only; both `mac-app-store.yml`
  jobs have `if: false`.
- `windows-release.yml` and `linux-release.yml` parse as valid YAML; the
  Windows `Build release binaries` step sets `ZIGZAG_OFFICIAL_BUILD: '1'`
  with the fork comment above it.
- `linux-release.yml` has `if: false` on both jobs with the fork comment.
- A new GitHub Actions run was not observed after this change.
