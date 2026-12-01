//! Response models maintained from https://docs.pascal.trade/llms/api.txt.
//! Decimal values, sizes, identifiers, and timestamps retain their documented
//! string encoding. Raw<T> preserves additional API fields and exact JSON values.

use schemars::JsonSchema;
use serde::Deserialize;

mod history;
pub use history::{
    AccountHistoryTimeseries, AccountHistoryTimeseriesData, BatchMarkPriceCandles, BatchTrades,
    Items, MarkPriceCandle, PnlContribution, PnlMovers, PositionHistory, PositionResolution,
    TimeseriesPoint,
};

/// A listed market, including its specification, display metadata, and state.
#[derive(Deserialize, JsonSchema)]
pub struct Market {
    /// Unique identifier in EVENT.MARKET format.
    pub symbol: String,
    /// Base taker fee rate as a decimal string.
    pub taker_fee_rate: String,
    /// Fraction of the taker fee rebated to makers.
    pub maker_rebate_share: String,
    /// Smallest allowed price increment in USD.
    pub tick_size_min: String,
    /// Significant figures used to calculate price ticks, from 1 to 6.
    pub tick_sig_figs: u8,
    /// Display metadata for the market and its event.
    pub display_attributes: DisplayAttributes,
    /// Listing time in Unix milliseconds, when available.
    pub listing_ts_ms: Option<String>,
    /// Location of the market's resolution rules.
    pub rules_url: Option<String>,
    /// Rolling and lifetime trading statistics.
    pub stats: Option<Stats>,
    /// Median of the available best bid, best ask, and last trade prices.
    pub mark_price: Option<String>,
    /// Highest bid in USD; absent when there are no bids.
    pub best_bid: Option<String>,
    /// Lowest ask in USD; absent when there are no asks.
    pub best_ask: Option<String>,
    /// Legacy alias for long_interest; prefer the directional interest fields.
    pub open_interest: String,
    /// Contracts held by long positions.
    pub long_interest: Option<String>,
    /// Contracts held by short positions.
    pub short_interest: Option<String>,
    /// Settlement details, present after resolution.
    pub resolution: Option<Resolution>,
}

/// Presentation metadata. Indicative values do not replace the resolution rules.
#[derive(Deserialize, JsonSchema)]
pub struct DisplayAttributes {
    /// Human-readable event title.
    pub event_description: String,
    /// Market label within the event.
    pub market_description: String,
    /// Label for the opposite outcome, when reversal is available.
    pub reverse_description: Option<String>,
    /// Long and short contract names; defaults to Yes and No.
    pub outcome_labels: Option<OutcomeLabels>,
    /// Outcome colors for light and dark themes.
    pub colors: Option<DisplayColors>,
    /// Topic used to group related events.
    pub topic: Option<Topic>,
    /// Game and section metadata for sports presentation.
    pub game_page: Option<GamePage>,
    /// Category and category-specific market semantics.
    pub market_type: Option<MarketType>,
    /// Discovery tags.
    pub tags: Vec<String>,
    /// Indicative event start in Unix milliseconds.
    pub expected_event_start_time_ms: Option<String>,
    /// Indicative resolution time in Unix milliseconds.
    pub expected_resolution_time_ms: String,
    /// UI ordering such as PRICE, SYMBOL_ASC, or VOLUME; values remain open.
    pub sort_order: String,
    /// Bounds and formatting for a scalar market.
    pub scalar: Option<Scalar>,
    /// External source informing resolution.
    pub reference: Option<Reference>,
    /// Whether resolution must wait until the expected resolution time.
    pub resolves_at_expected_time: Option<bool>,
}

/// Labels for both canonical contract outcomes.
#[derive(Deserialize, JsonSchema)]
pub struct OutcomeLabels {
    /// Long contract label.
    pub long: OutcomeLabel,
    /// Short contract label.
    pub short: OutcomeLabel,
}

/// Full and compact names for one outcome.
#[derive(Deserialize, JsonSchema)]
pub struct OutcomeLabel {
    /// Full label, up to 20 characters.
    pub extended: String,
    /// Compact label, up to 10 characters.
    pub abbreviated: String,
}

/// Colors for the primary and opposite outcomes.
#[derive(Deserialize, JsonSchema)]
pub struct DisplayColors {
    /// Primary outcome colors.
    pub market: ThemeColors,
    /// Opposite outcome colors, when supplied.
    pub reverse: Option<ThemeColors>,
}

/// Opaque #RRGGBB colors supplied by the API.
#[derive(Deserialize, JsonSchema)]
pub struct ThemeColors {
    /// Color for light surfaces.
    pub light: String,
    /// Color for dark surfaces.
    pub dark: String,
}

/// A topic connecting related events.
#[derive(Deserialize, JsonSchema)]
pub struct Topic {
    /// Stable grouping identifier.
    pub id: String,
    /// Display title.
    pub description: String,
}

/// Placement of a market within a game page.
#[derive(Deserialize, JsonSchema)]
pub struct GamePage {
    /// Stable game identifier.
    pub game_id: String,
    /// Game title.
    pub game_description: String,
    /// Stable section identifier, such as moneyline or totals.
    pub section_id: String,
    /// Section title.
    pub section_description: String,
    /// Section order within the game.
    pub section_display_order: i32,
    /// Explicit row order within the section.
    pub row_display_order: Option<i32>,
    /// Team or player identifier for this row.
    pub subject_id: Option<String>,
    /// Team or player display name.
    pub subject_description: Option<String>,
    /// Numeric line as text; spreads are signed from the subject's perspective.
    pub value: Option<String>,
}

/// Category metadata. Variant fields depend on kind and sport; discriminator values remain open to new categories.
#[derive(Deserialize, JsonSchema)]
pub struct MarketType {
    /// Category: sports or company_action.
    pub kind: String,
    /// Sport identifier for sports markets.
    pub sport: Option<String>,
    /// Match period, such as reg_time, full_game, or full_match.
    pub period: Option<String>,
    /// Best-of series format for esports.
    pub series_format: Option<String>,
    /// Best-of match format for tennis.
    pub match_format: Option<String>,
    /// Canonical home and away competitors for sports markets.
    pub teams: Option<Teams>,
    /// Sport-specific market details.
    pub market: Option<SportsMarket>,
    /// Company name for company_action markets.
    pub company_name: Option<String>,
    /// Company action that must be officially announced.
    pub action: Option<String>,
    /// Company announcement cutoff in Unix milliseconds.
    pub announcement_deadline_time_ms: Option<String>,
}

/// Canonical competitor ordering; home and away need not imply a home venue.
#[derive(Deserialize, JsonSchema)]
pub struct Teams {
    /// Full home competitor name.
    pub home_name: String,
    /// Compact home name, provided together with away_short_name.
    pub home_short_name: Option<String>,
    /// Stable home competitor slug.
    pub home_subject_id: String,
    /// Full away competitor name.
    pub away_name: String,
    /// Compact away name, provided together with home_short_name.
    pub away_short_name: Option<String>,
    /// Stable away competitor slug.
    pub away_subject_id: String,
}

/// Documented sports market fields; applicability depends on the type and sport.
#[derive(Deserialize, JsonSchema)]
pub struct SportsMarket {
    /// Market type, such as moneyline, spread, total, or map_winner.
    #[serde(rename = "type")]
    pub kind: String,
    /// Selected moneyline outcome: home, away, or draw where supported.
    pub outcome: Option<String>,
    /// Selected team for a handicap or spread: home or away.
    pub team: Option<String>,
    /// Threshold or handicap as a numeric string.
    pub line: Option<String>,
    /// Map number for map_winner markets.
    pub map_number: Option<u32>,
}

/// Scalar outcome bounds and price formatting.
#[derive(Deserialize, JsonSchema)]
pub struct Scalar {
    /// Upper outcome bound as an integer string, from -999 to 999.
    pub upper: String,
    /// Lower outcome bound as an integer string, from -999 to 999.
    pub lower: String,
    /// Decimal places applied to the bounds, encoded as an integer string.
    pub scale: String,
    /// Text before the displayed outcome price.
    pub prefix: String,
    /// Text after the displayed outcome price.
    pub suffix: String,
}

/// External market informing resolution. Fields depend on kind; discriminator
/// values remain open to new reference types.
#[derive(Deserialize, JsonSchema)]
pub struct Reference {
    /// Reference type, currently polygon.
    pub kind: String,
    /// Condition identifier of the referenced market on Polygon.
    pub condition_id: Option<String>,
    /// On-chain token whose win resolves this market to 1.000000.
    pub market_outcome_token_id: Option<String>,
    /// On-chain token whose win resolves this market to 0.000000.
    pub reverse_outcome_token_id: Option<String>,
}

/// Rolling and lifetime trading statistics.
#[derive(Deserialize, JsonSchema)]
pub struct Stats {
    /// Rolling 24-hour window ending at the latest closed minute.
    pub last_24h: StatsWindow,
    /// Entire trading history.
    pub all_time: StatsWindow,
}

/// Trading activity in one window. Volumes count contracts; notionals are USD.
#[derive(Deserialize, JsonSchema)]
pub struct StatsWindow {
    /// Mark price at the beginning of the window.
    pub mark_price_start: Option<String>,
    /// Contracts bought by takers.
    pub taker_buy_volume: String,
    /// Contracts sold by takers.
    pub taker_sell_volume: String,
    /// USD notional bought by takers.
    pub taker_buy_volume_notional: String,
    /// USD notional sold by takers.
    pub taker_sell_volume_notional: String,
    /// Number of taker buy trades.
    pub taker_buy_trade_count: String,
    /// Number of taker sell trades.
    pub taker_sell_trade_count: String,
    /// Exclusive window end in Unix milliseconds.
    pub window_end_ts_ms_exclusive: String,
}

/// Final market settlement.
#[derive(Deserialize, JsonSchema)]
pub struct Resolution {
    /// Settlement price per contract in USD.
    pub price: String,
    /// Exchange sequence at resolution.
    pub seq: String,
    /// Resolution time in Unix milliseconds.
    pub market_resolution_ts_ms: String,
}

/// Aggregated order book levels, represented as [USD price, contract size] pairs.
#[derive(Deserialize, JsonSchema)]
pub struct Book {
    /// Bid levels, ordered from highest to lowest price.
    pub bids: Vec<[String; 2]>,
    /// Ask levels, ordered from lowest to highest price.
    pub asks: Vec<[String; 2]>,
    /// Specification included on first fetch or when it changes.
    pub spec: Option<MarketSpec>,
}

/// Pricing and fee specification for one market.
#[derive(Deserialize, JsonSchema)]
pub struct MarketSpec {
    /// Unique market symbol.
    pub symbol: String,
    /// Base taker fee rate.
    pub taker_fee_rate: String,
    /// Fraction of the taker fee rebated to makers.
    pub maker_rebate_share: String,
    /// Smallest price increment in USD.
    pub tick_size_min: String,
    /// Significant figures used to calculate the price tick, from 1 to 6.
    pub tick_sig_figs: u8,
}

/// A public matched trade, containing both participants.
#[derive(Deserialize, JsonSchema)]
pub struct Trade {
    /// Exchange-assigned trade identifier.
    pub trade_id: String,
    /// Market symbol.
    pub symbol: String,
    /// Aggressive order side: BID or ASK.
    pub taker_side: String,
    /// Execution price in USD.
    pub price: String,
    /// Contracts exchanged.
    pub size: String,
    /// Resting order owner's public key.
    pub maker: String,
    /// Aggressive order owner's public key.
    pub taker: String,
    /// Maker order's reduce-only flag; absent in archival data.
    pub maker_reduce_only: Option<bool>,
    /// Taker order's reduce-only flag; absent in archival data.
    pub taker_reduce_only: Option<bool>,
    /// Signed maker position before execution; absent in older cached trades.
    pub maker_position_size_prev: Option<String>,
    /// Signed taker position before execution; absent in older cached trades.
    pub taker_position_size_prev: Option<String>,
    /// Exchange sequence at execution.
    pub seq: String,
    /// Execution time in Unix milliseconds.
    pub trade_ts_ms: String,
}

/// Trade OHLCV candle. Prices and notionals are USD; sizes count contracts.
#[derive(Deserialize, JsonSchema)]
pub struct Candle {
    /// Interval opening time in Unix milliseconds.
    pub time: String,
    /// First trade price.
    pub open: String,
    /// Highest trade price.
    pub high: String,
    /// Lowest trade price.
    pub low: String,
    /// Last trade price.
    pub close: String,
    /// Total contracts traded.
    pub volume: String,
    /// Contracts bought by takers.
    pub taker_buy_volume: String,
    /// Contracts sold by takers.
    pub taker_sell_volume: String,
    /// Total USD traded, counting each trade once.
    pub volume_notional: String,
    /// USD notional bought by takers.
    pub taker_buy_volume_notional: String,
    /// USD notional sold by takers.
    pub taker_sell_volume_notional: String,
    /// Total trades in the interval.
    pub trade_count: String,
    /// Number of taker buy trades.
    pub taker_buy_count: String,
    /// Number of taker sell trades.
    pub taker_sell_count: String,
}

/// Public account snapshot for the selected owner.
#[derive(Deserialize, JsonSchema)]
pub struct Account {
    /// Whether the owner has ever had a deposit credited.
    pub has_deposited: Option<bool>,
    /// Owner's chosen handle, when set.
    pub username: Option<String>,
    /// Connected X account, when set.
    pub twitter_account_connection: Option<TwitterConnection>,
    /// Available account collateral in USD.
    pub collateral_usd: Option<String>,
    /// Cumulative account reward totals.
    pub rewards: Option<AccountRewards>,
    /// Cumulative maker and taker trading totals, when available.
    pub lifetime_stats: Option<AccountLifetimeStats>,
    /// Open orders, optionally filtered to the requested symbol.
    pub orders: Vec<Order>,
    /// Open positions, optionally filtered to the requested symbol.
    pub positions: Vec<Position>,
    /// Deposits awaiting credit.
    pub pending_deposits: Vec<Deposit>,
    /// Withdrawals in progress.
    pub pending_withdrawals: Vec<PendingWithdrawal>,
}

/// Connected X identity and the sequence of its latest connection or refresh.
#[derive(Deserialize, JsonSchema)]
pub struct TwitterConnection {
    /// Stable X account identifier as an integer string.
    pub twitter_user_id: String,
    /// Handle returned at the latest connection or refresh.
    pub twitter_handle: String,
    /// Exchange sequence for that refresh; absent on older connections.
    pub connect_seq: Option<String>,
}

/// Cumulative rewards received by the account, in USD.
#[derive(Deserialize, JsonSchema)]
pub struct AccountRewards {
    /// Referral fee share received, excluding VIP referral rewards.
    pub referral_rewards_received_usd: String,
    /// Builder fees received.
    pub builder_fees_received_usd: String,
    /// User rewards received.
    pub user_rewards_received_usd: String,
}

/// Trading totals separated by liquidity side.
#[derive(Deserialize, JsonSchema)]
pub struct AccountLifetimeStats {
    /// Totals as maker.
    pub maker: LifetimeStats,
    /// Totals as taker.
    pub taker: LifetimeStats,
}

/// Lifetime activity on one liquidity side.
#[derive(Deserialize, JsonSchema)]
pub struct LifetimeStats {
    /// Whole contracts traded.
    pub volume_contracts: String,
    /// Fractional weighted contracts; omitted until history is complete.
    pub weighted_volume: Option<String>,
    /// Total fill notional in USD, including increases and reductions.
    pub volume_notional_usd: String,
    /// Net venue fees in USD; rebates are negative. Excludes builder fees.
    pub fees_paid_usd: String,
}

/// State of one order, including cumulative executions and its latest update.
#[derive(Deserialize, JsonSchema)]
pub struct Order {
    /// Exchange-assigned identifier.
    pub id: String,
    /// Client-assigned identifier.
    pub client_order_id: String,
    /// Client identifier replaced by this order, when applicable.
    pub replace_client_order_id: Option<String>,
    /// Market symbol.
    pub symbol: String,
    /// Order side: BID or ASK.
    pub side: String,
    /// Limit price in USD.
    pub price: String,
    /// Contract size at placement.
    pub size_original: String,
    /// Contracts still open; zero means closed, regardless of the cause.
    pub size_remaining: String,
    /// Cumulative contracts executed.
    pub size_filled: String,
    /// Cumulative executed notional in USD.
    pub notional_filled: String,
    /// Time in force: GTC, IOC, or GTT.
    pub tif: String,
    /// Display order type: LIMIT or MARKET.
    #[serde(rename = "type")]
    pub kind: String,
    /// Whether execution must provide liquidity.
    pub post_only: bool,
    /// Whether execution may only reduce exposure.
    pub reduce_only: bool,
    /// Expiration in Unix milliseconds, present for GTT orders.
    pub expires_ts_ms: Option<String>,
    /// Named builder's public key, when supplied.
    pub builder_pubkey: Option<String>,
    /// Signed builder fee rate, when supplied.
    pub builder_fee_rate: Option<String>,
    /// Placement sequence.
    pub seq: String,
    /// Most recent change sequence.
    pub update_seq: String,
    /// Placement time in Unix milliseconds.
    pub place_ts_ms: String,
    /// Most recent change time in Unix milliseconds.
    pub update_ts_ms: String,
}

/// A position lifecycle starts on opening and ends on touching or crossing zero.
#[derive(Deserialize, JsonSchema)]
pub struct Position {
    /// Market symbol.
    pub symbol: String,
    /// Signed contracts: positive is long, negative is short.
    pub size: String,
    /// Contracts added during this lifecycle, including the opening trade.
    pub cumulative_increasing_contracts: String,
    /// USD notional of lifecycle increases, excluding fees.
    pub cumulative_increasing_notional_usd: String,
    /// Contracts reduced during this lifecycle.
    pub cumulative_reducing_contracts: String,
    /// USD notional of lifecycle reductions, excluding fees.
    pub cumulative_reducing_notional_usd: String,
    /// Net lifecycle fees in USD; rebates are negative.
    pub cumulative_fees_usd: String,
    /// Lifecycle realized PnL in USD, excluding fees.
    pub realized_pnl_usd: String,
    /// PnL of the open position at mark price, using its full-precision basis.
    pub unrealized_pnl_usd: String,
    /// Current mark price in USD.
    pub mark_price: String,
    /// Average entry price floored to six decimal places; absent at zero size.
    pub average_entry_price: Option<String>,
    /// Sequence when this position lifecycle opened.
    pub seq: String,
    /// Most recent fill or resolution sequence.
    pub update_seq: String,
    /// Lifecycle opening time in Unix milliseconds.
    pub open_ts_ms: String,
    /// Most recent change time in Unix milliseconds.
    pub update_ts_ms: String,
}

/// Deposit awaiting on-chain processing or account credit.
#[derive(Deserialize, JsonSchema)]
pub struct Deposit {
    /// Deposit lifecycle identifier.
    pub deposit_id: String,
    /// Account owner's Solana public key.
    pub owner: String,
    /// Deposit amount in USD.
    pub amount: String,
    /// Lifecycle status; deposits use PROCESSING or COMPLETED.
    pub transfer_status: String,
}

/// Withdrawal lifecycle entry; snapshots include active withdrawals.
#[derive(Deserialize, JsonSchema)]
pub struct PendingWithdrawal {
    /// Account owner's Solana public key.
    pub owner: String,
    /// VERIFYING, PROCESSING, REJECTED, or COMPLETED.
    pub status: String,
    /// Withdrawal amount in USD.
    pub amount: String,
    /// Receiving wallet authority, rather than its token account.
    pub destination_authority: String,
    /// Transfer chain sequence, present while processing or after completion.
    pub chain_seq: Option<String>,
}

/// One account's side of a matched trade.
#[derive(Deserialize, JsonSchema)]
pub struct Fill {
    /// Exchange trade identifier.
    pub trade_id: String,
    /// Market symbol.
    pub symbol: String,
    /// Filled order side: BID or ASK.
    pub side: String,
    /// Order's reduce-only flag; absent for archival data.
    pub reduce_only: Option<bool>,
    /// Execution price in USD.
    pub fill_price: String,
    /// Contracts filled.
    pub fill_size: String,
    /// Execution role: TAKER or MAKER.
    pub liquidity: String,
    /// Other account owner's Solana public key.
    pub counterparty: String,
    /// Filled order's exchange identifier.
    pub order_id: String,
    /// Filled order's client identifier.
    pub client_order_id: String,
    /// Venue fee in USD; rebates are negative and builder fees are excluded.
    pub fee_usd: String,
    /// Net collateral change for this fill, including its fees.
    pub collateral_change_usd: String,
    /// Signed position size immediately before execution.
    pub position_size_prev: String,
    /// Realized PnL attributed to this fill, excluding fees.
    pub realized_pnl_usd: String,
    /// Associated position opening sequence; a flip identifies the closed side.
    pub position_open_seq: Option<String>,
    /// Associated position opening time in Unix milliseconds.
    pub position_open_ts_ms: Option<String>,
    /// Named builder's public key, when supplied.
    pub builder_pubkey: Option<String>,
    /// Builder fee in USD, included in the collateral change when present.
    pub builder_fee_paid_usd: Option<String>,
    /// Exchange sequence at execution.
    pub seq: String,
    /// Execution time in Unix milliseconds.
    pub trade_ts_ms: String,
}

/// One deposit, withdrawal, or user-reward ledger entry.
#[derive(Deserialize, JsonSchema)]
pub struct Transfer {
    /// Transfer kind: DEPOSIT, WITHDRAWAL, or REWARD.
    #[serde(rename = "type")]
    pub kind: String,
    /// Lifecycle status: VERIFYING, PROCESSING, REJECTED, or COMPLETED.
    pub status: String,
    /// Signed collateral change in USD; withdrawal debits include their fee.
    pub collateral_change_usd: String,
    /// Transfer fee in USD, positive when paid by the user.
    pub fee_usd: String,
    /// Signed net USD credited or sent; withdrawals are negative after fees.
    pub net_usd: String,
    /// Sequence when account collateral changed.
    pub seq: String,
    /// Collateral change time in Unix milliseconds.
    pub transfer_ts_ms: String,
    /// Withdrawal chain sequence used to correlate lifecycle updates.
    pub chain_seq: Option<String>,
    /// Product reason for a user reward; absent on deposits and withdrawals.
    pub user_reward_reason: Option<String>,
}

/// One historical page. Cursors are opaque and must be returned unchanged.
#[derive(Deserialize, JsonSchema)]
pub struct Page<T> {
    /// Items in the endpoint's documented order.
    pub items: Vec<T>,
    /// Continuation cursor; omitted on the last page.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_cursor: Option<String>,
}

/// Result of placing an order, including any immediate executions.
#[derive(Deserialize, JsonSchema)]
pub struct Placement {
    /// Resulting order state.
    pub order: Order,
    /// Executions that occurred during placement.
    pub fills: Vec<Fill>,
    /// Reason for an order update, when supplied by the exchange.
    pub update_reason: Option<String>,
}

/// Resting orders canceled in one market by a mass cancel.
#[derive(Deserialize, JsonSchema)]
pub struct Cancellation {
    /// Final state of each affected resting order.
    pub orders: Vec<Order>,
}

/// An active trading-key entry returned by the public account API.
#[derive(Deserialize, JsonSchema)]
pub struct TradingKey {
    /// Public key authorized to trade for the account.
    pub trading_key: String,
    /// Public label assigned to the key.
    pub name: String,
    /// Expiration in Unix milliseconds, encoded as an integer string.
    pub expiration_ts_ms: String,
    /// Account orders currently open under this key, encoded as an integer string.
    pub open_order_count: String,
}

impl Market {
    /// Contracts traded in 24 hours, counting each trade once by its taker side.
    pub fn volume_24h(&self) -> Option<u128> {
        let window = &self.stats.as_ref()?.last_24h;
        Some(
            u128::from(window.taker_buy_volume.parse::<u64>().ok()?)
                + u128::from(window.taker_sell_volume.parse::<u64>().ok()?),
        )
    }
}
