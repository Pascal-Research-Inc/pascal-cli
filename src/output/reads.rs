//! Human projections of the read results. JSON always retains the API data.

use super::{decimal, details, micro, opposite, or_dash, table, utc};
use crate::api::Raw;
use crate::models::*;
use crate::params::orders::Price;

/// A price ladder: asks from the highest down to the spread, then bids. Prices are
/// for Yes; the No price at each level is 1 minus it.
pub(super) fn book(book: &Book) -> String {
    let level = |side: &str, level: &[String; 2]| {
        vec![
            side.into(),
            level[0].clone(),
            level[1].clone(),
            opposite(&level[0]),
        ]
    };
    let mut rows: Vec<_> = book.asks.iter().rev().map(|l| level("ASK", l)).collect();
    let best = |levels: &[[String; 2]]| levels.first().and_then(|l| l[0].parse::<Price>().ok());
    if let (Some(ask), Some(bid)) = (best(&book.asks), best(&book.bids)) {
        let spread = ask.micro_usd().saturating_sub(bid.micro_usd());
        let spread = format!("{}.{:06}", spread / 1_000_000, spread % 1_000_000);
        rows.push(vec!["SPREAD".into(), spread, String::new(), String::new()]);
    }
    rows.extend(book.bids.iter().map(|l| level("BID", l)));
    let mut text = table(&["SIDE", "YES PRICE", "CONTRACTS", "NO PRICE"], &rows);
    if !rows.is_empty() {
        text.push_str(
            "\nBuy Yes from asks and sell Yes to bids. Buying No takes a bid at its No price.\n",
        );
    }
    text
}

pub(super) fn page<T>(page: &Page<T>, headers: &[&str], row: impl Fn(&T) -> Vec<String>) -> String {
    let mut text = table(headers, &page.items.iter().map(row).collect::<Vec<_>>());
    if let Some(cursor) = &page.next_cursor {
        text.push_str(&details(&[("Next cursor", cursor.clone())]));
    }
    text
}

pub(super) fn trades(data: &Page<Trade>) -> String {
    page(
        data,
        &[
            "TRADE ID",
            "SYMBOL",
            "TAKER",
            "PRICE",
            "CONTRACTS",
            "TIME (UTC)",
        ],
        |t| {
            vec![
                t.trade_id.clone(),
                t.symbol.clone(),
                t.taker_side.clone(),
                t.price.clone(),
                t.size.clone(),
                utc(&t.trade_ts_ms),
            ]
        },
    )
}

pub(super) fn candles(data: &[Raw<Candle>]) -> String {
    table(
        &["OPEN TIME (UTC)", "OPEN", "HIGH", "LOW", "CLOSE", "VOLUME"],
        &data
            .iter()
            .map(|c| {
                let c = &c.typed;
                vec![
                    utc(&c.time),
                    c.open.clone(),
                    c.high.clone(),
                    c.low.clone(),
                    c.close.clone(),
                    c.volume.clone(),
                ]
            })
            .collect::<Vec<_>>(),
    )
}

/// A position's value at the mark, in millionths of a USD: Yes contracts are worth
/// the mark and No contracts 1 minus it.
fn marked_value(p: &Position) -> Option<i128> {
    let mark = micro(&p.mark_price)?;
    let size = p.size.parse::<i128>().ok()?;
    Some(if size < 0 {
        -size * (1_000_000 - mark)
    } else {
        size * mark
    })
}

/// Account value is free collateral plus positions at the mark, as Pascal defines
/// it; open orders hold no collateral. With `--symbol` the API returns one market's
/// positions, so only that market's value is shown.
pub(super) fn account(data: &Account, filtered: bool) -> String {
    let positions: Option<i128> = data.positions.iter().map(marked_value).sum();
    let free = data.collateral_usd.as_deref();
    let mut rows = Vec::new();
    if !filtered {
        let value = free
            .and_then(micro)
            .zip(positions)
            .map(|(f, p)| decimal(f + p));
        rows.push(("Account value USD", value.unwrap_or_else(|| "-".into())));
    }
    rows.push(("Free collateral USD", or_dash(free)));
    rows.push((
        if filtered {
            "Positions value USD (this market)"
        } else {
            "Positions value USD"
        },
        positions.map_or_else(|| "-".into(), decimal),
    ));
    rows.push(("Pending deposits", data.pending_deposits.len().to_string()));
    rows.push((
        "Pending withdrawals",
        data.pending_withdrawals.len().to_string(),
    ));
    let mut text = details(&rows);
    text.push_str("\nPositions (prices are for the outcome held)\n");
    text.push_str(&table(
        &[
            "SYMBOL",
            "OUTCOME",
            "CONTRACTS",
            "AVG PRICE",
            "MARK",
            "PNL USD (AFTER FEES)",
        ],
        &data.positions.iter().map(position).collect::<Vec<_>>(),
    ));
    text.push_str("\nOrders\n");
    text.push_str(&table(
        &["ORDER ID", "SYMBOL", "SIDE", "PRICE", "REMAINING"],
        &data
            .orders
            .iter()
            .map(|o| {
                vec![
                    o.id.clone(),
                    o.symbol.clone(),
                    o.side.clone(),
                    o.price.clone(),
                    o.size_remaining.clone(),
                ]
            })
            .collect::<Vec<_>>(),
    ));
    text
}

/// The position's PnL after fees: realized plus unrealized PnL, which the API reports
/// before fees, minus the fees paid on it (rebates are negative fees).
fn after_fees(p: &Position) -> String {
    match (
        micro(&p.realized_pnl_usd),
        micro(&p.unrealized_pnl_usd),
        micro(&p.cumulative_fees_usd),
    ) {
        (Some(realized), Some(unrealized), Some(fees)) => decimal(realized + unrealized - fees),
        _ => "-".into(),
    }
}

/// A signed position as the outcome held: positive is Yes, negative is No, whose
/// prices are 1 minus the contract's.
fn position(p: &Position) -> Vec<String> {
    let (outcome, contracts) = match p.size.strip_prefix('-') {
        Some(contracts) => ("No", contracts),
        None if p.size == "0" => ("-", "0"),
        None => ("Yes", p.size.as_str()),
    };
    let price = |price: Option<&str>| match (outcome, price) {
        ("No", Some(price)) => opposite(price),
        (_, price) => or_dash(price),
    };
    vec![
        p.symbol.clone(),
        outcome.into(),
        contracts.into(),
        price(p.average_entry_price.as_deref()),
        price(Some(&p.mark_price)),
        after_fees(p),
    ]
}

pub(super) fn fills(data: &Page<Fill>) -> String {
    page(
        data,
        &[
            "SYMBOL",
            "SIDE",
            "PRICE",
            "CONTRACTS",
            "FEE USD",
            "TIME (UTC)",
        ],
        |f| {
            vec![
                f.symbol.clone(),
                f.side.clone(),
                f.fill_price.clone(),
                f.fill_size.clone(),
                f.fee_usd.clone(),
                utc(&f.trade_ts_ms),
            ]
        },
    )
}

pub(super) fn transfers(data: &Page<Transfer>) -> String {
    page(
        data,
        &["TYPE", "STATUS", "CHANGE USD", "FEE USD", "TIME (UTC)"],
        |t| {
            vec![
                t.kind.clone(),
                t.status.clone(),
                t.collateral_change_usd.clone(),
                t.fee_usd.clone(),
                utc(&t.transfer_ts_ms),
            ]
        },
    )
}
