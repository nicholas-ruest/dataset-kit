use std::fs;
use std::process::Command;
use tempfile::tempdir;

#[test]
fn cli_packs_and_verifies() {
    let root = tempdir().unwrap();
    let input = root.path().join("events.jsonl");
    let output = root.path().join("batches");
    fs::write(
        &input,
        "{\"tenant\":\"north\",\"value\":1}\n{\"tenant\":\"south\",\"value\":2}\n",
    )
    .unwrap();

    let pack = kit_command()
        .args([
            "pack",
            input.to_str().unwrap(),
            "--output",
            output.to_str().unwrap(),
            "--partition-by",
            "tenant",
            "--max-records",
            "1",
        ])
        .output()
        .unwrap();
    assert!(
        pack.status.success(),
        "{}",
        String::from_utf8_lossy(&pack.stderr)
    );
    assert!(String::from_utf8_lossy(&pack.stdout).contains("into 2 batches"));

    let verify = kit_command()
        .args(["verify", output.join("manifest.json").to_str().unwrap()])
        .output()
        .unwrap();
    assert!(
        verify.status.success(),
        "{}",
        String::from_utf8_lossy(&verify.stderr)
    );
    assert!(String::from_utf8_lossy(&verify.stdout).contains("verified 2 batches"));
}

#[test]
fn cli_fails_closed_on_invalid_json() {
    let root = tempdir().unwrap();
    let input = root.path().join("broken.jsonl");
    let output = root.path().join("batches");
    fs::write(&input, "not-json\n").unwrap();

    let result = kit_command()
        .args([
            "pack",
            input.to_str().unwrap(),
            "--output",
            output.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(!result.status.success());
    assert!(String::from_utf8_lossy(&result.stderr).contains("line 1 is not valid JSON"));
    assert!(!output.exists());
}

fn kit_command() -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_dataset-kit"));
    command
        .arg("batch-crate")
        .current_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/crates/batch-crate"));
    command
}
