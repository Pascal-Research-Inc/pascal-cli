//! Human views of signed order results.

use super::{details, table};
use crate::models::{Cancellation, Order, Placement};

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
    text.push_str("\nFills\n");
    text.push_str(&table(
        &["TRADE ID", "PRICE", "CONTRACTS", "FEE USD"],
        &result
            .fills
            .iter()
            .map(|f| {
                vec![
                    f.trade_id.clone(),
                    f.fill_price.clone(),
                    f.fill_size.clone(),
                    f.fee_usd.clone(),
                ]
            })
            .collect::<Vec<_>>(),
    ));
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
