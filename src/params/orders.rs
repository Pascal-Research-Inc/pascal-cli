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
use crate::cli::OrderCommand;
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
text_param!(
    #[schemars(extend("pattern" = r"^[0-9]{1,12}(\.[0-9]{1,6})?$"))]
    UsdAmount,
    parse_usd_amount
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

fn usd(micro: impl Into<u128>) -> String {
    let micro = micro.into();
    format!("{}.{:06}", micro / 1_000_000, micro % 1_000_000)
}

fn parse_usd_amount(value: &str) -> Result<String, String> {
    let (whole, fraction) = value.split_once('.').unwrap_or((value, ""));
    let digits = |text: &str| text.bytes().all(|c| c.is_ascii_digit());
    if whole.is_empty()
        || whole.len() > 12
        || fraction.len() > 6
        || (value.contains('.') && fraction.is_empty())
        || !digits(whole)
        || !digits(fraction)
    {
        return Err(
            "expected a USD amount with at most six decimal places, such as 50 or 12.5".into(),
        );
    }
    let micro = whole.parse::<u128>().expect("digits") * 1_000_000
        + format!("{fraction:0<6}").parse::<u128>().expect("digits");
    if micro == 0 {
        return Err("the amount must be greater than zero".into());
    }
    Ok(usd(micro))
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
impl UsdAmount {
    pub fn micro(&self) -> u128 {
        self.0.replace('.', "").parse().expect("six decimal amount")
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
#[derive(Debug, Default, Clone, Args)]
pub struct WriteOptions {
    /// Submit without an interactive confirmation; required when stdin is not a terminal.
    #[arg(long)]
    pub yes: bool,
    /// Preview locally without loading credentials, signing, or submitting.
    #[arg(long)]
    pub dry_run: bool,
    /// Reject an order that could lock more collateral than this many USD; reduce-only
    /// orders and cancels are exempt. Enforced by this CLI, not the exchange.
    #[arg(long, env = "PASCAL_CLI_MAX_ORDER_USD")]
    pub max_order_usd: Option<UsdAmount>,
}

#[derive(Debug, Clone, Args, Deserialize, Serialize, JsonSchema)]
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
    /// Collateral in millionths of a USD this order can lock if it fully fills:
    /// size times price for a bid, size times 1 minus price for an ask. Fees excluded.
    pub fn collateral_micro(&self) -> u128 {
        let price = self.price.micro_usd();
        let per_contract = match self.side {
            Side::Bid => price,
            Side::Ask => 1_000_000 - price,
        };
        u128::from(self.size.value()) * u128::from(per_contract)
    }

    /// The --max-order-usd check. Reduce-only orders can only shrink a position.
    pub fn check_limit(&self, limit: &UsdAmount) -> Result<(), CliError> {
        let collateral = self.collateral_micro();
        if self.reduce_only || collateral <= limit.micro() {
            return Ok(());
        }
        Err(CliError::new(
            Category::Validation,
            "MAX_ORDER_USD_EXCEEDED",
            format!(
                "this order could lock {} USD of collateral, above the --max-order-usd limit of {limit} USD",
                usd(collateral)
            ),
        ))
    }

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
#[derive(Debug, Clone, Args, Deserialize, Serialize, JsonSchema)]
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

#[derive(Debug, Clone, Args, Deserialize, Serialize, JsonSchema)]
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

/// The most markets one mass-cancel request accepts.
pub const MASS_CANCEL_LIMIT: usize = 10;

#[derive(Debug, Clone, Args, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[command(group(clap::ArgGroup::new("scope").required(true)))]
#[schemars(extend("oneOf" = [{"required":["symbol"],"properties":{"all_markets":{"const":false}}},{"required":["all_markets"],"properties":{"all_markets":{"const":true},"symbol":{"type":"null"}}}]))]
pub struct CancelAllParams {
    /// Cancel the owner's resting orders in this one market, across all trading keys.
    #[arg(group = "scope")]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub symbol: Option<Symbol>,
    /// Cancel resting orders in every market where the account has open orders.
    #[arg(long, group = "scope")]
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub all_markets: bool,
    /// Account owner; defaults to the configured owner and must match it.
    #[arg(long)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub owner: Option<Owner>,
    #[command(flatten)]
    #[serde(skip)]
    #[schemars(skip)]
    pub write: WriteOptions,
}

impl CancelAllParams {
    pub fn validate(&self) -> Result<(), CliError> {
        if self.symbol.is_some() == self.all_markets {
            return Err(CliError::usage(
                "use exactly one of SYMBOL or --all-markets",
            ));
        }
        Ok(())
    }

    /// The single-market cancel sent for one market of an --all-markets cancel.
    pub fn market(&self, symbol: Symbol) -> Self {
        Self {
            symbol: Some(symbol),
            all_markets: false,
            owner: self.owner.clone(),
            write: WriteOptions::default(),
        }
    }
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

/// The most orders or cancels one write request accepts.
pub const BATCH_LIMIT: usize = 50;

/// Orders sent in one request: all placements (buy, sell, and place) or all cancels.
/// Each item uses its command's JSON input, such as `{"buy": {...}}`.
#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
#[serde(try_from = "Vec<OrderCommand>", into = "Vec<OrderCommand>")]
#[schemars(extend("minItems" = 1, "maxItems" = BATCH_LIMIT))]
pub struct BatchOrders(Vec<OrderCommand>);

impl BatchOrders {
    pub fn iter(&self) -> std::slice::Iter<'_, OrderCommand> {
        self.0.iter()
    }

    pub fn iter_mut(&mut self) -> std::slice::IterMut<'_, OrderCommand> {
        self.0.iter_mut()
    }

    /// Whether this batch cancels orders rather than placing them.
    pub fn cancels(&self) -> bool {
        matches!(self.0.first(), Some(OrderCommand::Cancel(_)))
    }
}

impl TryFrom<Vec<OrderCommand>> for BatchOrders {
    type Error = String;

    fn try_from(orders: Vec<OrderCommand>) -> Result<Self, String> {
        if !(1..=BATCH_LIMIT).contains(&orders.len()) {
            return Err(format!("a batch holds 1 to {BATCH_LIMIT} orders"));
        }
        let cancels = orders
            .iter()
            .filter(|order| matches!(order, OrderCommand::Cancel(_)))
            .count();
        if orders
            .iter()
            .any(|order| matches!(order, OrderCommand::CancelAll(_)))
        {
            return Err("cancel-all cannot be batched; use order cancel-all".into());
        }
        if cancels != 0 && cancels != orders.len() {
            return Err("a batch holds only placements (buy, sell, place) or only cancels".into());
        }
        let mut ids = std::collections::HashSet::new();
        for (index, order) in orders.iter().enumerate() {
            order
                .validate()
                .map_err(|error| format!("item {}: {}", index + 1, error.message))?;
            let id = match order {
                OrderCommand::Buy(p) | OrderCommand::Sell(p) => p.client_order_id.as_ref(),
                OrderCommand::Place(p) => p.client_order_id.as_ref(),
                OrderCommand::Cancel(_) | OrderCommand::CancelAll(_) => None,
            };
            if let Some(id) = id
                && !ids.insert(id.as_str())
            {
                return Err(format!(
                    "item {}: client order ID {id} is already used in this batch",
                    index + 1
                ));
            }
        }
        Ok(Self(orders))
    }
}

impl From<BatchOrders> for Vec<OrderCommand> {
    fn from(orders: BatchOrders) -> Self {
        orders.0
    }
}

/// Read a batch from a JSON file, or from stdin when the path is `-`.
fn read_batch(path: &str) -> Result<BatchOrders, String> {
    let bytes = if path == "-" {
        let mut bytes = Vec::new();
        std::io::Read::read_to_end(&mut std::io::stdin(), &mut bytes).map(|_| bytes)
    } else {
        std::fs::read(path)
    }
    .map_err(|error| format!("cannot read it: {error}"))?;
    serde_json::from_slice(&bytes).map_err(|error| error.to_string())
}

/// Several orders or cancels sent in one request.
#[derive(Debug, Args, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BatchParams {
    /// Up to 50 orders, each shaped like its command's JSON input, such as {"buy": {...}}:
    /// all buy, sell, and place items, or all cancel items. The CLI reads a JSON array
    /// from FILE, or from stdin with -.
    #[arg(long = "file", value_name = "FILE", value_parser = read_batch)]
    pub orders: BatchOrders,
    #[command(flatten)]
    #[serde(skip)]
    #[schemars(skip)]
    pub write: WriteOptions,
}
