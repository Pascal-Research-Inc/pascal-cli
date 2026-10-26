//! Human projections of the read results. JSON always retains the API data.

use super::{details, or_dash, table};
use crate::api::Raw;
use crate::models::*;

pub(super) fn book(book: &Book) -> String {
    let rows = book
        .bids
        .iter()
        .map(|p| vec!["BID".into(), p[0].clone(), p[1].clone()])
        .chain(
            book.asks
                .iter()
                .map(|p| vec!["ASK".into(), p[0].clone(), p[1].clone()]),
        )
        .collect::<Vec<_>>();
    table(&["SIDE", "PRICE", "CONTRACTS"], &rows)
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
            "SIDE",
            "PRICE",
            "CONTRACTS",
            "TIME MS",
        ],
        |t| {
            vec![
                t.trade_id.clone(),
                t.symbol.clone(),
                t.taker_side.clone(),
                t.price.clone(),
                t.size.clone(),
                t.trade_ts_ms.clone(),
            ]
        },
    )
}

pub(super) fn candles(data: &[Raw<Candle>]) -> String {
    table(
        &["TIME MS", "OPEN", "HIGH", "LOW", "CLOSE", "VOLUME"],
        &data
            .iter()
            .map(|c| {
                let c = &c.typed;
                vec![
                    c.time.clone(),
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

pub(super) fn account(data: &Account) -> String {
    let mut text = details(&[
        (
            "Free collateral USD",
            or_dash(data.collateral_usd.as_deref()),
        ),
        ("Pending deposits", data.pending_deposits.len().to_string()),
        (
            "Pending withdrawals",
            data.pending_withdrawals.len().to_string(),
        ),
    ]);
    text.push_str("\nPositions\n");
    text.push_str(&table(
        &["SYMBOL", "CONTRACTS", "ENTRY", "UNREALIZED PNL USD"],
        &data
            .positions
            .iter()
            .map(|p| {
                vec![
                    p.symbol.clone(),
                    p.size.clone(),
                    or_dash(p.average_entry_price.as_deref()),
                    p.unrealized_pnl_usd.clone(),
                ]
            })
            .collect::<Vec<_>>(),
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

pub(super) fn fills(data: &Page<Fill>) -> String {
    page(
        data,
        &["SYMBOL", "SIDE", "PRICE", "CONTRACTS", "FEE USD", "TIME MS"],
        |f| {
            vec![
                f.symbol.clone(),
                f.side.clone(),
                f.fill_price.clone(),
                f.fill_size.clone(),
                f.fee_usd.clone(),
                f.trade_ts_ms.clone(),
            ]
        },
    )
}

pub(super) fn transfers(data: &Page<Transfer>) -> String {
    page(
        data,
        &["TYPE", "STATUS", "CHANGE USD", "FEE USD", "TIME MS"],
        |t| {
            vec![
                t.kind.clone(),
                t.status.clone(),
                t.collateral_change_usd.clone(),
                t.fee_usd.clone(),
                t.transfer_ts_ms.clone(),
            ]
        },
    )
}
