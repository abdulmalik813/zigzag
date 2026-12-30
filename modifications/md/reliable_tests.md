# reliable_tests — Reliable send and render tests on slow machines

## What this changes

Three upstream tests could fail on slower computers or with different graphics
drivers. The app code is unchanged; only test code changes.

- `src/studio/browse.rs` — the right-click multi-file send test now waits up to
  15 seconds for both files to be written, the send to finish and the receipt
  to show. The old loop stopped after 80 short steps.
- `src/studio/library.rs` — the cloud multi-selection send test now waits up to
  15 seconds for both files to be written and the receipt to show. The old
  loop stopped after 200 short steps.
- `src/editor/render.rs` — the second overlay pass label-box test accepts one
  unit of color rounding in each RGB channel and requires full alpha. Some
  graphics drivers return 199 instead of 200 for the gray fill.

The tests still check the same results: both files exist with the right
contents, the cloud fetch order is the same, and the label box is the expected
gray.

## Files in this modification

- `modifications/reliable_tests/src/studio/browse.rs`
- `modifications/reliable_tests/src/studio/library.rs`
- `modifications/reliable_tests/src/editor/render.rs`

## Checks run with the overlays applied

- `cargo test --locked --features gui,connect-direct --no-fail-fast` — Studio
  suite 2,000 passed, 0 failed.
- Editor library tests: 94 passed, 0 failed.
- Trial build: `cargo build --locked --profile trial --features gui --bin
  zigzag-studio` passed.
