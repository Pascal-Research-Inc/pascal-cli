//! Command syntax and recovery of output preferences for parse failures.

use std::ffi::OsString;
use std::num::NonZeroU64;

use schemars::JsonSchema;
use serde::Deserialize;

use clap::error::ErrorKind;
use clap::{Parser, Subcommand, ValueEnum};

use crate::error::CliError;
use crate::output::OutputFormat;
use crate::params::{
    AccountParams, CandleParams, FillsParams, MarketGetParams, MarketListParams,
    MarketSearchParams, SchemaParams, TradesParams, TransfersParams,
};

#[derive(Debug, clap::Args, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GlobalArgs {
    /// Output format (default: table on a terminal, JSON otherwise).
    #[arg(short, long, global = true, value_enum, env = "PASCAL_CLI_OUTPUT")]
    #[serde(default)]
    pub output: Option<OutputFormat>,

    /// Request timeout in seconds.
    #[arg(long, global = true, default_value_t = default_timeout(), env = "PASCAL_CLI_TIMEOUT")]
    #[serde(default = "default_timeout")]
    #[schemars(range(max = u64::MAX))]
    pub timeout: NonZeroU64,
}

fn default_timeout() -> NonZeroU64 {
    NonZeroU64::new(15).expect("positive timeout")
}

#[derive(Debug, Parser)]
#[command(
    name = "pascal",
    version,
    about = "Trade on Pascal from the command line",
    arg_required_else_help = true
)]
pub struct Cli {
    #[command(flatten)]
    pub global: GlobalArgs,
    #[command(subcommand)]
    pub command: Command,
}

#[derive(Debug, Subcommand, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Command {
    /// Browse Pascal markets
    #[command(subcommand)]
    Market(MarketCommand),
    /// Read public account state and history
    #[command(subcommand)]
    Account(AccountCommand),
    /// Serve read-only tools over MCP stdio
    Mcp,
    /// Show the installed CLI and JSON contract versions
    Version,
    /// Describe commands, validated inputs, and JSON output schemas offline
    #[command(after_help = "Examples:
  pascal schema
  pascal schema market list")]
    Schema(SchemaParams),
}

#[derive(Debug, Subcommand, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MarketCommand {
    /// List unresolved markets, ranked by 24-hour volume by default
    #[command(after_help = "Examples:
  pascal market list --limit 5
  pascal market list --sort symbol
  pascal market list -o json | jq '.data[] | {symbol, mark_price}'")]
    List(MarketListParams),
    /// Get one market by symbol, including resolved markets
    #[command(after_help = "Examples:
  pascal market get EXAMPLE.ALICE
  pascal market get EXAMPLE.ALICE -o json | jq '.data.resolution'")]
    Get(MarketGetParams),
    /// Search market symbols, descriptions, topics, and tags
    Search(MarketSearchParams),
    /// Get the order book for one market
    Book(MarketGetParams),
    /// Get one page of public trades, newest first
    Trades(TradesParams),
    /// Get trade candles ending before a timestamp
    Candles(CandleParams),
}

#[derive(Debug, Subcommand, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AccountCommand {
    /// Get collateral, open orders, positions, and pending transfers
    Get(AccountParams),
    /// Get one page of fills, newest first
    Fills(FillsParams),
    /// Get one page of deposits, withdrawals, and rewards, newest first
    Transfers(TransfersParams),
}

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

/// Recover the same flag spellings and environment preference when parsing fails.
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
    let requested = requested.or_else(|| std::env::var("PASCAL_CLI_OUTPUT").ok());
    OutputFormat::resolve(requested.and_then(|value| OutputFormat::from_str(&value, false).ok()))
}
