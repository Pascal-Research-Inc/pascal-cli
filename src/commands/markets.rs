//! Typed market operations. Rendering and process behavior belong to adapters.

use std::cmp::Reverse;
use std::collections::BTreeMap;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::api::{Client, Fetched, Raw};
use crate::error::{Category, CliError};
use crate::models::{
    BatchMarkPriceCandles, BatchTrades, Book, Candle, Items, MarkPriceCandle, Market, Page, Trade,
};
use crate::params::history::{
    BatchCandlesParams, BatchTradesParams, ResolvedMarketsParams, value_name,
};
use crate::params::{
    CandleParams, Interval, MarketEventParams, MarketGetParams, MarketListParams,
    MarketSearchParams, MarketSort, TradesParams,
};
use crate::response::Success;

pub type ListResult = Success<Vec<Raw<Market>>>;
pub type GetResult = Success<Raw<Market>>;
pub type BookResult = Success<Raw<Book>>;
pub type TradesResult = Success<Raw<Page<Trade>>>;
pub type CandlesResult = Success<Vec<Raw<Candle>>>;
pub type MarkPriceCandlesResult = Success<Vec<Raw<MarkPriceCandle>>>;
pub type BatchCandlesResult = Success<Raw<Items<BatchMarkPriceCandles>>>;
pub type BatchTradesResult = Success<Raw<Items<BatchTrades>>>;

pub async fn resolved(
    client: &Client,
    params: &ResolvedMarketsParams,
) -> Result<ListResult, CliError> {
    Ok(Success::fetched(
        client
            .query(
                "/api/v1/markets/resolved",
                &[
                    ("lookback", value_name(params.lookback)),
                    ("order_by", value_name(params.order_by)),
                    ("limit", u32::from(params.limit).to_string()),
                ],
            )
            .await?,
    ))
}

pub async fn mark_price_candles(
    client: &Client,
    params: &CandleParams,
) -> Result<MarkPriceCandlesResult, CliError> {
    let mut query = candle_range(
        params.interval,
        params.end_time_ms,
        params.start_time_ms,
        params.limit.to_string(),
    )?;
    query.push(("symbol", params.symbol.to_string()));
    Ok(Success::fetched(
        client.query("/api/v1/mark-price-candles", &query).await?,
    ))
}

pub async fn mark_price_candles_batch(
    client: &Client,
    params: &BatchCandlesParams,
) -> Result<BatchCandlesResult, CliError> {
    let mut query = candle_range(
        params.interval,
        params.end_time_ms,
        params.start_time_ms,
        params.limit.to_string(),
    )?;
    query.push(("symbols", params.symbols.to_string()));
    Ok(Success::fetched(
        client
            .query("/api/v1/mark-price-candles/batch", &query)
            .await?,
    ))
}

pub async fn trades_batch(
    client: &Client,
    params: &BatchTradesParams,
) -> Result<BatchTradesResult, CliError> {
    Ok(Success::fetched(
        client
            .query(
                "/api/v1/trades/batch",
                &[
                    ("symbols", params.symbols.to_string()),
                    ("limit", params.limit.to_string()),
                ],
            )
            .await?,
    ))
}

pub async fn list(client: &Client, params: &MarketListParams) -> Result<ListResult, CliError> {
    let mut fetched = client.get::<Vec<Raw<Market>>>("/api/v1/markets").await?;
    fetched
        .data
        .sort_by_cached_key(|Raw { typed: market, .. }| {
            let volume = match params.sort {
                MarketSort::Volume => market.volume_24h(),
                MarketSort::Symbol => None,
            };
            (Reverse(volume), market.symbol.clone())
        });
    let total = fetched.data.len();
    fetched.data.truncate(params.limit.get() as usize);
    let truncated = fetched.data.len() < total;
    let mut result = Success::fetched(fetched);
    result.meta.total = Some(total);
    result.meta.truncated = Some(truncated);
    Ok(result)
}

pub async fn get(client: &Client, params: &MarketGetParams) -> Result<GetResult, CliError> {
    #[derive(Serialize)]
    struct Search<'a> {
        symbols: [&'a str; 1],
    }
    // Exact-symbol search includes resolved markets, unlike the list endpoint.
    let fetched = client
        .post::<Vec<Raw<Market>>>(
            "/api/v1/markets/search",
            &Search {
                symbols: [params.symbol.as_str()],
            },
        )
        .await?;
    let market = fetched
        .data
        .into_iter()
        .find(|market| market.typed.symbol == params.symbol.as_str())
        .ok_or_else(|| {
            CliError::new(
                Category::NotFound,
                "SYMBOL_NOT_FOUND",
                format!("Market not found: {}", params.symbol),
            )
        })?;
    Ok(Success::fetched(Fetched {
        data: market,
        freshness: fetched.freshness,
    }))
}

/// Every market in one event, including resolved markets, ordered by symbol.
pub async fn event(client: &Client, params: &MarketEventParams) -> Result<ListResult, CliError> {
    #[derive(Serialize)]
    struct Search<'a> {
        events: [&'a str; 1],
    }
    let fetched = client
        .post::<Vec<Raw<Market>>>(
            "/api/v1/markets/search",
            &Search {
                events: [params.event.as_str()],
            },
        )
        .await?;
    if fetched.data.is_empty() {
        return Err(CliError::new(
            Category::NotFound,
            "EVENT_NOT_FOUND",
            format!("No markets found for event {}", params.event),
        ));
    }
    Ok(Success::fetched(fetched))
}

pub async fn search(client: &Client, params: &MarketSearchParams) -> Result<ListResult, CliError> {
    Ok(Success::fetched(
        client.post("/api/v1/markets/text-search", params).await?,
    ))
}

pub async fn book(client: &Client, params: &MarketGetParams) -> Result<BookResult, CliError> {
    #[derive(Deserialize)]
    struct Books {
        books: BTreeMap<String, Raw<Book>>,
    }
    let mut fetched = client
        .query::<Books>("/api/v1/books", &[("symbols", params.symbol.as_str())])
        .await?;
    let book = fetched
        .data
        .books
        .remove(params.symbol.as_str())
        .ok_or_else(|| {
            CliError::new(
                Category::NotFound,
                "SYMBOL_NOT_FOUND",
                format!("Market not found: {}", params.symbol),
            )
        })?;
    Ok(Success::fetched(Fetched {
        data: book,
        freshness: fetched.freshness,
    }))
}

pub async fn trades(client: &Client, params: &TradesParams) -> Result<TradesResult, CliError> {
    let mut query = params.pagination()?;
    query.push(("symbols", params.symbol.to_string()));
    Ok(Success::fetched(
        client.query("/api/v1/trades", &query).await?,
    ))
}

pub async fn candles(client: &Client, params: &CandleParams) -> Result<CandlesResult, CliError> {
    let mut query = candle_range(
        params.interval,
        params.end_time_ms,
        params.start_time_ms,
        params.limit.to_string(),
    )?;
    query.push(("symbol", params.symbol.to_string()));
    Ok(Success::fetched(
        client.query("/api/v1/trade-candles", &query).await?,
    ))
}

fn candle_range(
    interval: Interval,
    end: Option<u64>,
    start: Option<u64>,
    limit: String,
) -> Result<Vec<(&'static str, String)>, CliError> {
    let end = match end {
        Some(end) => end,
        None => u64::try_from(
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_err(|e| CliError::new(Category::Internal, "CLOCK", e.to_string()))?
                .as_millis(),
        )
        .map_err(|e| CliError::new(Category::Internal, "CLOCK", e.to_string()))?,
    };
    if start.is_some_and(|start| start >= end) {
        return Err(CliError::usage(
            "--start-time-ms must be before --end-time-ms",
        ));
    }
    let mut query = vec![
        ("interval", value_name(interval)),
        ("end_time_ms", end.to_string()),
    ];
    if let Some(start) = start {
        query.push(("start_time_ms", start.to_string()));
    } else {
        query.push(("count_back", limit));
    }
    Ok(query)
}
