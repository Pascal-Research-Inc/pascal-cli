//! Additional response types from https://docs.pascal.trade/llms/api.txt.
//! Account updates are partial changes, never complete replacement snapshots.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::api::Freshness;
use crate::error::CliError;
use crate::models::{
    AccountLifetimeStats, AccountRewards, Deposit, Fill, Market, Order, PendingWithdrawal,
    Position, PositionHistory, PositionResolution, Transfer, TwitterConnection,
};

/// Shared stream event data. The surrounding envelope is the usual CLI success envelope.
#[derive(Serialize, JsonSchema)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum StreamEvent {
    /// A fresh subscription was sent. Wait for its snapshot before applying updates.
    Connected {
        connection: u64,
        subscription: Value,
    },
    /// Continuity was lost. Updates may have been missed; discard prior local state.
    Reconnecting { error: CliError, retry_in_ms: u64 },
    /// An unchanged public API message, with a connection number identifying its subscription.
    Message {
        connection: u64,
        #[schemars(with = "Message<Value>")]
        message: Value,
    },
}

/// A public WebSocket snapshot or update, preserved unchanged in data.message.
#[derive(Deserialize, JsonSchema)]
pub struct Message<T> {
    /// Public channel name.
    pub channel: String,
    /// snapshot replaces channel state; update contains changes since the previous message.
    #[serde(rename = "type")]
    pub kind: String,
    /// Market symbol for market-specific channels.
    pub symbol: Option<String>,
    /// Account owner for the account channel.
    pub owner: Option<String>,
    /// Aggregation interval for candle channels.
    pub interval: Option<String>,
    /// Payload; validate against this watch command's output schema.
    pub data: T,
    /// Global sequence and timestamps. Sequence numbers need not be consecutive.
    #[serde(flatten)]
    pub freshness: Freshness,
}

/// Account snapshot or incremental update. Omitted fields have not changed.
#[derive(Deserialize, JsonSchema)]
pub struct AccountUpdate {
    /// True after a deposit is credited; present on snapshots and credited-deposit updates.
    pub has_deposited: Option<bool>,
    /// Chosen handle, when set; only included in snapshots.
    pub username: Option<String>,
    /// Connected X identity, when set; only included in snapshots.
    pub twitter_account_connection: Option<TwitterConnection>,
    /// Current free collateral in USD; omitted when unchanged.
    pub collateral_usd: Option<String>,
    /// Complete cumulative reward totals; omitted when unchanged.
    pub rewards: Option<AccountRewards>,
    /// Complete lifetime trading totals; omitted when unchanged or unavailable.
    pub lifetime_stats: Option<AccountLifetimeStats>,
    /// Open orders on snapshots; changed order states on updates, including closed orders.
    pub orders: Option<Vec<Order>>,
    /// Open positions on snapshots; changed positions on updates, including zero-size closures.
    pub positions: Option<Vec<Position>>,
    /// Deposits awaiting credit.
    pub pending_deposits: Option<Vec<Deposit>>,
    /// Active withdrawals awaiting completion.
    pub pending_withdrawals: Option<Vec<PendingWithdrawal>>,
    /// Incremental order changes, including resulting state and reason; absent on snapshots.
    pub order_updates: Option<Vec<OrderUpdate>>,
    /// Executions since the previous snapshot or update.
    pub fills: Option<Vec<Fill>>,
    /// Settlements since the previous snapshot or update.
    pub resolutions: Option<Vec<PositionResolution>>,
    /// Completed lifecycles, newest close first; absent on snapshots.
    pub closed_positions: Option<Vec<PositionHistory>>,
    /// Balance transfers since the previous snapshot or update.
    pub transfers: Option<Vec<Transfer>>,
}

/// One incremental change to an order.
#[derive(Deserialize, JsonSchema)]
pub struct OrderUpdate {
    /// Complete order state after this change.
    pub order: Order,
    /// Optional cancellation or adjustment reason; values remain open strings.
    pub update_reason: Option<String>,
}

/// Listing, display-metadata change, or resolution on the market_update channel.
#[derive(Deserialize, JsonSchema)]
pub struct MarketUpdate {
    /// new, display_attributes_change, or resolved; values remain open strings.
    pub update_type: String,
    /// Market state; statistics and best bid/ask are absent on this channel.
    pub market: Market,
}
