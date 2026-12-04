use std::process::Command;

const TOOLS: &[&str] = &[
    "shard-sieve",
    "batch-crate",
    "holdout-safe",
    "sample-race",
    "chain-lens",
    "prereg-gate",
    "funnelcal",
];

#[test]
fn every_tool_is_discoverable_and_has_nested_help() {
    let root = Command::new(env!("CARGO_BIN_EXE_dataset-kit"))
        .arg("--help")
        .output()
        .unwrap();
    assert!(root.status.success());
    let help = String::from_utf8(root.stdout).unwrap();
    for tool in TOOLS {
        assert!(help.contains(tool));
        let output = Command::new(env!("CARGO_BIN_EXE_dataset-kit"))
            .args([*tool, "--help"])
            .output()
            .unwrap();
        assert!(output.status.success(), "{tool}");
        assert!(String::from_utf8_lossy(&output.stdout).contains(&format!("dataset-kit {tool}")));
    }
}

#[test]
fn unknown_tool_is_a_usage_error() {
    let output = Command::new(env!("CARGO_BIN_EXE_dataset-kit"))
        .arg("not-a-tool")
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(2));
    assert!(output.stdout.is_empty());
}

#[test]
fn split_fold_can_be_packed_and_verified() {
    let temp = tempfile::tempdir().unwrap();
    let input = temp.path().join("input.jsonl");
    let folds = temp.path().join("folds");
    let batches = temp.path().join("batches");
    std::fs::write(
        &input,
        concat!(
            "{\"patient\":\"a\",\"value\":1}\n",
            "{\"patient\":\"a\",\"value\":2}\n",
            "{\"patient\":\"b\",\"value\":3}\n",
            "{\"patient\":\"c\",\"value\":4}\n",
            "{\"patient\":\"d\",\"value\":5}\n",
        ),
    )
    .unwrap();
    let run = |args: &[&std::ffi::OsStr]| {
        let result = Command::new(env!("CARGO_BIN_EXE_dataset-kit"))
            .args(args)
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
    };
    run(&[
        "holdout-safe".as_ref(),
        "split".as_ref(),
        "--input".as_ref(),
        input.as_os_str(),
        "--group-field".as_ref(),
        "patient".as_ref(),
        "--folds".as_ref(),
        "2".as_ref(),
        "--out-dir".as_ref(),
        folds.as_os_str(),
    ]);
    let fold = folds.join("fold-000.jsonl");
    run(&[
        "batch-crate".as_ref(),
        "pack".as_ref(),
        fold.as_os_str(),
        "--output".as_ref(),
        batches.as_os_str(),
        "--max-records".as_ref(),
        "1".as_ref(),
    ]);
    let manifest = batches.join("manifest.json");
    run(&[
        "batch-crate".as_ref(),
        "verify".as_ref(),
        manifest.as_os_str(),
    ]);
}
