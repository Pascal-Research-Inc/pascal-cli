//! Validated operation parameters. CLI and JSON callers use the same types.

use std::fmt;
use std::num::NonZeroU32;
use std::str::FromStr;

use clap::{Args, ValueEnum};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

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
