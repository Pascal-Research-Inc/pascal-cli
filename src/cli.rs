//! Command definitions and argument parsing.

use std::ffi::OsString;

use clap::error::ErrorKind;
use clap::{Parser, Subcommand, ValueEnum};

use crate::error::CliError;
use crate::output::{OUTPUT_ENV, OutputFormat};

#[derive(Debug, Parser)]
#[command(
    name = "pascal",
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
    Market(MarketCommand),

    /// Show the CLI version; supports JSON output
    Version,
}

#[derive(Debug, Subcommand)]
pub enum MarketCommand {
    /// List unresolved markets, ranked by 24-hour volume by default
    #[command(after_help = "Examples:
  pascal market list --limit 5
  pascal market list --sort symbol
  pascal market list --fields symbol,mark_price,taker_fee_rate -o json
  pascal market list --limit 1 --fields all -o json

Planned: search, book, trades, candles, and filtering.")]
    List(MarketListArgs),

    /// Get one market by symbol, including resolved markets
    #[command(after_help = "Examples:
  pascal market get EXAMPLE.ALICE
  pascal market get EXAMPLE.ALICE --fields symbol,rules_url,resolution -o json")]
    Get(MarketGetArgs),
}

#[derive(Debug, clap::Args)]
pub struct MarketListArgs {
    /// Maximum number of markets to display (applied after fetching)
    #[arg(long, default_value_t = 20, value_parser = clap::value_parser!(u32).range(1..))]
    pub limit: u32,

    /// Market ordering; volume ranks by rolling 24-hour contracts traded
    #[arg(long, value_enum, default_value = "volume")]
    pub sort: MarketSort,

    /// Comma-separated top-level fields, or 'all' for full details
    #[arg(
        long,
        default_value = "symbol,event_description,market_description,mark_price,best_bid,best_ask,volume_24h"
    )]
    pub fields: String,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum MarketSort {
    /// Highest 24-hour contract volume first, then symbol ascending
    Volume,
    /// Symbol ascending
    Symbol,
}

#[derive(Debug, clap::Args)]
pub struct MarketGetArgs {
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
