# overlay_system — Modification guide and overlay system

## What this is

This fork keeps its changes in `modifications/` so upstream updates stay
easy. Each feature or system change has one folder named after its note:
`modifications/start_end/` with the note `modifications/md/start_end.md`.
Each folder holds full copies of changed or new files at their repo paths.
Later modifications override earlier ones.

The apply order is the `mod_names` list at the top of
`modifications/apply.sh`. `apply.sh` is the single source for that order; it
also stops with an error when a folder in `modifications/` is not in the
list.

## Files in this modification

- `modifications/overlay_system/AGENTS.md` — adds a **Fork modifications**
  section to the repo's `AGENTS.md`. The original file in the repo stays
  unchanged; `modifications/build.sh` copies the overlay into place only while
  building.
- `modifications/apply.sh` — copies overlays in (`apply`), shows each file's
  state (`status`), or restores the originals (`revert`).
- `modifications/build.sh` — applies the overlays, runs `cargo build` with the
  given arguments, then restores the original files.

## Rules added to `AGENTS.md`

1. Each modification has its own folder `modifications/<name>/` and its note
   `modifications/md/<name>.md`.
2. Keep changed copies of files in the modification folder, using the same
   path as the repo. New files go there too.
3. Later modifications override earlier ones. The apply order is the
   `mod_names` list in `modifications/apply.sh`; add every new modification
   name there.
4. When a change belongs to an existing modification, update that
   modification and its note. Do not add a new folder for related work. Put
   tests and translation changes in the modification they belong to.
5. Do not edit upstream files directly. Apply, check or revert the overlays
   with `modifications/apply.sh`:
   - `apply` — copy all overlay files into the repo.
   - `status` — show `applied`, `not applied` or `conflict` for each overlaid
     file.
   - `revert` — restore original files and remove overlaid new files.
6. Build with `modifications/build.sh <cargo args>`.
7. When upstream updates code, tests or translations, update every
   modification folder that carries the same file so it includes the
   upstream patch, fix or new code, with the modification's own change on
   top. Update that modification's note in `modifications/md/` too. Never
   let an old overlay copy undo an upstream change.

## Folder layout

- `modifications/overlay_system/` — this guide change (`AGENTS.md`).
- `modifications/md/overlay_system.md` — this note.
- `modifications/apply.sh` — overlay apply/status/revert helper and apply
  order.
- `modifications/build.sh` — applies overlays, builds, then restores originals.

## Upstream update steps

1. Update the modification folder that owns the feature and its note in
   `modifications/md/`. Add a new modification folder only for a new,
   separate feature, and add its name to `mod_names` in `apply.sh`.
2. Make sure overlays are not applied: `modifications/apply.sh revert`.
3. Fetch and rebase or merge upstream in git as usual.
4. Update every modification file that changed upstream to match the new
   upstream code, keeping the modification's own change on top. Update its
   note in `modifications/md/` too. Then build with
   `modifications/build.sh`.

## Verification

- `modifications/apply.sh status` reports every overlay file.
- `modifications/build.sh` builds with the overlays and leaves the original
  files unchanged afterwards.
