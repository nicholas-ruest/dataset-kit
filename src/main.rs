use std::process::ExitCode;

fn main() -> ExitCode {
    let command = clap::Command::new("dataset-kit")
        .version(env!("CARGO_PKG_VERSION"))
        .about("Dataset preparation and evaluation: seven tools, one Rust executable")
        .subcommand_required(true)
        .arg_required_else_help(true);
    let command = command.subcommand(shard_sieve::cli::command().name("shard-sieve"));
    let command = command.subcommand(batch_crate::cli::command().name("batch-crate"));
    let command = command.subcommand(holdout_safe::cli::command().name("holdout-safe"));
    let command = command.subcommand(sample_race::cli::command().name("sample-race"));
    let command = command.subcommand(chain_lens::cli::command().name("chain-lens"));
    let command = command.subcommand(prereg_gate::cli::command().name("prereg-gate"));
    let command = command.subcommand(funnelcal::cli::command().name("funnelcal"));
    let matches = command.get_matches();
    match matches.subcommand() {
        Some(("shard-sieve", args)) => shard_sieve::cli::run_matches(args),
        Some(("batch-crate", args)) => batch_crate::cli::run_matches(args),
        Some(("holdout-safe", args)) => holdout_safe::cli::run_matches(args),
        Some(("sample-race", args)) => sample_race::cli::run_matches(args),
        Some(("chain-lens", args)) => chain_lens::cli::run_matches(args),
        Some(("prereg-gate", args)) => prereg_gate::cli::run_matches(args),
        Some(("funnelcal", args)) => funnelcal::cli::run_matches(args),
        _ => ExitCode::from(2),
    }
}
