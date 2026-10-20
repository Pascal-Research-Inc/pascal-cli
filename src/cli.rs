//! Command definitions and argument parsing.

use std::ffi::OsString;

use clap::error::ErrorKind;
use clap::{Parser, Subcommand, ValueEnum};

use crate::error::CliError;
use crate::output::{OUTPUT_ENV, OutputFormat};

#[derive(Debug, Parser)]
#[command(
    name = "pascal-cli",
    version,
    about = "Trade on Pascal from the command line",
    arg_required_else_help = true
)]
pub struct Cli {
    /// Output format (default: table on a terminal, JSON otherwise)
    #[arg(short, long, global = true, value_enum, env = OUTPUT_ENV)]
    pub output: Option<OutputFormat>,

    /// Request timeout in seconds
    #[arg(long, global = true, default_value_t = 15, env = "PASCAL_CLI_TIMEOUT",
        value_parser = clap::value_parser!(u64).range(1..))]
    pub timeout: u64,

    #[command(subcommand)]
    pub command: Command,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    /// Browse Pascal markets
    #[command(subcommand)]
    Markets(MarketsCommand),

    /// Show the CLI version; supports JSON output
    Version,
}

#[derive(Debug, Subcommand)]
pub enum MarketsCommand {
    /// List unresolved markets in symbol order
    #[command(after_help = "Examples:
  pascal-cli markets list --limit 5
  pascal-cli markets list --fields symbol,mark_price,taker_fee_rate -o json
  pascal-cli markets list --limit 1 --fields all -o json

Planned: search, book, trades, candles, filtering, and ordering.")]
    List(MarketsListArgs),

    /// Get one market by symbol, including resolved markets
    #[command(after_help = "Examples:
  pascal-cli markets get EXAMPLE.ALICE
  pascal-cli markets get EXAMPLE.ALICE --fields symbol,rules_url,resolution -o json")]
    Get(MarketsGetArgs),
}

#[derive(Debug, clap::Args)]
pub struct MarketsListArgs {
    /// Maximum number of markets to display (applied after fetching)
    #[arg(long, default_value_t = 20, value_parser = clap::value_parser!(u32).range(1..))]
    pub limit: u32,

    /// Comma-separated top-level fields, or 'all' for full details
    #[arg(
        long,
        default_value = "symbol,mark_price,best_bid,best_ask,market_description"
    )]
    pub fields: String,
}

#[derive(Debug, clap::Args)]
pub struct MarketsGetArgs {
    /// Market symbol in EVENT.MARKET format, normalized to uppercase
    pub symbol: String,

    /// Comma-separated top-level fields, or 'all' for full details
    #[arg(long, default_value = "all")]
    pub fields: String,
}

/// Keep the primary diagnostic, including required arguments on continuation lines.
pub fn usage_error(error: &clap::Error) -> CliError {
    let message = if error.kind() == ErrorKind::DisplayHelpOnMissingArgumentOrSubcommand {
        "A command is required.".into()
    } else {
        error
            .to_string()
            .lines()
            .take_while(|line| !line.trim().is_empty())
            .map(str::trim)
            .collect::<Vec<_>>()
            .join(" ")
            .trim_start_matches("error: ")
            .to_owned()
    };
    CliError::usage(message)
}

/// Recover the output preference when clap cannot parse the invocation.
/// This keeps errors machine-readable for agents and scripts that explicitly request JSON.
/// Respect `--` and the same flag spellings and environment variable as clap.
pub fn error_output(args: &[OsString]) -> OutputFormat {
    let mut args = args.iter().map(|arg| arg.to_string_lossy());
    let mut requested = None;
    while let Some(arg) = args.next() {
        let value = match arg.as_ref() {
            "--" => break,
            "-o" | "--output" => args.next().map(|value| value.into_owned()),
            _ => arg
                .strip_prefix("--output=")
                .or_else(|| arg.strip_prefix("-o"))
                .map(str::to_owned),
        };
        requested = value.or(requested);
    }
    let requested = requested.or_else(|| std::env::var(OUTPUT_ENV).ok());
    OutputFormat::resolve(requested.and_then(|value| OutputFormat::from_str(&value, false).ok()))
}
