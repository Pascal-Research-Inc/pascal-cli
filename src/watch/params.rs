//! Read-only subscriptions from the public Market Data WebSocket reference.

use std::num::NonZeroU64;

use clap::{Args, Subcommand};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::error::CliError;
use crate::params::{Interval, Owner, Symbol, require_owner};

#[derive(Debug, Default, Args, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct StreamOptions {
    /// Stop after this many snapshot/update messages; excludes connection events.
    #[arg(long)]
    pub count: Option<NonZeroU64>,
    /// Stop after this many seconds, including connection and reconnect time.
    #[arg(long)]
    pub duration: Option<NonZeroU64>,
    /// Exit on connection loss instead of reconnecting with a fresh subscription.
    #[arg(long)]
    #[serde(default)]
    pub no_reconnect: bool,
}

#[derive(Debug, Args, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MarketParams {
    /// Market symbol in EVENT.MARKET format, case-insensitive.
    pub symbol: Symbol,
    #[command(flatten)]
    #[serde(flatten)]
    pub stream: StreamOptions,
}

#[derive(Debug, Args, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CandleParams {
    /// Market symbol in EVENT.MARKET format, case-insensitive.
    pub symbol: Symbol,
    /// Candle aggregation interval.
    #[arg(long, value_enum, default_value = "1h")]
    #[serde(default)]
    pub interval: Interval,
    #[command(flatten)]
    #[serde(flatten)]
    pub stream: StreamOptions,
}

#[derive(Debug, Args, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AccountParams {
    /// Account owner; defaults to the configured account.
    #[arg(long)]
    pub owner: Option<Owner>,
    /// Omit orders from the snapshot and subsequent order updates.
    #[arg(long)]
    #[serde(default)]
    pub exclude_orders: bool,
    #[command(flatten)]
    #[serde(flatten)]
    pub stream: StreamOptions,
}

#[derive(Debug, Subcommand, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum WatchCommand {
    /// Stream a full book snapshot followed by changed levels; size zero removes a level
    Book(MarketParams),
    /// Stream public trades for one market
    Trades(MarketParams),
    /// Stream recent and new public trades across all markets
    AllTrades(StreamOptions),
    /// Stream the API's filtered feed of larger trades across all markets
    FilteredTrades(StreamOptions),
    /// Stream the current trade candle; updates replace the candle with the same opening time
    Candles(CandleParams),
    /// Stream the current mark-price candle
    MarkPriceCandles(CandleParams),
    /// Stream an account snapshot and changes, including orders, fills, positions, and transfers
    Account(AccountParams),
    /// Stream market listings and changes; the initial snapshot is empty
    Markets(StreamOptions),
}

impl WatchCommand {
    pub fn options(&self) -> &StreamOptions {
        match self {
            Self::Book(p) | Self::Trades(p) => &p.stream,
            Self::Candles(p) | Self::MarkPriceCandles(p) => &p.stream,
            Self::Account(p) => &p.stream,
            Self::AllTrades(p) | Self::FilteredTrades(p) | Self::Markets(p) => p,
        }
    }

    pub fn subscription(&self) -> Result<Value, CliError> {
        Ok(match self {
            Self::Book(p) => json!({"channel":"book", "symbol":p.symbol}),
            Self::Trades(p) => json!({"channel":"trades", "symbol":p.symbol}),
            Self::AllTrades(_) => json!({"channel":"all_trades"}),
            Self::FilteredTrades(_) => json!({"channel":"filtered_trades"}),
            Self::Candles(p) => {
                json!({"channel":"candles", "symbol":p.symbol, "interval":p.interval})
            }
            Self::MarkPriceCandles(p) => {
                json!({"channel":"mark_price_candles", "symbol":p.symbol, "interval":p.interval})
            }
            Self::Account(p) => {
                json!({"channel":"account", "owner":require_owner(p.owner.as_ref())?, "exclude_orders":p.exclude_orders})
            }
            Self::Markets(_) => json!({"channel":"market_update"}),
        })
    }
}
