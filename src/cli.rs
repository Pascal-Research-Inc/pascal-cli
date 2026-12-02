//! Command syntax and recovery of output preferences for parse failures.

use std::ffi::OsString;
use std::num::NonZeroU64;
use std::path::PathBuf;

use schemars::JsonSchema;
use serde::{Deserialize, Deserializer, Serialize, de};
use serde_json::Value;

use clap::error::ErrorKind;
use clap::{Parser, Subcommand, ValueEnum};

use crate::agent::InstallParams;
use crate::credentials::ConfigureParams;
use crate::error::CliError;
use crate::output::OutputFormat;
use crate::params::history::{
    BatchCandlesParams, BatchTradesParams, PnlMoversParams, PnlParams, PositionHistoryParams,
    ResolutionsParams, ResolvedMarketsParams,
};
use crate::params::orders::{
    BatchParams, CancelAllParams, CancelParams, OrderId, OrderListParams, OrderStatusParams,
    OutcomeParams, PlaceParams, UsdAmount, WriteOptions,
};
use crate::params::{
    AccountParams, CandleParams, DoctorParams, FillsParams, MarketEventParams, MarketGetParams,
    MarketListParams, MarketSearchParams, Owner, SchemaParams, TradesParams, TransfersParams,
};
use crate::watch::params::WatchCommand;

#[derive(Debug, clap::Args, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GlobalArgs {
    /// Configuration file (default: $XDG_CONFIG_HOME/pascal/config.json or ~/.config/pascal/config.json).
    /// PASCAL_OWNER_PUBLIC_KEY and PASCAL_TRADING_PRIVATE_KEY replace the default file, not one named here.
    #[arg(long, global = true, env = "PASCAL_CLI_CONFIG")]
    pub config: Option<PathBuf>,

    /// Output format (default: table on a terminal, JSON otherwise).
    #[arg(short, long, global = true, value_enum, env = "PASCAL_CLI_OUTPUT")]
    #[serde(default)]
    pub output: Option<OutputFormat>,

    /// Request timeout in seconds; watch disconnects after 20 seconds plus this value without a frame.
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
    /// Configure or inspect a local trading identity
    #[command(subcommand)]
    Auth(AuthCommand),
    /// Buy, sell, place, or cancel orders with the configured trading key, or check them
    #[command(subcommand)]
    Order(OrderGroup),
    /// Stream public WebSocket snapshots and updates; no credentials required
    #[command(subcommand)]
    Watch(WatchCommand),
    /// Serve tools over MCP stdio; trading requires explicit opt-in
    Mcp(McpParams),
    /// Material for AI agents using this CLI
    #[command(subcommand)]
    Agent(AgentCommand),
    /// Check that everything needed to trade is in place, with a fix for each problem
    ///
    /// Run it before trading. It checks the API and clock, region restrictions,
    /// credentials, trading key, collateral, open orders, and the per-order limit; each
    /// reports ok, warn, fail, or skipped, with a remedy. data.ready is false, and the
    /// command exits 1, when any check fails.
    #[command(after_help = "Examples:
  pascal doctor
  pascal doctor -o json | jq '.data.checks[] | select(.status != \"ok\")'")]
    Doctor(DoctorParams),
    /// Show the installed CLI and JSON contract versions
    Version,
    /// Describe commands, validated inputs, and JSON output schemas offline
    #[command(after_help = "Examples:
  pascal schema
  pascal schema market list")]
    Schema(SchemaParams),
}

impl Command {
    /// The account this command reads or trades for, when it takes one.
    pub fn owner_mut(&mut self) -> Option<&mut Option<Owner>> {
        Some(match self {
            Self::Account(AccountCommand::Get(p)) => &mut p.owner,
            Self::Account(AccountCommand::Fills(p)) => &mut p.owner,
            Self::Account(AccountCommand::Transfers(p)) => &mut p.owner,
            Self::Account(AccountCommand::PositionHistory(p)) => &mut p.owner,
            Self::Account(AccountCommand::Resolutions(p)) => &mut p.owner,
            Self::Account(AccountCommand::Pnl(p)) => &mut p.owner,
            Self::Account(AccountCommand::PnlMovers(p)) => &mut p.owner,
            Self::Order(OrderGroup::Write(command)) => command.owner_mut(),
            Self::Order(OrderGroup::Read(OrderRead::List(p))) => &mut p.owner,
            Self::Order(OrderGroup::Read(OrderRead::Status(p))) => &mut p.owner,
            Self::Watch(WatchCommand::Account(p)) => &mut p.owner,
            _ => return None,
        })
    }
}

#[derive(Debug, Subcommand, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AuthCommand {
    /// Store the owner and a trading key read from a hidden prompt or stdin; does not register it
    Configure(ConfigureParams),
    /// Show the configured owner, derived signer, and credential source without exposing secrets
    Status,
    /// Verify that the configured trading key is active and unexpired through the public API
    Check,
}

#[derive(Debug, Subcommand, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentCommand {
    /// Print the guide for AI agents: how to call the CLI, units, the Yes/No
    /// mapping, the safe trading loop, and recovery. Always plain text.
    Context,
    /// Install the pascal and pascal-setup skills for Claude Code or Codex
    #[command(after_help = "Examples:
  pascal agent install --target claude
  pascal agent install --target codex --scope project")]
    Install(InstallParams),
}

#[derive(Debug, clap::Args, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct McpParams {
    /// Expose and authorize order tools using the configured trading key.
    #[arg(long)]
    #[serde(default)]
    pub enable_trading: bool,
    /// Reject order tool calls that could lock more collateral than this many USD;
    /// reduce-only orders and cancels are exempt. Tool calls cannot change it.
    #[arg(long, env = "PASCAL_CLI_MAX_ORDER_USD")]
    pub max_order_usd: Option<UsdAmount>,
}

/// The `order` commands: signed writes, then public reads that check orders.
#[derive(Debug, Subcommand)]
pub enum OrderGroup {
    #[command(flatten)]
    Write(OrderCommand),
    /// Send up to 50 orders, or up to 50 cancels, in one request
    ///
    /// Items use their command's input, such as {"buy": {...}}; a batch holds only buy,
    /// sell, and place items, or only cancel items. Each item succeeds or fails on its own:
    /// the response is ok with one result per item, and meta.failed counts failures. After
    /// a partial failure, resend only the failed items.
    #[command(after_help = "Examples:
  pascal order batch --file ladder.json --dry-run
  cat ladder.json | pascal order batch --file - --yes")]
    Batch(BatchParams),
    #[command(flatten)]
    Read(OrderRead),
}

impl OrderGroup {
    /// Confirmation controls for commands that write; reads have none.
    pub fn write_options(&self) -> Option<&WriteOptions> {
        match self {
            Self::Write(command) => Some(command.write()),
            Self::Batch(batch) => Some(&batch.write),
            Self::Read(_) => None,
        }
    }

    pub fn write_options_mut(&mut self) -> Option<&mut WriteOptions> {
        match self {
            Self::Write(command) => Some(command.write_mut()),
            Self::Batch(batch) => Some(&mut batch.write),
            Self::Read(_) => None,
        }
    }

    /// Batch items are validated when they are read.
    pub fn validate(&self) -> Result<(), CliError> {
        match self {
            Self::Write(command) => command.validate(),
            Self::Batch(_) | Self::Read(_) => Ok(()),
        }
    }
}

impl<'de> Deserialize<'de> for OrderGroup {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        // Dispatch on the operation name so parameter errors stay specific.
        let mut value = Value::deserialize(deserializer)?;
        let operation = value
            .as_object()
            .filter(|operation| operation.len() == 1)
            .and_then(|operation| operation.keys().next().cloned());
        let group = match operation.as_deref() {
            Some("list" | "status") => OrderRead::deserialize(value).map(Self::Read),
            Some("batch") => BatchParams::deserialize(value["batch"].take()).map(Self::Batch),
            _ => OrderCommand::deserialize(value).map(Self::Write),
        };
        group.map_err(de::Error::custom)
    }
}

/// Order lookups from the public account snapshot and fills. No key is needed.
#[derive(Debug, Subcommand, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum OrderRead {
    /// List open orders, optionally in one market
    List(OrderListParams),
    /// Check whether an order is open, closed with fills, or not found
    ///
    /// Pascal has no endpoint for one order, so this reads open orders and the newest 500
    /// fills. open: resting on the book. closed: no longer open, with fills. not_found:
    /// neither, which does not prove a rejection. Use it after WRITE_OUTCOME_UNKNOWN with
    /// the arguments in error.details.check_command.
    #[command(after_help = "Examples:
  pascal order status --client-order-id 1796093619720711 --symbol EXAMPLE.ALICE
  pascal order status --order-id 987654321")]
    Status(OrderStatusParams),
}

#[derive(Debug, Clone, Subcommand, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum OrderCommand {
    /// Buy Yes or No contracts; sent as the matching bid or ask
    ///
    /// The price is that of the outcome bought, 0 to 1 USD per contract, and the order can
    /// lock up to size times price in collateral. Buying Yes bids at the price; buying No
    /// asks at 1 minus it. Buying the outcome opposite a position nets against it. A client
    /// order ID is generated when omitted; keep it from the result to check the order.
    #[command(after_help = "Examples:
  pascal order buy EXAMPLE.ALICE --outcome yes --price 0.30 --size 10
  pascal order buy EXAMPLE.ALICE --outcome no --price 0.30 --size 10 --dry-run")]
    Buy(OutcomeParams),
    /// Sell Yes or No contracts you hold; never opens the opposite position
    ///
    /// The price is that of the outcome sold. Sells are reduce-only: selling Yes asks at the
    /// price, and selling No bids at 1 minus it. To switch sides, buy the other outcome.
    #[command(after_help = "Examples:
  pascal order sell EXAMPLE.ALICE --outcome yes --price 0.62 --size 10
  pascal order sell EXAMPLE.ALICE --outcome no --price 0.45 --size 5 --dry-run")]
    Sell(OutcomeParams),
    /// Place a limit bid or ask, optionally replacing an existing client order ID
    ///
    /// Prefer buy and sell for Yes and No. A bid buys the market's Yes contract and locks
    /// size times price; an ask sells it and, unless reduce-only, can open a No position
    /// that locks size times 1 minus price. Prices must be on the market's tick; market get
    /// returns tick_size_min and tick_sig_figs.
    Place(PlaceParams),
    /// Cancel one order by client ID or exchange ID
    Cancel(CancelParams),
    /// Cancel the owner's resting orders in one market, or in every market with --all-markets
    ///
    /// Cancels orders placed with any of the account's trading keys. Across all markets, the
    /// response has one result per market that had open orders, and meta.failed counts
    /// failures.
    CancelAll(CancelAllParams),
}

impl OrderCommand {
    pub fn owner(&self) -> Option<&Owner> {
        match self {
            Self::Buy(p) | Self::Sell(p) => p.owner.as_ref(),
            Self::Place(p) => p.owner.as_ref(),
            Self::Cancel(p) => p.owner.as_ref(),
            Self::CancelAll(p) => p.owner.as_ref(),
        }
    }

    pub fn owner_mut(&mut self) -> &mut Option<Owner> {
        match self {
            Self::Buy(p) | Self::Sell(p) => &mut p.owner,
            Self::Place(p) => &mut p.owner,
            Self::Cancel(p) => &mut p.owner,
            Self::CancelAll(p) => &mut p.owner,
        }
    }

    /// The client order ID of an order that places, which is assigned when missing.
    pub fn client_order_id_mut(&mut self) -> Option<&mut Option<OrderId>> {
        match self {
            Self::Buy(p) | Self::Sell(p) => Some(&mut p.client_order_id),
            Self::Place(p) => Some(&mut p.client_order_id),
            Self::Cancel(_) | Self::CancelAll(_) => None,
        }
    }

    pub fn write(&self) -> &WriteOptions {
        match self {
            Self::Buy(p) | Self::Sell(p) => &p.write,
            Self::Place(p) => &p.write,
            Self::Cancel(p) => &p.write,
            Self::CancelAll(p) => &p.write,
        }
    }

    pub fn write_mut(&mut self) -> &mut WriteOptions {
        match self {
            Self::Buy(p) | Self::Sell(p) => &mut p.write,
            Self::Place(p) => &mut p.write,
            Self::Cancel(p) => &mut p.write,
            Self::CancelAll(p) => &mut p.write,
        }
    }

    /// The place order a buy or sell is signed and sent as.
    pub fn exchange_order(&self) -> Option<PlaceParams> {
        match self {
            Self::Buy(p) => Some(p.exchange_order(false)),
            Self::Sell(p) => Some(p.exchange_order(true)),
            Self::Place(_) | Self::Cancel(_) | Self::CancelAll(_) => None,
        }
    }

    pub fn validate(&self) -> Result<(), CliError> {
        match self {
            Self::Buy(_) | Self::Sell(_) => {
                self.exchange_order().expect("outcome order").validate()
            }
            Self::Place(p) => p.validate(),
            Self::Cancel(p) => p.validate(),
            Self::CancelAll(p) => p.validate(),
        }
    }
}

#[derive(Debug, Subcommand, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum MarketCommand {
    /// List unresolved markets, ranked by 24-hour volume by default
    #[command(after_help = "Examples:
  pascal market list --limit 5
  pascal market list --sort symbol
  pascal market list -o json | jq '.data[] | {symbol, mark_price}'")]
    List(MarketListParams),
    /// Get one market by symbol, including resolved markets
    ///
    /// Includes tick_size_min and tick_sig_figs, which set the valid prices, taker_fee_rate,
    /// best_bid and best_ask, and a resolution once the market has settled.
    #[command(after_help = "Examples:
  pascal market get EXAMPLE.ALICE
  pascal market get EXAMPLE.ALICE -o json | jq '.data.resolution'")]
    Get(MarketGetParams),
    /// List every market in one event, including resolved markets
    #[command(after_help = "Examples:
  pascal market event NYCMAYOR_25NOV04
  pascal market event example -o json | jq '.data[] | {symbol, mark_price}'")]
    Event(MarketEventParams),
    /// Search market symbols, descriptions, topics, and tags
    #[command(after_help = "Examples:
  pascal market search election
  pascal market search nba --status live --order-by volume_all_time")]
    Search(MarketSearchParams),
    /// Get the order book for one market
    ///
    /// Bids and asks are [price, contracts] levels for the Yes contract. Buying No at price
    /// P trades against Yes bids at 1 minus P, so the best No price is 1 minus the best bid.
    Book(MarketGetParams),
    /// Get one page of public trades, newest first
    Trades(TradesParams),
    /// Get trade candles ending before a timestamp
    Candles(CandleParams),
    /// Get sparse mark-price OHLC candles for one market
    MarkPriceCandles(CandleParams),
    /// Get mark-price candle history for up to 20 markets in one request
    MarkPriceCandlesBatch(BatchCandlesParams),
    /// Get recent trades for up to 20 markets in one request
    TradesBatch(BatchTradesParams),
    /// List recently resolved markets, including final settlement prices
    Resolved(ResolvedMarketsParams),
}

#[derive(Debug, Subcommand, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum AccountCommand {
    /// Get collateral, open orders, positions, and pending transfers
    ///
    /// collateral_usd is free collateral. Positions have a signed size: positive holds Yes,
    /// negative holds No.
    Get(AccountParams),
    /// Get one page of fills, newest first
    Fills(FillsParams),
    /// Get one page of deposits, withdrawals, and rewards, newest first
    Transfers(TransfersParams),
    /// Get one page of closed positions, including full closes, flips, and settlements
    #[command(
        visible_alias = "closed-positions",
        after_help = "Examples:
  pascal account position-history --limit 20
  pascal account closed-positions --order-by realized_pnl --sort-order desc"
    )]
    #[serde(alias = "closed-positions")]
    PositionHistory(PositionHistoryParams),
    /// Get one page of historical position settlements
    Resolutions(ResolutionsParams),
    /// Get stored account value, PnL, and reward histories for all timeframes
    Pnl(PnlParams),
    /// Get markets contributing to trading PnL changes over a historical window
    PnlMovers(PnlMoversParams),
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
