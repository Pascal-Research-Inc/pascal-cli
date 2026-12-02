//! Validated operation parameters. CLI and JSON callers use the same types.

use std::fmt;
use std::num::NonZeroU32;
use std::str::FromStr;

use clap::{Args, ValueEnum};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::error::CliError;

pub fn require_owner(owner: Option<&Owner>) -> Result<&Owner, CliError> {
    owner.ok_or_else(|| CliError::usage("specify an owner or run `pascal auth configure`"))
}

#[derive(Debug, Args, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MarketListParams {
    /// Maximum number of markets to return, applied after sorting.
    #[arg(long, default_value_t = default_limit())]
    #[serde(default = "default_limit")]
    #[schemars(range(max = u32::MAX))]
    pub limit: NonZeroU32,

    /// Market ordering; volume counts contracts traded in the last 24 hours.
    #[arg(long, value_enum, default_value = "volume")]
    #[serde(default)]
    pub sort: MarketSort,
}

fn default_limit() -> NonZeroU32 {
    NonZeroU32::new(20).expect("positive limit")
}

#[derive(Debug, Default, Clone, Copy, ValueEnum, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum MarketSort {
    /// Most contracts traded in the last 24 hours first, then symbol ascending.
    #[default]
    Volume,
    /// Symbol ascending.
    Symbol,
}

#[derive(Debug, Args, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MarketGetParams {
    /// Market symbol in EVENT.MARKET format, case-insensitive.
    pub symbol: Symbol,
}

/// Doctor takes no inputs; it checks the loaded credentials.
#[derive(Debug, Args, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DoctorParams {}

#[derive(Debug, Args, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MarketEventParams {
    /// Event code, the part of a symbol before the dot, case-insensitive.
    pub event: EventCode,
}

#[derive(Debug, Args, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SchemaParams {
    /// Only describe commands starting with these words, such as `market list`.
    #[serde(default)]
    pub command: Vec<String>,
}

/// Case-insensitive ASCII market identifier, normalized to uppercase.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(try_from = "String", into = "String")]
#[schemars(extend(
    "pattern" = r"^[A-Za-z][A-Za-z0-9_]*\.[A-Za-z0-9][A-Za-z0-9_]*$",
    "maxLength" = 32
))]
pub struct Symbol(String);

impl Symbol {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl FromStr for Symbol {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        let symbol = value.to_ascii_uppercase();
        let valid = symbol.len() <= 32
            && symbol.split_once('.').is_some_and(|(event, market)| {
                event.starts_with(|c: char| c.is_ascii_uppercase())
                    && market.starts_with(|c: char| c.is_ascii_alphanumeric())
                    && event
                        .bytes()
                        .chain(market.bytes())
                        .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == b'_')
            });
        if !valid {
            return Err("expected EVENT.MARKET, at most 32 ASCII characters; use letters, digits, and underscores, with an event starting with a letter".into());
        }
        Ok(Self(symbol))
    }
}

impl TryFrom<String> for Symbol {
    type Error = String;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        value.parse()
    }
}

impl From<Symbol> for String {
    fn from(value: Symbol) -> Self {
        value.0
    }
}

impl fmt::Display for Symbol {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

// String parameters keep CLI parsing, JSON decoding, and wire encoding together.
macro_rules! text_param {
    ($(#[$meta:meta])* $name:ident, $parse:path) => {
        #[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
        $(#[$meta])*
        #[serde(try_from = "String", into = "String")]
        pub struct $name(String);
        impl $name {
            pub fn as_str(&self) -> &str { &self.0 }
        }
        impl FromStr for $name {
            type Err = String;
            fn from_str(value: &str) -> Result<Self, String> { $parse(value).map(Self) }
        }
        impl TryFrom<String> for $name {
            type Error = String;
            fn try_from(value: String) -> Result<Self, String> { value.parse() }
        }
        impl From<$name> for String { fn from(value: $name) -> Self { value.0 } }
        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result { f.write_str(&self.0) }
        }
    };
}

text_param!(
    #[schemars(extend("pattern" = "^[1-9A-HJ-NP-Za-km-z]{32,44}$"))]
    Owner,
    parse_owner
);
text_param!(
    #[schemars(extend("pattern" = "^[0-9]{1,20}$"))]
    Sequence,
    parse_sequence
);
text_param!(
    #[schemars(extend("minLength" = 1, "maxLength" = 32))]
    SearchText,
    parse_search
);
text_param!(
    #[schemars(extend("pattern" = "^[A-Za-z][A-Za-z0-9_]*$", "maxLength" = 32))]
    EventCode,
    parse_event
);

pub mod orders;

fn parse_owner(value: &str) -> Result<String, String> {
    match bs58::decode(value).onto(&mut [0u8; 32]) {
        Ok(32) => Ok(value.into()),
        _ => Err("owner must be a base58-encoded 32-byte Solana public key".into()),
    }
}

fn parse_sequence(value: &str) -> Result<String, String> {
    if value.len() <= 20
        && value.bytes().all(|c| c.is_ascii_digit())
        && value.parse::<u64>().is_ok()
    {
        Ok(value.into())
    } else {
        Err("sequence must be an unsigned 64-bit integer string".into())
    }
}

/// An event code is the part of a symbol before the dot, normalized to uppercase.
fn parse_event(value: &str) -> Result<String, String> {
    let event = value.to_ascii_uppercase();
    if event.len() <= 32
        && event.starts_with(|c: char| c.is_ascii_uppercase())
        && event
            .bytes()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == b'_')
    {
        Ok(event)
    } else {
        Err(
            "expected an event code such as NYCMAYOR_25NOV04: the part of a symbol before the dot"
                .into(),
        )
    }
}

fn parse_search(value: &str) -> Result<String, String> {
    let value = value.trim();
    if (1..=32).contains(&value.chars().count()) {
        Ok(value.into())
    } else {
        Err("search text must contain 1 to 32 characters after trimming".into())
    }
}

/// A positive API limit with the endpoint's upper bound.
#[derive(Debug, Clone, Copy, Deserialize, Serialize, JsonSchema)]
#[serde(try_from = "u32", into = "u32")]
#[schemars(extend("minimum" = 1, "maximum" = MAX))]
pub struct Limit<const MAX: u32>(u32);
impl<const MAX: u32> Default for Limit<MAX> {
    fn default() -> Self {
        assert!(MAX > 0, "positive limit bound");
        Self(20.min(MAX))
    }
}
impl<const MAX: u32> TryFrom<u32> for Limit<MAX> {
    type Error = String;
    fn try_from(value: u32) -> Result<Self, String> {
        if (1..=MAX).contains(&value) {
            Ok(Self(value))
        } else {
            Err(format!("limit must be between 1 and {MAX}"))
        }
    }
}
impl<const MAX: u32> From<Limit<MAX>> for u32 {
    fn from(value: Limit<MAX>) -> Self {
        value.0
    }
}
impl<const MAX: u32> FromStr for Limit<MAX> {
    type Err = String;
    fn from_str(value: &str) -> Result<Self, String> {
        value.parse::<u32>().map_err(|e| e.to_string())?.try_into()
    }
}
impl<const MAX: u32> fmt::Display for Limit<MAX> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

#[derive(Debug, Default, Clone, Copy, ValueEnum, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum MarketStatus {
    #[default]
    Live,
    Resolved,
    All,
}

#[derive(Debug, Default, Clone, Copy, ValueEnum, Deserialize, Serialize, JsonSchema)]
pub enum SearchOrder {
    #[default]
    #[value(name = "volume_24h")]
    #[serde(rename = "volume_24h")]
    Volume24h,
    #[value(name = "volume_all_time")]
    #[serde(rename = "volume_all_time")]
    VolumeAllTime,
}

#[derive(Debug, Args, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MarketSearchParams {
    /// Search symbols, descriptions, topics, and tags.
    pub query: SearchText,
    /// Search live markets (the default), resolved markets, or both.
    #[arg(long, value_enum, default_value = "live")]
    #[serde(default)]
    pub status: MarketStatus,
    /// Rank results by contracts traded in the last 24 hours or all time.
    #[arg(long, value_enum, default_value = "volume_24h")]
    #[serde(default)]
    pub order_by: SearchOrder,
    /// Maximum number of markets to return.
    #[arg(long, default_value_t = Limit::default())]
    #[serde(default)]
    pub limit: Limit<100>,
}

#[derive(Debug, Default, Clone, Copy, ValueEnum, Deserialize, Serialize, JsonSchema)]
pub enum Interval {
    #[serde(rename = "1m")]
    #[value(name = "1m")]
    M1,
    #[serde(rename = "5m")]
    #[value(name = "5m")]
    M5,
    #[serde(rename = "15m")]
    #[value(name = "15m")]
    M15,
    #[default]
    #[serde(rename = "1h")]
    #[value(name = "1h")]
    H1,
    #[serde(rename = "4h")]
    #[value(name = "4h")]
    H4,
    #[serde(rename = "12h")]
    #[value(name = "12h")]
    H12,
    #[serde(rename = "1d")]
    #[value(name = "1d")]
    D1,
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
    /// Exclusive end timestamp in Unix milliseconds; defaults to the current time.
    #[arg(long)]
    pub end_time_ms: Option<u64>,
    /// Inclusive range start; when supplied, the API uses this range instead of --limit.
    #[arg(long)]
    pub start_time_ms: Option<u64>,
    /// Maximum candles when no start is supplied.
    #[arg(long, default_value_t = Limit::default())]
    #[serde(default)]
    pub limit: Limit<500>,
}

#[derive(Debug, Args, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AccountParams {
    /// Account owner; defaults to the configured account.
    #[arg(long)]
    pub owner: Option<Owner>,
    /// Filter orders and positions to one market.
    #[arg(long)]
    pub symbol: Option<Symbol>,
    /// Return an empty orders array.
    #[arg(long)]
    #[serde(default)]
    pub exclude_orders: bool,
}

// The API's historical endpoints share the same pagination controls.
macro_rules! history_params {
    ($name:ident { $($fields:tt)* }) => {
        #[derive(Debug, Args, Deserialize, JsonSchema)]
        #[serde(deny_unknown_fields)]
        #[schemars(extend("not" = {"required": ["before_cursor", "at_or_before_seq"], "properties": {"before_cursor": {"type": "string"}, "at_or_before_seq": {"type": "string"}}}))]
        pub struct $name {
            $($fields)*
            /// Maximum number of items in this page.
            #[arg(long, default_value_t = Limit::default())]
            #[serde(default)]
            pub limit: Limit<500>,
            /// Opaque next_cursor from the preceding page.
            #[arg(long, conflicts_with = "at_or_before_seq")]
            pub before_cursor: Option<String>,
            /// Inclusive sequence boundary for the first page; use cursors afterward.
            #[arg(long, conflicts_with = "before_cursor")]
            pub at_or_before_seq: Option<Sequence>,
        }
        impl $name {
            pub fn pagination(&self) -> Result<Vec<(&str, String)>, crate::error::CliError> {
                if self.before_cursor.is_some() && self.at_or_before_seq.is_some() {
                    return Err(crate::error::CliError::usage("use either --before-cursor or --at-or-before-seq"));
                }
                let mut query = vec![("limit", self.limit.to_string())];
                if let Some(value) = &self.before_cursor { query.push(("before_cursor", value.clone())); }
                if let Some(value) = &self.at_or_before_seq { query.push(("at_or_before_seq", value.to_string())); }
                Ok(query)
            }
        }
    };
}

history_params!(TradesParams {
    /// Market symbol in EVENT.MARKET format, case-insensitive.
    pub symbol: Symbol,
});
history_params!(FillsParams {
    /// Account owner; defaults to the configured account.
    #[arg(long)] pub owner: Option<Owner>,
    /// Filter fills to one market.
    #[arg(long)] pub symbol: Option<Symbol>,
});
history_params!(TransfersParams {
    /// Account owner; defaults to the configured account.
    #[arg(long)] pub owner: Option<Owner>,
});

pub mod history;
