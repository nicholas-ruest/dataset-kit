# funnelcal

`funnelcal` is a local Rust CLI and library for checking whether confidence remains calibrated **after** a system filters, reranks, routes, or selects candidates.

A model can look calibrated upstream while the population that actually reaches a decision is badly miscalibrated. `funnelcal` keeps the candidate and survivor denominators separate, measures both, and refuses to label a boundary ready when outcomes are missing, the labeled survivor set is too small, or selection is effectively vacuous.

## What it reports

For every named boundary in a CSV file, `funnelcal` computes:

- candidate and selected counts;
- selection and outcome coverage;
- expected calibration error (ECE), Brier score, mean score, and outcome rate;
- ECE change from the candidate population to selected survivors;
- a machine-readable evidence state such as `CALIBRATED_AT_BOUNDARY`, `COVERAGE_INCOMPLETE`, `TRANSFER_UNVERIFIED`, `VACUOUS_SAFE`, or `REVIEW_REQUIRED`.

The `--fail-on-review` option returns exit code 2 unless every boundary is sufficiently evidenced and within the declared ECE threshold, making the tool useful as a release gate.

## Install

Rust 1.85 or newer is required.

```bash
cargo install --git https://github.com/nicholas-ruest/funnelcal --locked
```

Or build a local checkout:

```bash
cargo build --release
```

## Input

Provide one row per item at each decision boundary:

```csv
item_id,boundary,score,selected,outcome
case-01,model-route,0.95,true,1
case-02,model-route,0.62,false,1
case-01,verifier-top-k,0.96,true,0
case-02,verifier-top-k,0.68,false,
```

- `score` must be a finite probability from 0 to 1.
- `selected` records whether the item survived that boundary.
- `outcome` is `0`, `1`, or empty when not yet observed.
- an `item_id` may appear at several boundaries but only once per boundary.

## Use

Audit the included two-boundary example:

```bash
cargo run -- examples/selection-funnel.csv \
  --bins 5 \
  --min-labels 5 \
  --max-ece 0.20 \
  --min-outcome-coverage 0.80
```

Emit complete JSON, including non-empty calibration bins:

```bash
cargo run -- examples/selection-funnel.csv --format json --min-labels 5
```

Use it as a gate:

```bash
funnelcal observations.csv --fail-on-review
```

Exit codes are 0 for a completed non-gating audit or a passing gate, 1 for invalid input or execution errors, and 2 for a completed gate that requires review.

## Interpretation

ECE depends on the chosen equal-width bin count, and a small ECE is not an individual correctness, fairness, safety, or causal claim. This tool checks a bounded frequency claim for the labeled population supplied to it. If rejected items rarely receive outcomes, `COVERAGE_INCOMPLETE` is the honest result; randomized audit samples or another justified observation policy are needed to repair that evidence gap.

The project was motivated by recent research on [selection-induced miscalibration](https://www.microsoft.com/en-us/research/publication/lost-in-the-funnel-selection-induced-miscalibration-in-ranking-and-decision-systems/), [the look-elsewhere effect](https://arxiv.org/abs/2611.34888), [measurement lost through refusal filtering](https://arxiv.org/abs/2611.33690), and [best-of-N proxy exploitation](https://arxiv.org/abs/2611.33398), synthesized in the 2026-11-28 Frontier Research Scout. It is an independent implementation and does not reproduce or certify those studies.

## Development

The same commands run in CI on stable Rust and Rust 1.85:

```bash
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-features
```

The crate forbids `unsafe` code.

## Limitations

- Binary outcomes and equal-width ECE bins only.
- No causal correction for selectively observed labels or distribution shift.
- No automatic choice of thresholds, calibrators, or sample sizes.
- Input is held in memory and is intended for bounded audit datasets.

## License

[MIT](LICENSE)
