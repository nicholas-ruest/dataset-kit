use std::process::Command;

use tempfile::NamedTempFile;

fn sample_file() -> NamedTempFile {
    let file = NamedTempFile::new().unwrap();
    std::fs::write(
        file.path(),
        "item_id,boundary,score,selected,outcome\na,route,0,true,0\nb,route,1,true,1\nc,route,0,false,0\nd,route,1,false,1\n",
    )
    .unwrap();
    file
}

#[test]
fn json_cli_reports_ready_boundary() {
    let file = sample_file();
    let output = kit_command()
        .args([
            file.path().to_str().unwrap(),
            "--format",
            "json",
            "--bins",
            "2",
            "--min-labels",
            "2",
        ])
        .output()
        .unwrap();

    assert!(output.status.success());
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert!(stdout.contains("CALIBRATED_AT_BOUNDARY"));
}

#[test]
fn gate_uses_exit_code_two_for_unverified_boundary() {
    let file = sample_file();
    let status = kit_command()
        .args([
            file.path().to_str().unwrap(),
            "--min-labels",
            "3",
            "--fail-on-review",
        ])
        .status()
        .unwrap();

    assert_eq!(status.code(), Some(2));
}

fn kit_command() -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_dataset-kit"));
    command
        .arg("funnelcal")
        .current_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/crates/funnelcal"));
    command
}
