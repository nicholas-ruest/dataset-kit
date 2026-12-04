# batch-crate

`batch-crate` is a small Rust CLI and library for turning newline-delimited JSON
into deterministic, partition-aware microbatches. Every output batch is bounded
by record and byte limits and recorded in a portable manifest with its SHA-256
digest. The verifier checks hashes, sizes, row counts, partition membership,
manifest totals, and undeclared batch files.

It is useful for preparing repeatable ingestion fixtures, offline uploads, and
durable-stream test data without standing up a broker or warehouse.

## Install

Rust 1.85 or newer is supported.

```console
cargo install --git https://github.com/nicholas-ruest/batch-crate
```

Or build from a clone:

```console
cargo build --release
```

## Use

Pack the included example into tenant-specific batches:

```console
cargo run -- pack examples/events.jsonl \
  --output demo-batches \
  --partition-by tenant.id \
  --max-records 2 \
  --max-bytes 1024
```

The destination must be new, which prevents accidental overwrites. Output is
built in a sibling staging directory, moved into an exclusively created
destination, and `manifest.json` is published last.

Verify the result later or on another machine:

```console
cargo run -- verify demo-batches/manifest.json
```

Example output:

```text
packed 4 records (216 bytes) into 3 batches
verified 3 batches, 4 records, 216 bytes
```

Partition paths use dot notation and must resolve to a JSON string, number, or
boolean. Without `--partition-by`, all records use the `_default` partition.
Input lines are preserved byte-for-byte except that each output record receives
one trailing newline.

## Guarantees and limits

- Packing is deterministic for identical input bytes and options.
- A single record can never exceed `--max-bytes`.
- The output directory is never merged with or written over an existing path.
- Verification fails on edited, missing, extra, misplaced, or malformed data.
- Current input is UTF-8 JSONL read from a seekable file; compression, network
  transport, schema evolution, and service acknowledgements are out of scope.
- SHA-256 detects accidental or adversarial edits but is not an authenticity
  signature.

## Library

The core API is `pack_file`, `verify_manifest`, `PackOptions`, and the serializable
`Manifest` / `BatchEntry` types. The CLI is a thin wrapper around that API.

## Development

```console
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-features
```

CI repeats those checks on stable Rust and runs `cargo check --all-features` on
Rust 1.85.0, the declared minimum supported Rust version.

## License

MIT
