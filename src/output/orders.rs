//! Human views of signed order results.

use super::{details, table};
use crate::commands::orders::{BatchData, OrderStatus, State};
use crate::models::{Cancellation, Fill, Order, Placement};
use crate::response::Item;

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

pub(super) fn batch(result: &BatchData) -> String {
    let (rows, notes) = match result {
        BatchData::Placements(items) => batch_rows(items, |p| &p.typed.order),
        BatchData::Cancels(items) => batch_rows(items, |o| &o.typed),
    };
    let mut text = table(
        &[
            "#",
            "RESULT",
            "ORDER ID",
            "CLIENT ID",
            "SIDE",
            "PRICE",
            "REMAINING",
        ],
        &rows,
    );
    if !notes.is_empty() {
        text.push_str(&format!("\n{} of {} failed\n", notes.len(), rows.len()));
        text.push_str(&notes.concat());
    }
    text
}

/// One row per item, and a note with the message and check for each failure.
fn batch_rows<T>(
    items: &[Item<T>],
    order: impl Fn(&T) -> &Order,
) -> (Vec<Vec<String>>, Vec<String>) {
    let mut notes = Vec::new();
    let rows = items
        .iter()
        .enumerate()
        .map(|(index, item)| match item {
            Item::Success(success) => {
                let o = order(&success.data);
                vec![
                    (index + 1).to_string(),
                    "ok".into(),
                    o.id.clone(),
                    o.client_order_id.clone(),
                    o.side.clone(),
                    o.price.clone(),
                    o.size_remaining.clone(),
                ]
            }
            Item::Failure(failure) => {
                let error = failure.error();
                let details = error.details.as_deref().unwrap_or(&serde_json::Value::Null);
                let field = |name: &str| {
                    details["parameters"][name]
                        .as_str()
                        .unwrap_or("-")
                        .to_owned()
                };
                let mut note = format!("Item {}: {}\n", index + 1, error.message);
                if let Some(check) = details["check_command"].as_str() {
                    note.push_str(&format!("  Check: {check}\n"));
                }
                notes.push(note);
                vec![
                    (index + 1).to_string(),
                    error.code.clone(),
                    field("order_id"),
                    field("client_order_id"),
                    field("side"),
                    field("price"),
                    "-".into(),
                ]
            }
        })
        .collect();
    (rows, notes)
}
