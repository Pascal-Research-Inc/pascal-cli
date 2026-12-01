//! Curated historical views. JSON retains complete API responses and numeric strings.

use super::{details, opposite, or_dash, reads::page, table, truncate, utc};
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
            "OUTCOME",
            "CONTRACTS ADDED",
            "AVG ENTRY",
            "AVG EXIT",
            "PNL USD (BEFORE FEES)",
            "CLOSED (UTC)",
        ],
        |p| {
            // Prices are for the outcome held: a short held No, at 1 minus the contract price.
            let (outcome, price): (&str, fn(&str) -> String) = match p.position_side.as_str() {
                "SHORT" => ("No", opposite),
                "LONG" => ("Yes", str::to_owned),
                side => (side, str::to_owned),
            };
            vec![
                p.symbol.clone(),
                outcome.into(),
                p.cumulative_increasing_contracts.clone(),
                price(&p.average_increasing_price),
                price(&p.average_reducing_price),
                p.realized_pnl_usd.clone(),
                utc(&p.close_ts_ms),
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
            "TIME (UTC)",
        ],
        |p| {
            vec![
                p.symbol.clone(),
                p.resolution.clone(),
                p.size.clone(),
                p.collateral_change_usd.clone(),
                p.realized_pnl_usd.clone(),
                utc(&p.position_resolution_ts_ms),
            ]
        },
    )
}

/// Each window's first and latest values and the change between them.
pub(super) fn pnl(data: &Items<AccountHistoryTimeseries>) -> String {
    let mut text = "USD. PnL and rewards are cumulative since the account opened.\n".to_owned();
    for window in &data.items {
        let series = &window.data;
        let all = [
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
        ];
        let rows: Vec<_> = all
            .iter()
            .filter_map(|(name, points)| {
                let (first, last) = (points.first()?, points.last()?);
                Some(vec![
                    (*name).into(),
                    first[1].clone(),
                    last[1].clone(),
                    change(&first[1], &last[1]),
                ])
            })
            .collect();
        let span = series
            .account_value_history
            .first()
            .zip(series.account_value_history.last())
            .map(|(first, last)| format!(", {} to {} UTC", utc(&first[0]), utc(&last[0])))
            .unwrap_or_default();
        let name = match window.timeframe.as_str() {
            "day" => "Last 24 hours",
            "week" => "Last 7 days",
            "month" => "Last 30 days",
            "all_time" => "All time",
            other => other,
        };
        text.push_str(&format!("\n{name}{span}\n"));
        text.push_str(&table(&["SERIES", "START", "LATEST", "CHANGE"], &rows));
    }
    text
}

/// The exact difference between two USD decimal strings, with its sign.
fn change(start: &str, latest: &str) -> String {
    let micro = |value: &str| -> Option<i128> {
        let (sign, digits) = match value.strip_prefix('-') {
            Some(digits) => (-1, digits),
            None => (1, value),
        };
        let (whole, fraction) = digits.split_once('.').unwrap_or((digits, ""));
        if fraction.len() > 6 || !fraction.bytes().all(|c| c.is_ascii_digit()) {
            return None;
        }
        let micro = whole.parse::<i128>().ok()? * 1_000_000
            + format!("{fraction:0<6}").parse::<i128>().ok()?;
        Some(sign * micro)
    };
    match (micro(start), micro(latest)) {
        (Some(start), Some(latest)) => {
            let change = latest - start;
            let sign = if change < 0 { "-" } else { "+" };
            let change = change.abs();
            format!("{sign}{}.{:06}", change / 1_000_000, change % 1_000_000)
        }
        _ => "-".into(),
    }
}

pub(super) fn pnl_movers(data: &PnlMovers) -> String {
    let mut text = details(&[
        ("Owner", data.owner.clone()),
        ("Window", data.window.clone()),
        ("Start (UTC)", utc(&data.start_ms)),
        ("As of (UTC)", utc(&data.as_of_ms)),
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
        utc(&c.time),
        c.open.clone(),
        c.high.clone(),
        c.low.clone(),
        c.close.clone(),
    ]
}

pub(super) fn mark_price_candles(data: &[Raw<MarkPriceCandle>]) -> String {
    table(
        &["OPEN TIME (UTC)", "OPEN", "HIGH", "LOW", "CLOSE"],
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
        &["SYMBOL", "OPEN TIME (UTC)", "OPEN", "HIGH", "LOW", "CLOSE"],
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
                utc(&t.trade_ts_ms),
            ]
        })
        .collect::<Vec<_>>();
    table(
        &[
            "TRADE ID",
            "SYMBOL",
            "TAKER",
            "PRICE",
            "CONTRACTS",
            "TIME (UTC)",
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
                m.resolution
                    .as_ref()
                    .map_or_else(|| "-".into(), |r| utc(&r.market_resolution_ts_ms)),
            ]
        })
        .collect::<Vec<_>>();
    table(
        &["SYMBOL", "EVENT", "MARKET", "RESOLUTION", "RESOLVED (UTC)"],
        &rows,
    )
}
