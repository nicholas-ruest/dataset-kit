use crate::{draw, read_jsonl, seed_from_phrase, verify, Receipt};
use clap::{Parser, Subcommand};
use serde::Serialize;
use std::fs::{self, File, OpenOptions};
use std::io::{self, BufReader, Write};
use std::path::{Path, PathBuf};

#[derive(Debug, Parser)]
#[command(author, version, about)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Select weighted items without replacement and emit a receipt.
    Draw {
        /// JSONL file, or - for standard input.
        #[arg(short, long)]
        input: PathBuf,
        /// Number of distinct items to select.
        #[arg(short, long)]
        count: usize,
        /// Reproducible seed phrase. A random seed is used when omitted.
        #[arg(long)]
        seed: Option<String>,
        /// Receipt path. Prints to standard output when omitted.
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Replay a receipt against its original JSONL input.
    Verify {
        /// Original JSONL file, or - for standard input.
        #[arg(short, long)]
        input: PathBuf,
        /// Receipt produced by `sample-race draw`.
        #[arg(short, long)]
        receipt: PathBuf,
    },
}

#[derive(Serialize)]
struct VerificationSummary<'a> {
    status: &'static str,
    input_sha256: &'a str,
    selected: usize,
}

fn run_cli(cli: Cli) -> std::process::ExitCode {
    match run(cli) {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("error: {error}");
            std::process::ExitCode::FAILURE
        }
    }
}

fn run(cli: Cli) -> Result<(), Box<dyn std::error::Error>> {
    match cli.command {
        Command::Draw {
            input,
            count,
            seed,
            output,
        } => {
            let items = load_items(&input)?;
            let seed = match seed {
                Some(phrase) => seed_from_phrase(&phrase),
                None => {
                    let mut value = [0_u8; 32];
                    getrandom::fill(&mut value)?;
                    value
                }
            };
            let receipt = draw(items, count, seed)?;
            let mut encoded = serde_json::to_vec_pretty(&receipt)?;
            encoded.push(b'\n');
            write_receipt(output.as_deref(), &encoded)?;
        }
        Command::Verify { input, receipt } => {
            let items = load_items(&input)?;
            let receipt: Receipt = serde_json::from_reader(BufReader::new(File::open(receipt)?))?;
            verify(items, &receipt)?;
            serde_json::to_writer_pretty(
                io::stdout().lock(),
                &VerificationSummary {
                    status: "valid",
                    input_sha256: &receipt.input_sha256,
                    selected: receipt.selected.len(),
                },
            )?;
            println!();
        }
    }
    Ok(())
}

fn load_items(path: &Path) -> Result<Vec<crate::Item>, Box<dyn std::error::Error>> {
    if path == Path::new("-") {
        return Ok(read_jsonl(io::stdin().lock())?);
    }
    Ok(read_jsonl(BufReader::new(File::open(path)?))?)
}

fn write_receipt(path: Option<&Path>, bytes: &[u8]) -> io::Result<()> {
    match path {
        None => io::stdout().lock().write_all(bytes),
        Some(path) => {
            if let Some(parent) = path
                .parent()
                .filter(|parent| !parent.as_os_str().is_empty())
            {
                fs::create_dir_all(parent)?;
            }
            let mut file = OpenOptions::new().write(true).create_new(true).open(path)?;
            file.write_all(bytes)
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
