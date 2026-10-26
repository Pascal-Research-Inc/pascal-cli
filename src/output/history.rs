//! Curated historical views. JSON retains complete API responses and numeric strings.

use super::{details, or_dash, reads::page, table, truncate};
use crate::api::Raw;
use crate::models::{
    AccountHistoryTimeseries, BatchMarkPriceCandles, BatchTrades, Items, MarkPriceCandle, Market,
    Page, PnlMovers, PositionHistory, PositionResolution,
};

pub(super) fn position_history(data: &Page<PositionHistory>) -> String {
    page(
        data,
        &[
            "SYMBOL",
            "SIDE",
            "CONTRACTS ADDED",
            "ENTRY",
            "EXIT",
            "PNL USD (BEFORE FEES)",
            "CLOSED MS",
        ],
        |p| {
            vec![
                p.symbol.clone(),
                p.position_side.clone(),
                p.cumulative_increasing_contracts.clone(),
                p.average_increasing_price.clone(),
                p.average_reducing_price.clone(),
                p.realized_pnl_usd.clone(),
                p.close_ts_ms.clone(),
            ]
        },
    )
}

pub(super) fn resolutions(data: &Page<PositionResolution>) -> String {
    page(
        data,
        &[
            "SYMBOL",
            "RESOLUTION",
            "CONTRACTS",
            "COLLATERAL USD",
            "PNL USD (BEFORE FEES)",
            "TIME MS",
        ],
        |p| {
            vec![
                p.symbol.clone(),
                p.resolution.clone(),
                p.size.clone(),
                p.collateral_change_usd.clone(),
                p.realized_pnl_usd.clone(),
                p.position_resolution_ts_ms.clone(),
            ]
        },
    )
}

pub(super) fn pnl(data: &Items<AccountHistoryTimeseries>) -> String {
    let mut rows = Vec::new();
    for window in &data.items {
        let series = &window.data;
        for (name, points) in [
            ("Account value", &series.account_value_history),
            ("Total PnL", &series.total_pnl_history),
            ("Trading PnL", &series.trading_pnl_history),
            (
                "Referral rewards",
                &series.referral_rewards_received_history,
            ),
            (
                "Builder fees received",
                &series.builder_fees_received_history,
            ),
            ("User rewards", &series.user_rewards_received_history),
        ] {
            if let Some([time, value]) = points.last() {
                rows.push(vec![
                    window.timeframe.clone(),
                    name.into(),
                    time.clone(),
                    value.clone(),
                ]);
            }
        }
    }
    "Latest stored samples (USD; PnL and rewards are cumulative)\n".to_owned()
        + &table(&["WINDOW", "SERIES", "TIME MS", "USD"], &rows)
}

pub(super) fn pnl_movers(data: &PnlMovers) -> String {
    let mut text = details(&[
        ("Owner", data.owner.clone()),
        ("Window", data.window.clone()),
        ("Start ms", data.start_ms.clone()),
        ("As of ms", data.as_of_ms.clone()),
        ("Total markets (before limit)", data.total_markets.clone()),
        (
            "Total trading PnL change USD",
            data.total_pnl_change_usd.clone(),
        ),
    ]);
    text.push_str(&table(
        &[
            "SYMBOL",
            "PNL CHANGE USD (NET)",
            "START CONTRACTS",
            "CONTRACTS",
            "VOLUME",
            "RESOLVED",
        ],
        &data
            .entries
            .iter()
            .map(|p| {
                vec![
                    p.symbol.clone(),
                    p.pnl_change_usd.clone(),
                    p.position_size_start.clone(),
                    p.position_size.clone(),
                    p.volume_contracts.clone(),
                    p.resolved.to_string(),
                ]
            })
            .collect::<Vec<_>>(),
    ));
    text
}

fn mark_price_row(c: &MarkPriceCandle) -> Vec<String> {
    vec![
        c.time.clone(),
        c.open.clone(),
        c.high.clone(),
        c.low.clone(),
        c.close.clone(),
    ]
}

pub(super) fn mark_price_candles(data: &[Raw<MarkPriceCandle>]) -> String {
    table(
        &["TIME MS", "OPEN", "HIGH", "LOW", "CLOSE"],
        &data
            .iter()
            .map(|c| mark_price_row(&c.typed))
            .collect::<Vec<_>>(),
    )
}

pub(super) fn batch_candles(data: &Items<BatchMarkPriceCandles>) -> String {
    let rows = data
        .items
        .iter()
        .flat_map(|item| {
            item.candles.iter().map(|c| {
                let mut row = vec![item.symbol.clone()];
                row.extend(mark_price_row(c));
                row
            })
        })
        .collect::<Vec<_>>();
    table(
        &["SYMBOL", "TIME MS", "OPEN", "HIGH", "LOW", "CLOSE"],
        &rows,
    )
}

pub(super) fn batch_trades(data: &Items<BatchTrades>) -> String {
    let rows = data
        .items
        .iter()
        .flat_map(|item| item.trades.iter())
        .map(|t| {
            vec![
                t.trade_id.clone(),
                t.symbol.clone(),
                t.taker_side.clone(),
                t.price.clone(),
                t.size.clone(),
                t.trade_ts_ms.clone(),
            ]
        })
        .collect::<Vec<_>>();
    table(
        &[
            "TRADE ID",
            "SYMBOL",
            "SIDE",
            "PRICE",
            "CONTRACTS",
            "TIME MS",
        ],
        &rows,
    )
}

pub(super) fn resolved(data: &[Raw<Market>]) -> String {
    let rows = data
        .iter()
        .map(|m| {
            let m = &m.typed;
            vec![
                m.symbol.clone(),
                truncate(&m.display_attributes.event_description, 30),
                truncate(&m.display_attributes.market_description, 20),
                or_dash(m.resolution.as_ref().map(|r| r.price.as_str())),
                or_dash(
                    m.resolution
                        .as_ref()
                        .map(|r| r.market_resolution_ts_ms.as_str()),
                ),
            ]
        })
        .collect::<Vec<_>>();
    table(
        &["SYMBOL", "EVENT", "MARKET", "RESOLUTION", "RESOLVED MS"],
        &rows,
    )
}
