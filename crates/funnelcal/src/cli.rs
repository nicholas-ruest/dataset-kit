use std::fs::File;
use std::io::{self, BufReader};
use std::path::PathBuf;
use std::process::ExitCode;

use crate::{AuditConfig, AuditReport, audit_csv};
use clap::{Parser, ValueEnum};

#[derive(Debug, Parser)]
#[command(
    name = "funnelcal",
    version,
    about = "Audit calibration where selection decisions are actually made"
)]
struct Cli {
    /// CSV file containing item_id,boundary,score,selected,outcome.
    input: PathBuf,

    /// Number of equal-width calibration bins.
    #[arg(long, default_value_t = 10)]
    bins: usize,

    /// Minimum labeled selected items required at each boundary.
    #[arg(long, default_value_t = 20)]
    min_labels: usize,

    /// Maximum selected-population expected calibration error.
    #[arg(long, default_value_t = 0.08)]
    max_ece: f64,

    /// Minimum labeled-outcome fraction for candidates and selected items.
    #[arg(long, default_value_t = 0.8)]
    min_outcome_coverage: f64,

    /// Selection fraction below which a boundary is considered vacuous.
    #[arg(long, default_value_t = 0.05)]
    min_selection_coverage: f64,

    /// Output format.
    #[arg(long, value_enum, default_value_t = OutputFormat::Table)]
    format: OutputFormat,

    /// Exit with status 2 unless every boundary is calibrated and sufficiently evidenced.
    #[arg(long)]
    fail_on_review: bool,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum OutputFormat {
    Table,
    Json,
}

fn run_cli(cli: Cli) -> ExitCode {
    match run(cli) {
        Ok(code) => code,
        Err(error) => {
            eprintln!("error: {error}");
            ExitCode::FAILURE
        }
    }
}

fn run(cli: Cli) -> Result<ExitCode, Box<dyn std::error::Error>> {
    let config = AuditConfig {
        bins: cli.bins,
        min_labels: cli.min_labels,
        max_ece: cli.max_ece,
        min_outcome_coverage: cli.min_outcome_coverage,
        min_selection_coverage: cli.min_selection_coverage,
    };
    let file = File::open(&cli.input)?;
    let report = audit_csv(BufReader::new(file), config)?;

    match cli.format {
        OutputFormat::Table => print_table(&report),
        OutputFormat::Json => serde_json::to_writer_pretty(io::stdout().lock(), &report)?,
    }
    if matches!(cli.format, OutputFormat::Json) {
        println!();
    }

    if cli.fail_on_review && report.requires_review() {
        Ok(ExitCode::from(2))
    } else {
        Ok(ExitCode::SUCCESS)
    }
}

fn print_table(report: &AuditReport) {
    println!(
        "{:<24} {:>6} {:>6} {:>8} {:>8} {:>8} {:>9}  STATE",
        "BOUNDARY", "TOTAL", "KEPT", "KEEP%", "LABEL%", "ECE", "ECE DELTA"
    );
    for boundary in &report.boundaries {
        let ece = boundary
            .selected_metrics
            .as_ref()
            .map_or_else(|| "-".to_owned(), |metrics| format!("{:.4}", metrics.ece));
        let delta = boundary
            .ece_delta
            .map_or_else(|| "-".to_owned(), |value| format!("{value:+.4}"));
        println!(
            "{:<24} {:>6} {:>6} {:>7.1}% {:>7.1}% {:>8} {:>9}  {}",
            boundary.boundary,
            boundary.candidates,
            boundary.selected,
            boundary.selection_coverage * 100.0,
            boundary.selected_outcome_coverage * 100.0,
            ece,
            delta,
            boundary.state
        );
        for reason in &boundary.reasons {
            println!("  -> {reason}");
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
