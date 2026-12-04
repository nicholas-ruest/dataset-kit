use crate::{pack_file, verify_manifest, PackOptions};
use clap::{Parser, Subcommand};
use std::path::PathBuf;
use std::process::ExitCode;

#[derive(Debug, Parser)]
#[command(
    version,
    about = "Deterministic JSONL microbatch packing and verification"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Pack a JSONL file into content-addressed microbatches.
    Pack {
        /// Input JSONL file.
        input: PathBuf,
        /// New destination directory. It must not already exist.
        #[arg(short, long)]
        output: PathBuf,
        /// Maximum records per batch.
        #[arg(long, default_value_t = 1_000)]
        max_records: usize,
        /// Maximum bytes per batch, including newlines.
        #[arg(long, default_value_t = 1_048_576)]
        max_bytes: usize,
        /// Dotted path to a scalar partition field, such as tenant.id.
        #[arg(long)]
        partition_by: Option<String>,
    },
    /// Verify a manifest and every declared batch.
    Verify {
        /// Path to manifest.json.
        manifest: PathBuf,
    },
}

fn run_cli(cli: Cli) -> ExitCode {
    let result = match cli.command {
        Command::Pack {
            input,
            output,
            max_records,
            max_bytes,
            partition_by,
        } => pack_file(
            input,
            output,
            &PackOptions {
                max_records,
                max_bytes,
                partition_by,
            },
        )
        .map(|manifest| {
            format!(
                "packed {} records ({} bytes) into {} batches",
                manifest.total_records,
                manifest.total_bytes,
                manifest.batches.len()
            )
        }),
        Command::Verify { manifest } => verify_manifest(manifest).map(|verified| {
            format!(
                "verified {} batches, {} records, {} bytes",
                verified.batches, verified.records, verified.bytes
            )
        }),
    };

    match result {
        Ok(message) => {
            println!("{message}");
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("error: {error}");
            ExitCode::FAILURE
        }
    }
}

/// Build this tool's argument schema for standalone or kit use.
#[must_use]
pub fn command() -> clap::Command {
    <Cli as clap::CommandFactory>::command()
}

/// Execute arguments validated against this tool's schema.
pub fn run_matches(matches: &clap::ArgMatches) -> std::process::ExitCode {
    match <Cli as clap::FromArgMatches>::from_arg_matches(matches) {
        Ok(cli) => run_cli(cli),
        Err(error) => {
            let _ = error.print();
            std::process::ExitCode::from(2)
        }
    }
}

/// Run the original standalone command.
pub fn entry() -> std::process::ExitCode {
    run_matches(&command().get_matches())
}
