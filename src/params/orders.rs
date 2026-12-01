//! Validated trading inputs shared by CLI, MCP, and discovery.

use std::{
    fmt,
    str::FromStr,
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

use clap::{Args, ValueEnum};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::{Owner, Symbol};
use crate::error::{Category, CliError};

text_param!(
    #[schemars(extend("pattern" = "^[0-9]{1,20}$"))]
    OrderId,
    parse_id
);
text_param!(
    #[schemars(extend("pattern" = "^[0-9]*[1-9][0-9]*$", "maxLength" = 20))]
    Contracts,
    parse_contracts
);
text_param!(
    #[schemars(extend("pattern" = r"^(0(\.[0-9]{1,6})?|1(\.0{1,6})?)$"))]
    Price,
    parse_price
);

fn parse_id(value: &str) -> Result<String, String> {
    if value.len() <= 20
        && value.bytes().all(|c| c.is_ascii_digit())
        && let Ok(id) = value.parse::<u64>()
    {
        return Ok(id.to_string());
    }
    Err("expected an unsigned 64-bit integer string".into())
}

fn parse_contracts(value: &str) -> Result<String, String> {
    let value = parse_id(value)?;
    if value == "0" {
        return Err("size must be at least one contract".into());
    }
    Ok(value)
}

fn parse_price(value: &str) -> Result<String, String> {
    let (whole, fraction) = value.split_once('.').unwrap_or((value, ""));
    if !matches!(whole, "0" | "1")
        || fraction.len() > 6
        || (value.contains('.') && fraction.is_empty())
        || !fraction.bytes().all(|c| c.is_ascii_digit())
    {
        return Err("price must be 0 to 1 USD with at most six decimal places".into());
    }
    let micro = whole.parse::<u64>().expect("price whole") * 1_000_000
        + format!("{fraction:0<6}")
            .parse::<u64>()
            .expect("price fraction");
    if micro > 1_000_000 {
        return Err("price cannot exceed 1 USD".into());
    }
    Ok(usd(micro))
}

fn usd(micro: u64) -> String {
    format!("{}.{:06}", micro / 1_000_000, micro % 1_000_000)
}

impl OrderId {
    pub fn value(&self) -> u64 {
        self.0.parse().expect("validated order id")
    }

    /// A new client order ID: the current Unix time in microseconds. IDs from one
    /// process always increase, so rapid or batched orders never share one.
    pub fn generate() -> Result<Self, CliError> {
        static LAST: AtomicU64 = AtomicU64::new(0);
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .ok()
            .and_then(|elapsed| u64::try_from(elapsed.as_micros()).ok())
            .ok_or_else(|| CliError::new(Category::Internal, "CLOCK", "invalid system clock"))?;
        let next = |last: u64| now.max(last + 1);
        let last = LAST
            .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |last| {
                Some(next(last))
            })
            .expect("update always succeeds");
        Ok(Self(next(last).to_string()))
    }
}
impl Contracts {
    pub fn value(&self) -> u64 {
        self.0.parse().expect("validated contracts")
    }
}
impl Price {
    pub fn micro_usd(&self) -> u64 {
        self.0.replace('.', "").parse().expect("six decimal price")
    }

    /// The price of the opposite outcome: 1 USD minus this price.
    pub fn complement(&self) -> Self {
        Self(usd(1_000_000 - self.micro_usd()))
    }
}

#[derive(Debug, Clone, Copy, ValueEnum, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Side {
    Bid,
    Ask,
}

#[derive(
    Debug, Default, Clone, Copy, PartialEq, Eq, ValueEnum, Deserialize, Serialize, JsonSchema,
)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum TimeInForce {
    #[default]
    Gtc,
    Gtt,
    Ioc,
}

/// A market's two outcomes. Yes is the long contract, which receives the settlement
/// price; No is the short contract, which receives 1 USD minus it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    Yes,
    No,
}

/// Command-line controls for order writes. They are not JSON inputs: MCP clients
/// confirm each write with `acknowledged` instead.
#[derive(Debug, Default, Args)]
pub struct WriteOptions {
    /// Submit without an interactive confirmation; required when stdin is not a terminal.
    #[arg(long)]
    pub yes: bool,
    /// Preview locally without loading credentials, signing, or submitting.
    #[arg(long)]
    pub dry_run: bool,
}

#[derive(Debug, Args, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PlaceParams {
    /// Market to trade.
    pub symbol: Symbol,
    /// Account owner; defaults to the configured owner and must match it.
    #[arg(long)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub owner: Option<Owner>,
    /// Order side: bid buys, ask sells.
    #[arg(long, value_enum)]
    pub side: Side,
    /// Limit price in USD, with up to six decimal places.
    #[arg(long)]
    pub price: Price,
    /// Whole contracts; at least one.
    #[arg(long)]
    pub size: Contracts,
    /// Identifier unique across the owner's open orders, below u64::MAX; defaults to
    /// the current Unix time in microseconds.
    #[arg(long)]
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(extend("not" = {"const":"18446744073709551615"}))]
    pub client_order_id: Option<OrderId>,
    /// Existing client order ID to replace atomically.
    #[arg(long)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub replace_client_order_id: Option<OrderId>,
    /// Time in force: gtc, gtt, or ioc.
    #[arg(long, value_enum, default_value = "gtc")]
    #[serde(default)]
    pub tif: TimeInForce,
    /// Expiration in Unix milliseconds; required only for gtt.
    #[arg(long)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expires_ts_ms: Option<OrderId>,
    /// Only provide liquidity; incompatible with ioc.
    #[arg(long)]
    #[serde(default)]
    pub post_only: bool,
    /// Only reduce existing exposure.
    #[arg(long)]
    #[serde(default)]
    pub reduce_only: bool,
    /// Place even if the replaced order is missing.
    #[arg(
        long,
        requires = "replace_client_order_id",
        conflicts_with = "replace_with_open_size"
    )]
    #[serde(default)]
    pub allow_missing_replace: bool,
    /// Use the replaced order's remaining size when the request is applied.
    #[arg(
        long,
        requires = "replace_client_order_id",
        conflicts_with = "allow_missing_replace"
    )]
    #[serde(default)]
    pub replace_with_open_size: bool,
    #[command(flatten)]
    #[serde(skip)]
    #[schemars(skip)]
    pub write: WriteOptions,
}

impl PlaceParams {
    pub fn validate(&self) -> Result<(), CliError> {
        if [&self.client_order_id, &self.replace_client_order_id]
            .into_iter()
            .flatten()
            .any(|id| id.value() == u64::MAX)
        {
            return Err(CliError::usage(
                "client order IDs must be less than u64::MAX",
            ));
        }
        if (self.tif == TimeInForce::Gtt) != self.expires_ts_ms.is_some() {
            return Err(CliError::usage(
                "--expires-ts-ms is required only with --tif gtt",
            ));
        }
        if self.post_only && self.tif == TimeInForce::Ioc {
            return Err(CliError::usage("post-only orders cannot use ioc"));
        }
        if (self.allow_missing_replace || self.replace_with_open_size)
            && self.replace_client_order_id.is_none()
            || self.allow_missing_replace && self.replace_with_open_size
        {
            return Err(CliError::usage(
                "replacement flags require an existing client order ID and are mutually exclusive",
            ));
        }
        Ok(())
    }
}

/// A Yes or No order, priced and sized in that outcome's contracts.
#[derive(Debug, Args, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct OutcomeParams {
    /// Market to trade.
    pub symbol: Symbol,
    /// Account owner; defaults to the configured owner and must match it.
    #[arg(long)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub owner: Option<Owner>,
    /// Outcome to trade: yes is the long contract, no is the short contract.
    #[arg(long, value_enum)]
    pub outcome: Outcome,
    /// Limit price of the chosen outcome in USD, with up to six decimal places.
    #[arg(long)]
    pub price: Price,
    /// Whole contracts; at least one.
    #[arg(long)]
    pub size: Contracts,
    /// Identifier unique across the owner's open orders, below u64::MAX; defaults to
    /// the current Unix time in microseconds.
    #[arg(long)]
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(extend("not" = {"const":"18446744073709551615"}))]
    pub client_order_id: Option<OrderId>,
    /// Time in force: gtc, gtt, or ioc.
    #[arg(long, value_enum, default_value = "gtc")]
    #[serde(default)]
    pub tif: TimeInForce,
    /// Expiration in Unix milliseconds; required only for gtt.
    #[arg(long)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expires_ts_ms: Option<OrderId>,
    /// Only provide liquidity; incompatible with ioc.
    #[arg(long)]
    #[serde(default)]
    pub post_only: bool,
    #[command(flatten)]
    #[serde(skip)]
    #[schemars(skip)]
    pub write: WriteOptions,
}

impl OutcomeParams {
    /// The exchange order for this outcome, using the documented mapping: buying Yes
    /// bids at the price, buying No asks at 1 minus it, and sells reverse the side
    /// and only reduce the position.
    pub fn exchange_order(&self, sell: bool) -> PlaceParams {
        let (side, price) = match (self.outcome, sell) {
            (Outcome::Yes, false) => (Side::Bid, self.price.clone()),
            (Outcome::Yes, true) => (Side::Ask, self.price.clone()),
            (Outcome::No, false) => (Side::Ask, self.price.complement()),
            (Outcome::No, true) => (Side::Bid, self.price.complement()),
        };
        PlaceParams {
            symbol: self.symbol.clone(),
            owner: self.owner.clone(),
            side,
            price,
            size: self.size.clone(),
            client_order_id: self.client_order_id.clone(),
            replace_client_order_id: None,
            tif: self.tif,
            expires_ts_ms: self.expires_ts_ms.clone(),
            post_only: self.post_only,
            reduce_only: sell,
            allow_missing_replace: false,
            replace_with_open_size: false,
            write: WriteOptions::default(),
        }
    }
}

#[derive(Debug, Args, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(extend("oneOf" = [{"required":["client_order_id"],"properties":{"client_order_id":{"type":"string"},"order_id":{"type":"null"}}},{"required":["order_id"],"properties":{"order_id":{"type":"string"},"client_order_id":{"type":"null"}}}]))]
pub struct CancelParams {
    /// Account owner; defaults to the configured owner and must match it.
    #[arg(long)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub owner: Option<Owner>,
    /// Client-assigned order ID; use exactly one ID option.
    #[arg(
        long,
        required_unless_present = "order_id",
        conflicts_with = "order_id"
    )]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub client_order_id: Option<OrderId>,
    /// Exchange-assigned order ID; use exactly one ID option.
    #[arg(
        long,
        required_unless_present = "client_order_id",
        conflicts_with = "client_order_id"
    )]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub order_id: Option<OrderId>,
    #[command(flatten)]
    #[serde(skip)]
    #[schemars(skip)]
    pub write: WriteOptions,
}

impl CancelParams {
    pub fn validate(&self) -> Result<(), CliError> {
        if self.client_order_id.is_some() == self.order_id.is_some() {
            return Err(CliError::usage(
                "use exactly one of --client-order-id or --order-id",
            ));
        }
        Ok(())
    }
}

#[derive(Debug, Args, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CancelAllParams {
    /// Cancel the owner's resting orders in this one market, across all trading keys.
    pub symbol: Symbol,
    /// Account owner; defaults to the configured owner and must match it.
    #[arg(long)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub owner: Option<Owner>,
    #[command(flatten)]
    #[serde(skip)]
    #[schemars(skip)]
    pub write: WriteOptions,
}

/// Open orders for one account, optionally in one market.
#[derive(Debug, Args, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct OrderListParams {
    /// Account owner; defaults to the configured account.
    #[arg(long)]
    pub owner: Option<Owner>,
    /// Only list orders in this market.
    #[arg(long)]
    pub symbol: Option<Symbol>,
}

/// Look up one order by client or exchange ID.
#[derive(Debug, Args, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(extend("oneOf" = [{"required":["client_order_id"],"properties":{"client_order_id":{"type":"string"},"order_id":{"type":"null"}}},{"required":["order_id"],"properties":{"order_id":{"type":"string"},"client_order_id":{"type":"null"}}}]))]
pub struct OrderStatusParams {
    /// Account owner; defaults to the configured account.
    #[arg(long)]
    pub owner: Option<Owner>,
    /// Client-assigned order ID; use exactly one ID option.
    #[arg(
        long,
        required_unless_present = "order_id",
        conflicts_with = "order_id"
    )]
    pub client_order_id: Option<OrderId>,
    /// Exchange-assigned order ID; use exactly one ID option.
    #[arg(
        long,
        required_unless_present = "client_order_id",
        conflicts_with = "client_order_id"
    )]
    pub order_id: Option<OrderId>,
    /// The order's market; narrows both reads, so recent fills are not crowded out.
    #[arg(long)]
    pub symbol: Option<Symbol>,
}

impl OrderStatusParams {
    pub fn validate(&self) -> Result<(), CliError> {
        if self.client_order_id.is_some() == self.order_id.is_some() {
            return Err(CliError::usage(
                "use exactly one of --client-order-id or --order-id",
            ));
        }
        Ok(())
    }
}
