//! Typed market operations. Rendering and process behavior belong to adapters.

use std::cmp::Reverse;

use serde::Serialize;

use crate::api::{Client, Raw};
use crate::error::{Category, CliError};
use crate::models::Market;
use crate::params::{MarketGetParams, MarketListParams, MarketSort};
use crate::response::Success;

pub type ListResult = Success<Vec<Raw<Market>>>;
pub type GetResult = Success<Raw<Market>>;

pub async fn list(client: &Client, params: &MarketListParams) -> Result<ListResult, CliError> {
    let fetched = client.get::<Vec<Raw<Market>>>("/api/v1/markets").await?;
    let mut markets = fetched.data;
    markets.sort_by_cached_key(|Raw { typed: market, .. }| {
        let volume = match params.sort {
            MarketSort::Volume => market.volume_24h(),
            MarketSort::Symbol => None,
        };
        (Reverse(volume), market.symbol.clone())
    });
    let total = markets.len();
    markets.truncate(params.limit.get() as usize);
    let truncated = markets.len() < total;
    let mut result = Success::new(markets);
    result.meta.freshness = fetched.freshness;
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
    let mut result = Success::new(market);
    result.meta.freshness = fetched.freshness;
    Ok(result)
}
