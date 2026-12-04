//! Deterministic weighted sampling without replacement.
//!
//! `sample-race` sorts items by ID, derives an unbiased integer ticket for each
//! draw from ChaCha20, removes the selected item, and records enough state to
//! replay the complete race.

use rand::{RngCore, SeedableRng};
use rand_chacha::ChaCha20Rng;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::io::BufRead;
use thiserror::Error;

pub const RECEIPT_SCHEMA: &str = "sample-race/v1";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Item {
    pub id: String,
    pub weight: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub payload: Option<Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DrawRecord {
    pub draw: usize,
    pub id: String,
    pub weight: u64,
    pub ticket: u64,
    pub total_weight_before: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub payload: Option<Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Receipt {
    pub schema: String,
    pub input_sha256: String,
    pub seed_hex: String,
    pub requested_count: usize,
    pub selected: Vec<DrawRecord>,
}

#[derive(Debug, Error)]
pub enum Error {
    #[error("line {line} is blank; every JSONL line must contain an item")]
    BlankLine { line: usize },
    #[error("line {line} is not a valid item: {source}")]
    InvalidJson {
        line: usize,
        #[source]
        source: serde_json::Error,
    },
    #[error("item ID must not be empty")]
    EmptyId,
    #[error("item '{id}' has zero weight")]
    ZeroWeight { id: String },
    #[error("duplicate item ID '{id}'")]
    DuplicateId { id: String },
    #[error("total item weight exceeds u64")]
    WeightOverflow,
    #[error("requested {requested} items, but input contains only {available}")]
    CountTooLarge { requested: usize, available: usize },
    #[error("sample count must be at least one")]
    ZeroCount,
    #[error("seed must be exactly 64 hexadecimal characters")]
    InvalidSeed,
    #[error("unsupported receipt schema '{schema}'")]
    UnsupportedSchema { schema: String },
    #[error("input digest differs: receipt has {receipt}, current input has {current}")]
    InputDigestMismatch { receipt: String, current: String },
    #[error("receipt does not replay to the recorded selection")]
    ReceiptMismatch,
}

pub fn read_jsonl(reader: impl BufRead) -> Result<Vec<Item>, Error> {
    let mut items = Vec::new();
    for (index, line) in reader.lines().enumerate() {
        let line_number = index + 1;
        let line = line
            .map_err(serde_json::Error::io)
            .map_err(|source| Error::InvalidJson {
                line: line_number,
                source,
            })?;
        if line.trim().is_empty() {
            return Err(Error::BlankLine { line: line_number });
        }
        let item = serde_json::from_str(&line).map_err(|source| Error::InvalidJson {
            line: line_number,
            source,
        })?;
        items.push(item);
    }
    validate_and_sort(items)
}

pub fn validate_and_sort(mut items: Vec<Item>) -> Result<Vec<Item>, Error> {
    let mut ids = HashSet::with_capacity(items.len());
    let mut total = 0_u64;

    for item in &items {
        if item.id.trim().is_empty() {
            return Err(Error::EmptyId);
        }
        if item.weight == 0 {
            return Err(Error::ZeroWeight {
                id: item.id.clone(),
            });
        }
        if !ids.insert(item.id.clone()) {
            return Err(Error::DuplicateId {
                id: item.id.clone(),
            });
        }
        total = total
            .checked_add(item.weight)
            .ok_or(Error::WeightOverflow)?;
    }

    items.sort_by(|left, right| left.id.cmp(&right.id));
    Ok(items)
}

pub fn seed_from_phrase(phrase: &str) -> [u8; 32] {
    let mut hasher = Sha256::new();
    hasher.update(b"sample-race-seed-v1\0");
    hasher.update(phrase.as_bytes());
    hasher.finalize().into()
}

pub fn parse_seed_hex(value: &str) -> Result<[u8; 32], Error> {
    let bytes = hex::decode(value).map_err(|_| Error::InvalidSeed)?;
    bytes.try_into().map_err(|_| Error::InvalidSeed)
}

pub fn input_digest(items: &[Item]) -> String {
    let mut hasher = Sha256::new();
    for item in items {
        let encoded = serde_json::to_vec(item).expect("serializing Item cannot fail");
        hasher.update(encoded);
        hasher.update(b"\n");
    }
    hex::encode(hasher.finalize())
}

pub fn draw(items: Vec<Item>, count: usize, seed: [u8; 32]) -> Result<Receipt, Error> {
    if count == 0 {
        return Err(Error::ZeroCount);
    }
    let mut remaining = validate_and_sort(items)?;
    if count > remaining.len() {
        return Err(Error::CountTooLarge {
            requested: count,
            available: remaining.len(),
        });
    }

    let digest = input_digest(&remaining);
    let mut total_weight = remaining
        .iter()
        .try_fold(0_u64, |sum, item| sum.checked_add(item.weight))
        .ok_or(Error::WeightOverflow)?;
    let mut rng = ChaCha20Rng::from_seed(seed);
    let mut selected = Vec::with_capacity(count);

    for draw_index in 1..=count {
        let ticket = unbiased_below(&mut rng, total_weight);
        let selected_index = locate_ticket(&remaining, ticket);
        let item = remaining.remove(selected_index);
        selected.push(DrawRecord {
            draw: draw_index,
            id: item.id,
            weight: item.weight,
            ticket,
            total_weight_before: total_weight,
            payload: item.payload,
        });
        total_weight -= selected.last().expect("just pushed a selection").weight;
    }

    Ok(Receipt {
        schema: RECEIPT_SCHEMA.to_owned(),
        input_sha256: digest,
        seed_hex: hex::encode(seed),
        requested_count: count,
        selected,
    })
}

pub fn verify(items: Vec<Item>, receipt: &Receipt) -> Result<(), Error> {
    if receipt.schema != RECEIPT_SCHEMA {
        return Err(Error::UnsupportedSchema {
            schema: receipt.schema.clone(),
        });
    }

    let items = validate_and_sort(items)?;
    let current_digest = input_digest(&items);
    if current_digest != receipt.input_sha256 {
        return Err(Error::InputDigestMismatch {
            receipt: receipt.input_sha256.clone(),
            current: current_digest,
        });
    }

    let seed = parse_seed_hex(&receipt.seed_hex)?;
    let replayed = draw(items, receipt.requested_count, seed)?;
    if &replayed != receipt {
        return Err(Error::ReceiptMismatch);
    }
    Ok(())
}

fn unbiased_below(rng: &mut impl RngCore, upper: u64) -> u64 {
    debug_assert!(upper > 0);
    let threshold = upper.wrapping_neg() % upper;
    loop {
        let value = rng.next_u64();
        if value >= threshold {
            return value % upper;
        }
    }
}

fn locate_ticket(items: &[Item], mut ticket: u64) -> usize {
    for (index, item) in items.iter().enumerate() {
        if ticket < item.weight {
            return index;
        }
        ticket -= item.weight;
    }
    unreachable!("ticket is always smaller than total weight")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn items() -> Vec<Item> {
        vec![
            Item {
                id: "gamma".into(),
                weight: 6,
                payload: None,
            },
            Item {
                id: "alpha".into(),
                weight: 1,
                payload: None,
            },
            Item {
                id: "beta".into(),
                weight: 3,
                payload: None,
            },
        ]
    }

    #[test]
    fn selection_is_stable_across_input_order() {
        let seed = seed_from_phrase("release-42");
        let forward = draw(items(), 2, seed).unwrap();
        let mut reversed = items();
        reversed.reverse();
        let backward = draw(reversed, 2, seed).unwrap();

        assert_eq!(forward, backward);
        assert_eq!(forward.selected.len(), 2);
    }

    #[test]
    fn verifies_an_untouched_receipt() {
        let source = items();
        let receipt = draw(source.clone(), 3, seed_from_phrase("demo")).unwrap();
        verify(source, &receipt).unwrap();
    }

    #[test]
    fn rejects_a_tampered_ticket() {
        let source = items();
        let mut receipt = draw(source.clone(), 2, seed_from_phrase("demo")).unwrap();
        receipt.selected[0].ticket ^= 1;

        assert!(matches!(
            verify(source, &receipt),
            Err(Error::ReceiptMismatch)
        ));
    }

    #[test]
    fn rejects_duplicate_ids() {
        let mut source = items();
        source.push(source[0].clone());

        assert!(matches!(
            draw(source, 1, [0; 32]),
            Err(Error::DuplicateId { .. })
        ));
    }

    #[test]
    fn rejects_weight_overflow() {
        let source = vec![
            Item {
                id: "a".into(),
                weight: u64::MAX,
                payload: None,
            },
            Item {
                id: "b".into(),
                weight: 1,
                payload: None,
            },
        ];

        assert!(matches!(
            draw(source, 1, [0; 32]),
            Err(Error::WeightOverflow)
        ));
    }

    #[test]
    fn rejects_blank_jsonl_lines() {
        let input = b"{\"id\":\"a\",\"weight\":1}\n\n";
        assert!(matches!(
            read_jsonl(&input[..]),
            Err(Error::BlankLine { line: 2 })
        ));
    }
}

/// Command-line adapter shared with dataset-kit.
pub mod cli;
