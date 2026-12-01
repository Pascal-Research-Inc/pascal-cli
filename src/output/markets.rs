//! Curated market views derived from the same results used by JSON and MCP.

use super::{details, or_dash, table, truncate, utc};
use crate::api::Raw;
use crate::models::Market;

fn volume(market: &Market) -> String {
    market
        .volume_24h()
        .map_or_else(|| "-".into(), |volume| volume.to_string())
}

pub(super) fn list(markets: &[Raw<Market>]) -> String {
    let rows = markets
        .iter()
        .map(|Raw { typed: market, .. }| {
            vec![
                truncate(&market.symbol, 32),
                truncate(&market.display_attributes.event_description, 30),
                truncate(&market.display_attributes.market_description, 20),
                or_dash(market.mark_price.as_deref()),
                or_dash(market.best_bid.as_deref()),
                or_dash(market.best_ask.as_deref()),
                volume(market),
            ]
        })
        .collect::<Vec<_>>();
    table(
        &[
            "SYMBOL",
            "EVENT",
            "MARKET",
            "MARK",
            "BID",
            "ASK",
            "VOLUME 24H",
        ],
        &rows,
    )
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
        ("Long interest", or_dash(market.long_interest.as_deref())),
        ("Short interest", or_dash(market.short_interest.as_deref())),
        ("Taker fee rate", market.taker_fee_rate.clone()),
        ("Maker rebate share", market.maker_rebate_share.clone()),
        ("Tick size min", market.tick_size_min.clone()),
        ("Tick significant figures", market.tick_sig_figs.to_string()),
        (
            "Expected resolution (UTC)",
            utc(&display.expected_resolution_time_ms),
        ),
    ];
    if let Some(resolution) = &market.resolution {
        rows.push(("Resolution price", resolution.price.clone()));
        rows.push(("Resolved (UTC)", utc(&resolution.market_resolution_ts_ms)));
    }
    rows.push(("Rules", or_dash(market.rules_url.as_deref())));
    details(&rows)
}
