use assert_cmd::Command;
use predicates::prelude::*;
use serde_json::Value;
use std::fs;
use tempfile::tempdir;

const ITEMS: &str = concat!(
    "{\"id\":\"control\",\"weight\":1,\"payload\":{\"cohort\":\"A\"}}\n",
    "{\"id\":\"candidate\",\"weight\":4,\"payload\":{\"cohort\":\"B\"}}\n",
    "{\"id\":\"holdout\",\"weight\":2,\"payload\":{\"cohort\":\"C\"}}\n"
);

#[test]
fn draw_then_verify_round_trip() {
    let temp = tempdir().unwrap();
    let input = temp.path().join("items.jsonl");
    let receipt = temp.path().join("receipt.json");
    fs::write(&input, ITEMS).unwrap();

    kit_command()
        .args([
            "draw",
            "--input",
            input.to_str().unwrap(),
            "--count",
            "2",
            "--seed",
            "nightly-demo",
            "--output",
            receipt.to_str().unwrap(),
        ])
        .assert()
        .success();

    let parsed: Value = serde_json::from_slice(&fs::read(&receipt).unwrap()).unwrap();
    assert_eq!(parsed["selected"].as_array().unwrap().len(), 2);

    kit_command()
        .args([
            "verify",
            "--input",
            input.to_str().unwrap(),
            "--receipt",
            receipt.to_str().unwrap(),
        ])
        .assert()
        .success()
        .stdout(predicate::str::contains("\"status\": \"valid\""));
}

#[test]
fn verify_rejects_changed_input() {
    let temp = tempdir().unwrap();
    let input = temp.path().join("items.jsonl");
    let receipt = temp.path().join("receipt.json");
    fs::write(&input, ITEMS).unwrap();

    kit_command()
        .args([
            "draw",
            "-i",
            input.to_str().unwrap(),
            "-c",
            "1",
            "--seed",
            "nightly-demo",
            "-o",
            receipt.to_str().unwrap(),
        ])
        .assert()
        .success();

    fs::write(&input, ITEMS.replace("\"weight\":4", "\"weight\":5")).unwrap();
    kit_command()
        .args([
            "verify",
            "-i",
            input.to_str().unwrap(),
            "-r",
            receipt.to_str().unwrap(),
        ])
        .assert()
        .failure()
        .stderr(predicate::str::contains("input digest differs"));
}

#[test]
fn refuses_to_overwrite_a_receipt() {
    let temp = tempdir().unwrap();
    let input = temp.path().join("items.jsonl");
    let receipt = temp.path().join("receipt.json");
    fs::write(&input, ITEMS).unwrap();
    fs::write(&receipt, b"keep me").unwrap();

    kit_command()
        .args([
            "draw",
            "-i",
            input.to_str().unwrap(),
            "-c",
            "1",
            "-o",
            receipt.to_str().unwrap(),
        ])
        .assert()
        .failure();

    assert_eq!(fs::read(&receipt).unwrap(), b"keep me");
}

#[test]
fn writes_a_relative_receipt_path() {
    let temp = tempdir().unwrap();
    fs::write(temp.path().join("items.jsonl"), ITEMS).unwrap();

    kit_command()
        .current_dir(temp.path())
        .args([
            "draw",
            "-i",
            "items.jsonl",
            "-c",
            "1",
            "--seed",
            "relative-path",
            "-o",
            "receipt.json",
        ])
        .assert()
        .success();

    assert!(temp.path().join("receipt.json").is_file());
}

fn kit_command() -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_dataset-kit"));
    command
        .arg("sample-race")
        .current_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/crates/sample-race"));
    command
}
