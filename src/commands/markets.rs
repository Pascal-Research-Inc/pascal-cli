//! Typed market operations. Rendering and process behavior belong to adapters.

use std::cmp::Reverse;
use std::collections::BTreeMap;
use std::time::{SystemTime, UNIX_EPOCH};

use clap::ValueEnum;
use serde::{Deserialize, Serialize};

use crate::api::{Client, Fetched, Raw};
use crate::error::{Category, CliError};
use crate::models::{Book, Candle, Market, Page, Trade};
use crate::params::{
    CandleParams, MarketGetParams, MarketListParams, MarketSearchParams, MarketSort, TradesParams,
};
use crate::response::Success;

pub type ListResult = Success<Vec<Raw<Market>>>;
pub type GetResult = Success<Raw<Market>>;
pub type BookResult = Success<Raw<Book>>;
pub type TradesResult = Success<Raw<Page<Trade>>>;
pub type CandlesResult = Success<Vec<Raw<Candle>>>;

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
    let end = match params.end_time_ms {
        Some(end) => end,
        None => u64::try_from(
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_err(|e| CliError::new(Category::Internal, "CLOCK", e.to_string()))?
                .as_millis(),
        )
        .map_err(|e| CliError::new(Category::Internal, "CLOCK", e.to_string()))?,
    };
    let interval = params.interval.to_possible_value().expect("named interval");
    let query = [
        ("symbol", params.symbol.to_string()),
        ("interval", interval.get_name().into()),
        ("end_time_ms", end.to_string()),
        ("count_back", params.limit.to_string()),
    ];
    Ok(Success::fetched(
        client.query("/api/v1/trade-candles", &query).await?,
    ))
}
