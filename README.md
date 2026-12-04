# Dataset Kit

**Seven Rust tools for dataset preparation and evaluation. One install. One executable.**

Dataset Kit combines seven existing projects as independent library crates behind a shared CLI. Commands execute in-process: no shell wrappers, child binaries, Python runtime, or external services are needed.

## Install

With Rust installed, from this repository:

```bash
cargo install --path . --locked
dataset-kit --help
```

Or install directly from GitHub:

```bash
cargo install --git https://github.com/nicholas-ruest/dataset-kit --locked dataset-kit
```

The checked-in toolchain is Rust 1.100.1. The original packages declare Rust 1.85; this consolidated release is tested with the pinned toolchain, not an independently verified 1.85 compatibility promise.

## Commands

| Command | Job | Input |
|---|---|---|
| `dataset-kit shard-sieve` | Validate TAR dataset shards and required modalities | Uncompressed TAR archives |
| `dataset-kit batch-crate` | Pack and verify bounded, partition-aware batches | JSONL / batch manifests |
| `dataset-kit holdout-safe` | Produce group-aware folds and audit their manifests | JSONL |
| `dataset-kit sample-race` | Weighted sampling without replacement and replayable receipts | Weighted-item JSONL |
| `dataset-kit chain-lens` | Sampling-chain R-hat and ESS diagnostics | Chain-draw JSONL or stdin |
| `dataset-kit prereg-gate` | Evaluate evidence against a preregistered experiment | TOML contract + CSV |
| `dataset-kit funnelcal` | Check calibration after filtering and selection | Selection-boundary CSV |

Append `--help` to any command. Original arguments, output formats, defaults and verdict exit codes are preserved. Tool-level versions describe the component; `dataset-kit --version` describes the kit. No universal JSON-output flag is imposed where the original tool does not support it.

## A useful workflow: split, pack, verify

Keep all observations for an entity together before preparing a fold for ingestion. Run this from the repository root; the two output directories must not exist:

```bash
dataset-kit holdout-safe split \
  --input crates/holdout-safe/examples/patients.jsonl \
  --group-field patient.id --label-field diagnosis --folds 2 --out-dir folds

dataset-kit holdout-safe audit \
  --input crates/holdout-safe/examples/patients.jsonl \
  --manifest folds/manifest.json

dataset-kit batch-crate pack folds/fold-000.jsonl \
  --output batches --max-records 100

dataset-kit batch-crate verify batches/manifest.json
```

Batch packing preserves records; it does not replace the group-aware split. A TAR shard report is metadata, not a JSONL dataset. Sampling receipts, chain diagnostics and calibration evidence also have distinct schemas: do not pipe one tool's output into another without an explicit compatible transformation.

## Component documentation

Each component retains its examples, license, library API, standalone executable and original tests:

- [shard-sieve](crates/shard-sieve/README.md)
- [batch-crate](crates/batch-crate/README.md)
- [holdout-safe](crates/holdout-safe/README.md)
- [sample-race](crates/sample-race/README.md)
- [chain-lens](crates/chain-lens/README.md)
- [prereg-gate](crates/prereg-gate/README.md)
- [funnelcal](crates/funnelcal/README.md)

For standalone development use `cargo run -p holdout-safe -- --help`, for example. Installing the root package installs only `dataset-kit`.

## Architecture and verification

The root CLI composes each crate's Clap argument schema and dispatches to its public `cli::run_matches` adapter. The same adapter powers the standalone binary. Domain algorithms are retained from the pinned source revisions in [docs/sources.json](docs/sources.json); the CLI adapters and workspace are the integration changes.

```bash
bash scripts/check.sh
cargo build --release --locked -p dataset-kit
```

Verification covers the original unit and standalone CLI suites, the original CLI scenarios exercised through the kit (including failures, stdin, tamper detection and file safety), all seven nested help routes, unknown-command rejection, and a real split-to-batch workflow. GitHub Actions runs the same checks and produces a Linux executable artifact.

## Scope and rollback

This is a manually requested consolidation, not a nightly Dream Machine product. It creates no schedules or agents. Original repositories remain independent and unchanged. To roll back adoption, continue using the original standalone tools; their interfaces are retained. No dataset migration or service deployment is involved.

MIT licensed. Original author notices are preserved in each crate. The integration's exact upstream commits are recorded in `docs/sources.json`.
