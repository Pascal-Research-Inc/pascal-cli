//! Human views of signed order results.

use super::{details, table};
use crate::commands::orders::{OrderStatus, State};
use crate::models::{Cancellation, Fill, Order, Placement};

pub(super) fn order(order: &Order) -> String {
    details(&[
        ("Order ID", order.id.clone()),
        ("Client order ID", order.client_order_id.clone()),
        ("Symbol", order.symbol.clone()),
        ("Side", order.side.clone()),
        ("Price USD", order.price.clone()),
        ("Remaining contracts", order.size_remaining.clone()),
        ("Filled contracts", order.size_filled.clone()),
        ("Update sequence", order.update_seq.clone()),
    ])
}

pub(super) fn placed(result: &Placement) -> String {
    let mut text = order(&result.order);
    if let Some(reason) = &result.update_reason {
        text.push_str(&details(&[("Update reason", reason.clone())]));
    }
    text.push_str(&fills(result.fills.iter()));
    text
}

fn fills<'a>(fills: impl Iterator<Item = &'a Fill>) -> String {
    let rows: Vec<_> = fills
        .map(|f| {
            vec![
                f.trade_id.clone(),
                f.fill_price.clone(),
                f.fill_size.clone(),
                f.fee_usd.clone(),
            ]
        })
        .collect();
    format!(
        "\nFills\n{}",
        table(&["TRADE ID", "PRICE", "CONTRACTS", "FEE USD"], &rows)
    )
}

pub(super) fn open(orders: &[Order]) -> String {
    table(
        &[
            "ORDER ID",
            "CLIENT ID",
            "SYMBOL",
            "SIDE",
            "PRICE",
            "REMAINING",
        ],
        &orders
            .iter()
            .map(|o| {
                vec![
                    o.id.clone(),
                    o.client_order_id.clone(),
                    o.symbol.clone(),
                    o.side.clone(),
                    o.price.clone(),
                    o.size_remaining.clone(),
                ]
            })
            .collect::<Vec<_>>(),
    )
}

pub(super) fn status(result: &OrderStatus) -> String {
    let status = match result.status {
        State::Open => "open",
        State::Closed => "closed",
        State::NotFound => "not found",
    };
    let mut text = details(&[
        ("Status", status.into()),
        ("Filled contracts", result.filled_contracts.clone()),
    ]);
    if let Some(open) = &result.order {
        text.push('\n');
        text.push_str(&order(&open.typed));
    }
    if result.status == State::NotFound {
        text.push_str("\nNot in open orders or the newest fills. This does not prove the order was rejected.\n");
    } else {
        text.push_str(&fills(result.fills.iter().map(|f| &f.typed)));
    }
    text
}

pub(super) fn cancelled(result: &Cancellation) -> String {
    table(
        &["ORDER ID", "CLIENT ID", "SYMBOL", "SIDE", "REMAINING"],
        &result
            .orders
            .iter()
            .map(|o| {
                vec![
                    o.id.clone(),
                    o.client_order_id.clone(),
                    o.symbol.clone(),
                    o.side.clone(),
                    o.size_remaining.clone(),
                ]
            })
            .collect::<Vec<_>>(),
    )
}
