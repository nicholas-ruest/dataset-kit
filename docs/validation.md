# Integration validation

Validated locally on Linux with Rust 1.100.1 on December 4, 2026.

- `cargo fmt --all --check`: passed.
- `cargo clippy --workspace --all-targets --locked -- -D warnings`: passed.
- `cargo test --workspace --locked`: 92 tests passed, 0 failures.
- Compared all seven domain `src/lib.rs` files against their pinned upstream revisions: identical except for the added public CLI module declaration.
- Root CLI regression suites exercise the same behavior scenarios as the standalone CLI suites. Two standalone test files replace deprecated `assert_cmd::Command::cargo_bin` lookup with Cargo's binary environment macro; test assertions are retained.
- The root workflow test splits grouped records, packs one fold into batches and verifies its manifest.

See GitHub Actions for checks against subsequent commits. These checks establish consolidation behavior, not independent scientific validation of the original algorithms.
