//! Historical response types from https://docs.pascal.trade/llms/api.txt.

use schemars::JsonSchema;
use serde::Deserialize;

use super::Trade;

/// Unpaginated results grouped under items.
#[derive(Deserialize, JsonSchema)]
pub struct Items<T> {
    /// All results returned by the endpoint.
    pub items: Vec<T>,
}

/// Mark-price candle history for one requested symbol; unknown symbols are omitted.
#[derive(Deserialize, JsonSchema)]
pub struct BatchMarkPriceCandles {
    /// Requested market symbol.
    pub symbol: String,
    /// Sparse OHLC candles, newest first.
    pub candles: Vec<MarkPriceCandle>,
}

/// Recent public trades for one requested symbol; unknown symbols are omitted.
#[derive(Deserialize, JsonSchema)]
pub struct BatchTrades {
    /// Requested market symbol.
    pub symbol: String,
    /// Trades, newest first.
    pub trades: Vec<Trade>,
}

/// One stored history point: [Unix milliseconds, decimal USD value], both strings.
pub type TimeseriesPoint = [String; 2];

/// Stored account history for one chart window; no live point is appended.
#[derive(Deserialize, JsonSchema)]
pub struct AccountHistoryTimeseries {
    /// day, week, month, or all_time; output values remain open strings.
    pub timeframe: String,
    /// Account-value, PnL, and reward histories for this window.
    pub data: AccountHistoryTimeseriesData,
}

/// Historical USD series. PnL and rewards are cumulative since account inception.
#[derive(Deserialize, JsonSchema)]
pub struct AccountHistoryTimeseriesData {
    /// Free collateral plus marked positions, including net deposits and all rewards.
    pub account_value_history: Vec<TimeseriesPoint>,
    /// Account value minus net deposits, including trading PnL and rewards.
    pub total_pnl_history: Vec<TimeseriesPoint>,
    /// Realized and unrealized trading PnL after venue and builder fees, including rebates.
    pub trading_pnl_history: Vec<TimeseriesPoint>,
    /// Cumulative referral fee share received, excluding VIP user rewards.
    pub referral_rewards_received_history: Vec<TimeseriesPoint>,
    /// Cumulative builder fees received, excluding fees paid as a trader.
    pub builder_fees_received_history: Vec<TimeseriesPoint>,
    /// Cumulative campaign and VIP user rewards, excluding referral and builder income.
    pub user_rewards_received_history: Vec<TimeseriesPoint>,
}

/// Markets contributing to an account's net trading PnL change, including closed positions.
#[derive(Deserialize, JsonSchema)]
pub struct PnlMovers {
    /// Account owner's public key.
    pub owner: String,
    /// Requested window: 7d, 24h, 12h, or 6h.
    pub window: String,
    /// Actual historical start in Unix milliseconds, aligned to a closed 30-minute boundary.
    pub start_ms: String,
    /// Live exchange time in Unix milliseconds.
    pub as_of_ms: String,
    /// Markets with nonzero PnL change before applying the limit.
    pub total_markets: String,
    /// Trading PnL change across all requested markets before applying the limit, in USD.
    pub total_pnl_change_usd: String,
    /// Contributions in the requested order, with ties broken by market ID.
    pub entries: Vec<PnlContribution>,
}

/// One market's signed contribution to trading PnL, net of venue and builder fees.
#[derive(Deserialize, JsonSchema)]
pub struct PnlContribution {
    /// Exchange market identifier, encoded as an integer string.
    pub market_id: String,
    /// Market symbol.
    pub symbol: String,
    /// Realized plus unrealized trading PnL change in USD.
    pub pnl_change_usd: String,
    /// Current canonical mark, including the final settlement price; absent if unavailable.
    pub mark_price: Option<String>,
    /// Canonical mark at start_ms; absent if historical pricing is unavailable.
    pub mark_price_start: Option<String>,
    /// Signed contracts at start_ms.
    pub position_size_start: String,
    /// Signed contracts at as_of_ms; zero for closed positions.
    pub position_size: String,
    /// Contracts traded during the window, counting buys and sells; a u128 string.
    pub volume_contracts: String,
    /// Whether this market has resolved.
    pub resolved: bool,
}

/// Mark-price OHLC candle, with no trade-volume fields.
#[derive(Deserialize, JsonSchema)]
pub struct MarkPriceCandle {
    /// Interval opening time in Unix milliseconds.
    pub time: String,
    /// Opening mark price in USD.
    pub open: String,
    /// Highest mark price in USD.
    pub high: String,
    /// Lowest mark price in USD.
    pub low: String,
    /// Closing mark price in USD.
    pub close: String,
}

/// Settlement of one account position.
#[derive(Deserialize, JsonSchema)]
pub struct PositionResolution {
    /// Resolved market symbol.
    pub symbol: String,
    /// Final settlement price in USD.
    pub resolution: String,
    /// Signed contracts settled.
    pub size: String,
    /// Net collateral change in USD.
    pub collateral_change_usd: String,
    /// Realized PnL in USD, excluding fees.
    pub realized_pnl_usd: String,
    /// Opening sequence of the settled position, when available.
    pub position_open_seq: Option<String>,
    /// Opening time in Unix milliseconds, when available.
    pub position_open_ts_ms: Option<String>,
    /// Exchange sequence when settlement applied.
    pub seq: String,
    /// Settlement time in Unix milliseconds.
    pub position_resolution_ts_ms: String,
}

/// Performance of a completed position lifecycle (or a group in historical API reads).
#[derive(Deserialize, JsonSchema)]
pub struct PositionHistory {
    /// Market symbol.
    pub symbol: String,
    /// LONG or SHORT; values remain open strings.
    pub position_side: String,
    /// Number of lifecycles; always "1" in account WebSocket updates.
    pub position_instance_count: String,
    /// Whether the position was held through settlement.
    pub held_until_resolution: bool,
    /// Gross realized PnL in USD, excluding fees.
    pub realized_pnl_usd: String,
    /// Contracts added during the lifecycle.
    pub cumulative_increasing_contracts: String,
    /// USD notional of increases, excluding fees.
    pub cumulative_increasing_notional_usd: String,
    /// USD notional of reductions, excluding fees.
    pub cumulative_reducing_notional_usd: String,
    /// Contract-weighted entry price, floored to six decimal places.
    pub average_increasing_price: String,
    /// Contract-weighted exit price, floored to six decimal places.
    pub average_reducing_price: String,
    /// Opening exchange sequence.
    pub open_seq: String,
    /// Opening time in Unix milliseconds.
    pub open_ts_ms: String,
    /// Closing exchange sequence.
    pub close_seq: String,
    /// Closing time in Unix milliseconds.
    pub close_ts_ms: String,
}
