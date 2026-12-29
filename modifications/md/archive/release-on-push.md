# Release on every push to main

## What this changes

A new workflow, `.github/workflows/release-on-push.yml`, starts the release
when `main` gets a push. Before this, the release workflows waited for a
published GitHub release or a manual run, so a push to `main` only started
the tests.

The workflow file is committed directly, like the workflow changes in
`workflow-changes.md`. It must exist before overlays are applied, and `apply.sh` does not
touch workflow files.

## What happens on a push to `main`

1. The workflow reads the version from `Cargo.toml` (for example `0.1.28`)
   and makes the tag `v0.1.28`.
2. If that version is already published, the workflow stops and prints a
   notice. It does not move the published tag or replace its files. Bump the
   version in `Cargo.toml` to publish a new version.
3. Otherwise it makes (or keeps) a **draft** release and puts the tag on
   the pushed commit. It uses `packaging/releases/<version>.md` for the
   notes when that file exists; otherwise GitHub writes them from the
   commits.
4. It starts the **Windows release** workflow for that tag. The Windows
   build uploads its files to the draft release. The **Tests** workflow
   runs at the same time from the push; it does not block the release.
5. It waits for the Windows build only. If it passes, it publishes the
   release as the latest release. If it fails, the release stays a draft.
   The web package release workflow is not started.

A version that failed is not published. A later push with the same version
moves the tag to the new commit (only while the release is still a draft)
and tries the builds again. A re-run for an older commit stops because that
commit is not the head of `main`, and a push for a version that is already
published stops too.

The tag is the version in `Cargo.toml`, so installed copies see a new
version only after the version goes up. The release notes and title are set
when the draft is made; a new push with the same version does not rewrite
the notes of an existing draft.

The Linux release and macOS builds stay disabled, as described in `workflow-changes.md`.
Manual runs and runs from a published release still work as before.

## Verification

- `release-on-push.yml` is valid YAML. Its shell blocks pass `bash -n`.
- The workflow was not run on GitHub as part of this change.
- Its dispatch starts `windows-release.yml` only, and Tests runs in parallel
  without being a dependency.
