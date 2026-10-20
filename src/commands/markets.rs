//! Market reads. Search, books, trades, and candles follow the list/get pattern.
//! Keep API decoding separate from the fields the CLI presents.

use std::cmp::Reverse;

use serde_json::{Map, Value, json};

use crate::api::Client;
use crate::cli::{MarketGetArgs, MarketListArgs, MarketSort};
use crate::error::{Category, CliError};
use crate::output::{Fields, Success};

// Explicit selectors form the CLI contract; `all` also retains new API fields.
const FIELDS: &[&str] = &[
    "symbol",
    "event_description",
    "market_description",
    "volume_24h",
    "mark_price",
    "best_bid",
    "best_ask",
    "taker_fee_rate",
    "maker_rebate_share",
    "tick_size_min",
    "tick_sig_figs",
    "display_attributes",
    "listing_ts_ms",
    "rules_url",
    "stats",
    "open_interest",
    "long_interest",
    "short_interest",
    "resolution",
];

fn volume_24h(market: &Map<String, Value>) -> Option<u128> {
    let stats = market.get("stats")?.get("last_24h")?;
    let buy = stats
        .get("taker_buy_volume")?
        .as_str()?
        .parse::<u64>()
        .ok()?;
    let sell = stats
        .get("taker_sell_volume")?
        .as_str()?
        .parse::<u64>()
        .ok()?;
    // Widen before adding so even two maximum u64 counts remain exact.
    Some(u128::from(buy) + u128::from(sell))
}

fn with_summary(mut market: Map<String, Value>) -> Map<String, Value> {
    for field in ["event_description", "market_description"] {
        let description = market
            .get("display_attributes")
            .and_then(|attributes| attributes.get(field))
            .cloned()
            .unwrap_or(Value::Null);
        market.insert(field.into(), description);
    }
    let volume = volume_24h(&market).map(|volume| volume.to_string());
    market.insert("volume_24h".into(), json!(volume));
    market
}

pub async fn list(client: &Client, args: &MarketListArgs) -> Result<Success, CliError> {
    let fields = Fields::parse(&args.fields, FIELDS)?;
    let mut fetched = client
        .get::<Vec<Map<String, Value>>>("/api/v1/markets")
        .await?;
    // Rank the complete response before limiting or projecting away sort fields.
    fetched.data.sort_by_cached_key(|market| {
        let volume = match args.sort {
            MarketSort::Volume => volume_24h(market),
            MarketSort::Symbol => None,
        };
        (
            Reverse(volume),
            market
                .get("symbol")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned(),
        )
    });
    let total = fetched.data.len();
    fetched.data.truncate(args.limit as usize);
    let truncated = fetched.data.len() < total;
    let data = fetched
        .data
        .into_iter()
        .map(|market| Value::Object(fields.project(with_summary(market))))
        .collect();
    let mut success = Success::new(data);
    success.meta.freshness = fetched.freshness;
    success.meta.total = Some(total);
    success.meta.truncated = Some(truncated);
    Ok(success)
}

pub async fn get(client: &Client, args: &MarketGetArgs) -> Result<Success, CliError> {
    let fields = Fields::parse(&args.fields, FIELDS)?;
    let symbol = args.symbol.trim().to_ascii_uppercase();
    if !symbol.split_once('.').is_some_and(|(event, market)| {
        !event.is_empty() && !market.is_empty() && !market.contains('.')
    }) {
        return Err(CliError::usage(
            "Market symbol must be EVENT.MARKET with exactly one dot and nonempty parts.",
        ));
    }
    // Exact-symbol search includes resolved markets, unlike the unresolved list.
    let fetched = client
        .post::<Vec<Map<String, Value>>>("/api/v1/markets/search", &json!({ "symbols": [&symbol] }))
        .await?;
    let market = fetched
        .data
        .into_iter()
        .find(|market| market.get("symbol").and_then(Value::as_str) == Some(symbol.as_str()))
        .ok_or_else(|| {
            CliError::new(
                Category::NotFound,
                "SYMBOL_NOT_FOUND",
                format!("Market not found: {symbol}"),
            )
        })?;
    let mut success = Success::new(fields.project(with_summary(market)).into());
    success.meta.freshness = fetched.freshness;
    Ok(success)
}
