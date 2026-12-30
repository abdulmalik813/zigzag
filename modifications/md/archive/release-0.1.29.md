# Version 0.1.29 release

## What this changes

Version 0.1.28 is already published, so the release-on-push workflow skips
it. This bumps the version to 0.1.29 so the Top Wisdom Connect rename and
the printer search fix from `top_wisdom.md` publish as a new release.

These files are changed directly in the repository, not in an overlay
folder. Release on push reads `Cargo.toml` before any overlay is applied,
the Windows and web release workflows check the tag against `Cargo.toml`
before they apply overlays, and the release workflow reads
`packaging/releases/0.1.29.md` directly.

- `Cargo.toml` — workspace version 0.1.28 to 0.1.29.
- `Cargo.lock`, `wasm/Cargo.lock`, `wasm/editor/Cargo.lock`,
  `wasm/editor/icons/Cargo.lock` — the workspace package versions to
  0.1.29.
- `docs/glossary.json` — version to 0.1.29.
- `THIRD-PARTY-NOTICES.md` — the `Cargo.lock` hash updated for the changed
  lockfile.
- `CHANGELOG.md` — `## 0.1.29 — unreleased` dated `2026-12-29`.
- `packaging/releases/0.1.29.md` — release notes for Top Wisdom Connect and
  the search fix.

## Verification

- `cargo test --locked --features gui,connect-direct --bin zigzag-studio
  glossary::` passed.
- `cargo metadata --locked` accepted the bumped lockfiles.
- Pushing this bump starts the Release on push run for `v0.1.29`.
