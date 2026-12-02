//! Curated market views derived from the same results used by JSON and MCP.

use super::{details, micro, or_dash, table, truncate, utc};
use crate::api::Raw;
use crate::models::Market;

fn volume(market: &Market) -> String {
    market
        .volume_24h()
        .map_or_else(|| "-".into(), |volume| volume.to_string())
}

/// `live`, or how a resolved market settled.
fn status(market: &Market) -> String {
    let Some(resolution) = &market.resolution else {
        return "live".into();
    };
    match micro(&resolution.price) {
        Some(1_000_000) => "resolved Yes".into(),
        Some(0) => "resolved No".into(),
        _ => format!("resolved {}", resolution.price),
    }
}

/// Search and event results can include resolved markets, so a STATUS column
/// appears whenever one does; market list returns only live markets.
pub(super) fn list(markets: &[Raw<Market>]) -> String {
    let resolved = markets
        .iter()
        .any(|market| market.typed.resolution.is_some());
    let rows = markets
        .iter()
        .map(|Raw { typed: market, .. }| {
            let mut row = vec![
                truncate(&market.symbol, 32),
                truncate(&market.display_attributes.event_description, 30),
                truncate(&market.display_attributes.market_description, 20),
                or_dash(market.mark_price.as_deref()),
                or_dash(market.best_bid.as_deref()),
                or_dash(market.best_ask.as_deref()),
                volume(market),
            ];
            if resolved {
                row.insert(3, status(market));
            }
            row
        })
        .collect::<Vec<_>>();
    let mut headers = vec![
        "SYMBOL",
        "EVENT",
        "MARKET",
        "MARK",
        "BID",
        "ASK",
        "VOLUME 24H",
    ];
    if resolved {
        headers.insert(3, "STATUS");
    }
    table(&headers, &rows)
}

pub(super) fn get(market: &Market) -> String {
    let display = &market.display_attributes;
    // Some markets name their outcomes, such as two teams; Yes is always long.
    let label = |pick: fn(&crate::models::OutcomeLabels) -> &str, default: &str| {
        display
            .outcome_labels
            .as_ref()
            .map_or_else(|| default.to_owned(), |labels| pick(labels).to_owned())
    };
    let mut rows = vec![
        ("Symbol", market.symbol.clone()),
        ("Event", display.event_description.clone()),
        ("Market", display.market_description.clone()),
        ("Yes outcome", label(|l| &l.long.extended, "Yes")),
        ("No outcome", label(|l| &l.short.extended, "No")),
        ("Mark price (Yes)", or_dash(market.mark_price.as_deref())),
        ("Best bid", or_dash(market.best_bid.as_deref())),
        ("Best ask", or_dash(market.best_ask.as_deref())),
        ("Volume 24h", volume(market)),
    ];
    // Every short has a long on the other side, so the two match, except in MECE
    // events, where a full set of Yes contracts can be backed by collateral instead.
    let (long, short) = (
        market.long_interest.as_deref(),
        market.short_interest.as_deref(),
    );
    if long == short {
        rows.push(("Open interest", or_dash(long)));
    } else {
        rows.push(("Long interest", or_dash(long)));
        rows.push(("Short interest", or_dash(short)));
    }
    rows.extend([
        ("Taker fee rate", market.taker_fee_rate.clone()),
        ("Maker rebate share", market.maker_rebate_share.clone()),
        ("Tick size min", market.tick_size_min.clone()),
        ("Tick significant figures", market.tick_sig_figs.to_string()),
        (
            "Expected resolution (UTC)",
            utc(&display.expected_resolution_time_ms),
        ),
    ]);
    if let Some(resolution) = &market.resolution {
        rows.push(("Resolution price", resolution.price.clone()));
        rows.push(("Resolved (UTC)", utc(&resolution.market_resolution_ts_ms)));
    }
    rows.push(("Rules", or_dash(market.rules_url.as_deref())));
    details(&rows)
}
