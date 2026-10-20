//! Market reads. Search, books, trades, and candles follow the list/get pattern.
//! Keep API decoding separate from the fields the CLI presents.

use serde_json::{Map, Value, json};

use crate::api::Client;
use crate::cli::{MarketsGetArgs, MarketsListArgs};
use crate::error::{Category, CliError};
use crate::output::{Fields, Success};

// Explicit selectors form the CLI contract; `all` also retains new API fields.
const FIELDS: &[&str] = &[
    "symbol",
    "market_description",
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

fn with_description(mut market: Map<String, Value>) -> Map<String, Value> {
    let description = market
        .get("display_attributes")
        .and_then(|attributes| attributes.get("market_description"))
        .cloned()
        .unwrap_or(Value::Null);
    market.insert("market_description".into(), description);
    market
}

pub async fn list(client: &Client, args: &MarketsListArgs) -> Result<Success, CliError> {
    let fields = Fields::parse(&args.fields, FIELDS)?;
    let mut fetched = client
        .get::<Vec<Map<String, Value>>>("/api/v1/markets")
        .await?;
    // This endpoint returns the whole list in symbol order; --limit bounds output.
    let total = fetched.data.len();
    fetched.data.truncate(args.limit as usize);
    let truncated = fetched.data.len() < total;
    let data = fetched
        .data
        .into_iter()
        .map(|market| Value::Object(fields.project(with_description(market))))
        .collect();
    let mut success = Success::new(data);
    success.meta.freshness = fetched.freshness;
    success.meta.total = Some(total);
    success.meta.truncated = Some(truncated);
    Ok(success)
}

pub async fn get(client: &Client, args: &MarketsGetArgs) -> Result<Success, CliError> {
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
    let mut success = Success::new(fields.project(with_description(market)).into());
    success.meta.freshness = fetched.freshness;
    Ok(success)
}
