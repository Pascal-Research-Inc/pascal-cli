//! Inputs for documented historical reads. Defaults keep CLI requests bounded.

use std::{fmt, str::FromStr};

use clap::{Args, ValueEnum};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::{Interval, Limit, Owner, Sequence, Symbol};

/// A nonempty, bounded list. CLI uses comma-separated symbols; JSON uses an array.
#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
#[serde(try_from = "Vec<Symbol>", into = "Vec<Symbol>")]
#[schemars(extend("minItems" = 1, "maxItems" = MAX))]
pub struct Symbols<const MAX: usize>(Vec<Symbol>);

impl<const MAX: usize> TryFrom<Vec<Symbol>> for Symbols<MAX> {
    type Error = String;
    fn try_from(symbols: Vec<Symbol>) -> Result<Self, String> {
        if (1..=MAX).contains(&symbols.len()) {
            Ok(Self(symbols))
        } else {
            Err(format!("provide 1 to {MAX} market symbols"))
        }
    }
}
impl<const MAX: usize> From<Symbols<MAX>> for Vec<Symbol> {
    fn from(symbols: Symbols<MAX>) -> Self {
        symbols.0
    }
}
impl<const MAX: usize> FromStr for Symbols<MAX> {
    type Err = String;
    fn from_str(text: &str) -> Result<Self, String> {
        text.split(',')
            .map(str::parse)
            .collect::<Result<Vec<_>, _>>()?
            .try_into()
    }
}
impl<const MAX: usize> fmt::Display for Symbols<MAX> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(
            &self
                .0
                .iter()
                .map(Symbol::as_str)
                .collect::<Vec<_>>()
                .join(","),
        )
    }
}

pub(crate) fn value_name(value: impl ValueEnum) -> String {
    value
        .to_possible_value()
        .expect("named enum value")
        .get_name()
        .into()
}

/// One window of the account history; the API always returns all four.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum, Deserialize, Serialize, JsonSchema)]
#[value(rename_all = "snake_case")]
#[serde(rename_all = "snake_case")]
pub enum Timeframe {
    Day,
    Week,
    Month,
    AllTime,
}

#[derive(Debug, Args, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PnlParams {
    /// Account owner; defaults to the configured account.
    #[arg(long)]
    pub owner: Option<Owner>,
    /// Return only this window: day, week, month, or all_time. Omit for all four.
    #[arg(long, value_enum)]
    pub timeframe: Option<Timeframe>,
}

history_params!(ResolutionsParams {
    /// Account owner; defaults to the configured account.
    #[arg(long)]
    pub owner: Option<Owner>,
});

#[derive(Debug, Default, Clone, Copy, ValueEnum, Deserialize, Serialize, JsonSchema)]
#[value(rename_all = "snake_case")]
#[serde(rename_all = "snake_case")]
pub enum PositionOrder {
    #[default]
    CloseTime,
    RealizedPnl,
}

#[derive(Debug, Default, Clone, Copy, ValueEnum, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SortOrder {
    Asc,
    #[default]
    Desc,
}

#[derive(Debug, Args, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PositionHistoryParams {
    /// Account owner; defaults to the configured account.
    #[arg(long)]
    pub owner: Option<Owner>,
    /// Filter up to 100 markets, comma-separated.
    #[arg(long)]
    pub symbols: Option<Symbols<100>>,
    /// Sort field; keep it, the direction, and symbols unchanged when continuing with a cursor.
    #[arg(long, value_enum, default_value = "close_time")]
    #[serde(default)]
    pub order_by: PositionOrder,
    /// Sort direction.
    #[arg(long, value_enum, default_value = "desc")]
    #[serde(default)]
    pub sort_order: SortOrder,
    /// Opaque next_cursor from the preceding page.
    #[arg(long)]
    pub before_cursor: Option<String>,
    /// Maximum number of closed positions in this page.
    #[arg(long, default_value_t = Limit::default())]
    #[serde(default)]
    pub limit: Limit<1000>,
}

#[derive(Debug, Clone, Copy, ValueEnum, Deserialize, Serialize, JsonSchema)]
pub enum PnlWindow {
    #[serde(rename = "7d")]
    #[value(name = "7d")]
    D7,
    #[serde(rename = "24h")]
    #[value(name = "24h")]
    H24,
    #[serde(rename = "12h")]
    #[value(name = "12h")]
    H12,
    #[serde(rename = "6h")]
    #[value(name = "6h")]
    H6,
}

#[derive(Debug, Default, Clone, Copy, ValueEnum, Deserialize, Serialize, JsonSchema)]
#[value(rename_all = "snake_case")]
#[serde(rename_all = "snake_case")]
pub enum MoversOrder {
    #[default]
    AbsPnlChange,
    PnlChange,
}

fn default_movers_limit() -> Limit<100> {
    5.try_into().expect("positive limit")
}

#[derive(Debug, Args, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PnlMoversParams {
    /// Account owner; defaults to the configured account.
    #[arg(long)]
    pub owner: Option<Owner>,
    /// Historical comparison window; the actual start is returned as start_ms.
    #[arg(long, value_enum)]
    pub window: PnlWindow,
    /// Filter up to 100 markets, comma-separated.
    #[arg(long)]
    pub symbols: Option<Symbols<100>>,
    /// Rank markets by the size of their PnL change, or by its signed value.
    #[arg(long, value_enum, default_value = "abs_pnl_change")]
    #[serde(default)]
    pub order_by: MoversOrder,
    /// Sort direction.
    #[arg(long, value_enum, default_value = "desc")]
    #[serde(default)]
    pub sort_order: SortOrder,
    /// Maximum number of markets to return.
    #[arg(long, default_value_t = default_movers_limit())]
    #[serde(default = "default_movers_limit")]
    pub limit: Limit<100>,
}

#[derive(Debug, Default, Clone, Copy, ValueEnum, Deserialize, Serialize, JsonSchema)]
pub enum ResolvedLookback {
    #[serde(rename = "4h")]
    #[value(name = "4h")]
    H4,
    #[default]
    #[serde(rename = "24h")]
    #[value(name = "24h")]
    H24,
    #[serde(rename = "3d")]
    #[value(name = "3d")]
    D3,
}

#[derive(Debug, Default, Clone, Copy, ValueEnum, Deserialize, Serialize, JsonSchema)]
#[value(rename_all = "snake_case")]
#[serde(rename_all = "snake_case")]
pub enum ResolvedOrder {
    #[default]
    ResolutionTime,
    #[serde(rename = "volume_24h")]
    #[value(name = "volume_24h")]
    Volume24h,
    VolumeAllTime,
}

#[derive(Debug, Default, Clone, Copy, ValueEnum, Deserialize, Serialize, JsonSchema)]
#[serde(try_from = "u32", into = "u32")]
#[schemars(extend("enum" = [50,100,200]))]
pub enum ResolvedLimit {
    #[default]
    #[value(name = "50")]
    Fifty = 50,
    #[value(name = "100")]
    Hundred = 100,
    #[value(name = "200")]
    TwoHundred = 200,
}
impl TryFrom<u32> for ResolvedLimit {
    type Error = String;
    fn try_from(value: u32) -> Result<Self, String> {
        match value {
            50 => Ok(Self::Fifty),
            100 => Ok(Self::Hundred),
            200 => Ok(Self::TwoHundred),
            _ => Err("limit must be 50, 100, or 200".into()),
        }
    }
}
impl From<ResolvedLimit> for u32 {
    fn from(value: ResolvedLimit) -> Self {
        value as u32
    }
}

#[derive(Debug, Args, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ResolvedMarketsParams {
    /// How far back to look for resolved markets.
    #[arg(long, value_enum, default_value = "24h")]
    #[serde(default)]
    pub lookback: ResolvedLookback,
    /// Order by resolution time or by contracts traded.
    #[arg(long, value_enum, default_value = "resolution_time")]
    #[serde(default)]
    pub order_by: ResolvedOrder,
    /// Maximum number of markets to return: 50, 100, or 200.
    #[arg(long, value_enum, default_value = "50")]
    #[serde(default)]
    pub limit: ResolvedLimit,
}

#[derive(Debug, Args, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BatchTradesParams {
    /// Up to 20 comma-separated market symbols.
    #[arg(long)]
    pub symbols: Symbols<20>,
    /// Recent trades per symbol, newest first.
    #[arg(long, default_value_t = Limit::default())]
    #[serde(default)]
    pub limit: Limit<50>,
}

#[derive(Debug, Args, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BatchCandlesParams {
    /// Up to 20 comma-separated market symbols.
    #[arg(long)]
    pub symbols: Symbols<20>,
    /// Candle aggregation interval.
    #[arg(long, value_enum, default_value = "1h")]
    #[serde(default)]
    pub interval: Interval,
    /// Exclusive end in Unix milliseconds; defaults to now.
    #[arg(long)]
    pub end_time_ms: Option<u64>,
    /// Inclusive start; the API caps explicit ranges at 200 candles per symbol.
    #[arg(long)]
    pub start_time_ms: Option<u64>,
    /// Candles per symbol when no start is supplied.
    #[arg(long, default_value_t = Limit::default())]
    #[serde(default)]
    pub limit: Limit<200>,
}
