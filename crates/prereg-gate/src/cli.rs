use std::fs;
use std::path::PathBuf;
use std::process::ExitCode;

use crate::{Verdict, evaluate};
use clap::{Args, Parser, Subcommand};

#[derive(Debug, Parser)]
#[command(author, version, about)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Evaluate evidence against a preregistered experiment.
    Check(CheckArgs),
}

#[derive(Debug, Args)]
struct CheckArgs {
    /// TOML preregistration contract.
    #[arg(long)]
    spec: PathBuf,
    /// CSV evidence with metric,value columns.
    #[arg(long)]
    evidence: PathBuf,
    /// Write the JSON receipt to this path instead of stdout.
    #[arg(long)]
    output: Option<PathBuf>,
    /// Render indented JSON.
    #[arg(long)]
    pretty: bool,
}

fn run_cli(cli: Cli) -> ExitCode {
    match run(cli) {
        Ok(verdict) => ExitCode::from(verdict.exit_code()),
        Err(error) => {
            eprintln!("error: {error}");
            ExitCode::FAILURE
        }
    }
}

fn run(cli: Cli) -> Result<Verdict, Box<dyn std::error::Error>> {
    let Cli { command } = cli;
    match command {
        Command::Check(args) => {
            let spec = fs::read(&args.spec)?;
            let evidence = fs::read(&args.evidence)?;
            let receipt = evaluate(&spec, &evidence)?;
            let json = if args.pretty {
                serde_json::to_string_pretty(&receipt)?
            } else {
                serde_json::to_string(&receipt)?
            };

            if let Some(output) = args.output {
                fs::write(output, format!("{json}\n"))?;
            } else {
                println!("{json}");
            }
            Ok(receipt.verdict)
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
