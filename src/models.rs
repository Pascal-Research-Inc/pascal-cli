//! Public API response views. Raw JSON retains fields beyond these views.

use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Map, Value};

/// A market as returned by Pascal's API. Prices, rates, and USD amounts are decimal
/// strings with 6 decimal places; contract counts and timestamps are integer strings.
/// Output passes the API's JSON through, including fields not modeled here.
#[derive(Deserialize, JsonSchema)]
#[schemars(extend("x-pascal-schema-coverage" = "partial"))]
pub struct Market {
    /// Unique symbol in EVENT.MARKET format.
    pub symbol: String,
    /// Base fee rate paid by takers.
    pub taker_fee_rate: String,
    /// Share of the taker fee rebated to makers.
    pub maker_rebate_share: String,
    /// Minimum price tick.
    pub tick_size_min: String,
    /// Significant figures used to compute the tick size at a given price.
    pub tick_sig_figs: u8,
    pub display_attributes: DisplayAttributes,
    /// Listing time in Unix milliseconds.
    pub listing_ts_ms: Option<String>,
    /// URL of the market's resolution rules.
    pub rules_url: Option<String>,
    pub stats: Option<Stats>,
    /// Median of the best bid, best ask, and last trade, where available.
    pub mark_price: Option<String>,
    /// Highest bid price; missing when the book has no bids.
    pub best_bid: Option<String>,
    /// Lowest ask price; missing when the book has no asks.
    pub best_ask: Option<String>,
    /// Deprecated legacy open interest; use long_interest or short_interest.
    pub open_interest: Option<String>,
    /// Contracts held by long positions.
    pub long_interest: Option<String>,
    /// Contracts held by short positions.
    pub short_interest: Option<String>,
    /// Final resolution; present once the market has resolved.
    pub resolution: Option<Resolution>,
}

/// Display metadata for the market and its event.
#[derive(Deserialize, JsonSchema)]
#[schemars(extend("x-pascal-schema-coverage" = "partial"))]
pub struct DisplayAttributes {
    /// Description of the event, such as `2025 NYC Mayoral Election`.
    pub event_description: String,
    /// Short label for this market within its event, such as `Mamdani`.
    pub market_description: String,
    /// Tags for filtering and discovery.
    pub tags: Vec<String>,
    /// Expected resolution time in Unix milliseconds; indicative only.
    pub expected_resolution_time_ms: String,
    /// Short label when displaying the opposite outcome.
    pub reverse_description: Option<String>,
    /// Long and short contract labels; nested shape is not yet modeled.
    pub outcome_labels: Option<Map<String, Value>>,
    /// Theme-specific display colors; nested shape is not yet modeled.
    pub colors: Option<Map<String, Value>>,
    /// Higher-level topic; nested shape is not yet modeled.
    pub topic: Option<Map<String, Value>>,
    /// Game page metadata; nested shape is not yet modeled.
    pub game_page: Option<Map<String, Value>>,
    /// Market semantics; variants are passed through without interpretation.
    pub market_type: Option<Map<String, Value>>,
    /// Expected event start, in Unix milliseconds.
    pub expected_event_start_time_ms: Option<String>,
    /// Default UI sort order; unknown future values are preserved.
    pub sort_order: Option<String>,
    /// Scalar-market metadata; nested shape is not yet modeled.
    pub scalar: Option<Map<String, Value>>,
    /// Deprecated alias of scalar-market metadata.
    pub range: Option<Map<String, Value>>,
    /// Resolution reference; nested shape is not yet modeled.
    pub reference: Option<Map<String, Value>>,
    /// Whether resolution waits for the expected time.
    pub resolves_at_expected_time: Option<bool>,
}

/// Trading statistics.
#[derive(Deserialize, JsonSchema)]
pub struct Stats {
    /// Rolling 24-hour window.
    pub last_24h: StatsWindow,
    /// All trading history.
    pub all_time: StatsWindow,
}

/// Statistics for one window. Volumes count contracts; notionals are USD.
#[derive(Deserialize, JsonSchema)]
pub struct StatsWindow {
    /// Mark price at the start of the window.
    pub mark_price_start: Option<String>,
    /// Contracts bought by takers.
    pub taker_buy_volume: String,
    /// Contracts sold by takers.
    pub taker_sell_volume: String,
    /// USD value of contracts bought by takers.
    pub taker_buy_volume_notional: String,
    /// USD value of contracts sold by takers.
    pub taker_sell_volume_notional: String,
    /// Number of taker buy trades.
    pub taker_buy_trade_count: String,
    /// Number of taker sell trades.
    pub taker_sell_trade_count: String,
    /// Exclusive end of the window in Unix milliseconds.
    pub window_end_ts_ms_exclusive: String,
}

/// Final resolution of a market.
#[derive(Deserialize, JsonSchema)]
pub struct Resolution {
    /// Final settlement price per contract in USD.
    pub price: String,
    /// Exchange sequence number when the market resolved.
    pub seq: String,
    /// Resolution time in Unix milliseconds.
    pub market_resolution_ts_ms: String,
}

impl Market {
    /// Contracts traded in the last 24 hours. Each trade has one taker, so it counts once.
    pub fn volume_24h(&self) -> Option<u128> {
        let window = &self.stats.as_ref()?.last_24h;
        let buy: u64 = window.taker_buy_volume.parse().ok()?;
        let sell: u64 = window.taker_sell_volume.parse().ok()?;
        Some(u128::from(buy) + u128::from(sell))
    }
}
