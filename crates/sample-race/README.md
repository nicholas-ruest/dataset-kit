# sample-race

`sample-race` is a Rust CLI and library for reproducible weighted sampling
without replacement. Give each JSONL item a positive integer weight, draw a
distinct sample, and retain a JSON receipt that can be replayed against the
original input.

It is useful for test-scenario selection, review queues, experimental cohorts,
weighted raffles, and any workflow where someone should be able to reproduce
the selection later.

## What it guarantees

- Exact integer-weight selection without replacement.
- An unbiased bounded draw driven by ChaCha20.
- Input-order independence: items are canonicalized by unique ID.
- A SHA-256 digest over the canonical input.
- A receipt containing the seed, ticket, weight pool, selected payload, and
  draw order.
- Fail-closed verification when the input or receipt changes.
- Exclusive receipt creation, so an existing result is never overwritten.

The algorithm is reproducible, not manipulation-proof. If an organizer can try
many seed phrases before publishing one, they can influence the result. For
high-stakes public lotteries, establish the seed with a separate commit-reveal
or independently published randomness process.

## Install

Stable Rust 1.85 or newer is supported.

```console
cargo install --git https://github.com/nicholas-ruest/sample-race
```

Or build from a clone:

```console
cargo build --release
```

## Input

Each non-empty JSONL line must contain a unique `id`, a positive integer
`weight`, and an optional JSON `payload`:

```json
{"id":"candidate-a","weight":4,"payload":{"owner":"platform"}}
{"id":"candidate-b","weight":2,"payload":{"owner":"runtime"}}
{"id":"control","weight":1,"payload":{"owner":"qa"}}
```

## Draw and verify

```console
sample-race draw \
  --input examples/items.jsonl \
  --count 2 \
  --seed 'published-round-2026-11-01' \
  --output receipt.json

sample-race verify \
  --input examples/items.jsonl \
  --receipt receipt.json
```

Omit `--seed` to generate 256 bits from the operating system. The full seed is
always stored in the receipt. Use `--input -` to read JSONL from standard input;
omit `--output` to print the receipt to standard output.

The draw performs one exact weighted choice, removes the selected item, and
repeats with the reduced weight pool. A 4-weight item is therefore four times
as likely as a 1-weight item on the first draw. Verification canonicalizes and
hashes the current input, recreates every ChaCha20 ticket, and requires the
entire receipt to match.

## Library

The core API is available through `sample_race::{draw, verify, read_jsonl}`.
It contains no filesystem or process-exit behavior, making it suitable for
services and tests as well as the bundled CLI.

## Development

```console
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-features
```

CI repeats these checks on stable Rust and checks the crate on Rust 1.85.

## License

MIT
