//! Public account reads; no credentials or account selection state.

use crate::api::{Client, Raw};
use crate::error::CliError;
use crate::models::{Account, Fill, Page, Transfer};
use crate::params::{AccountParams, FillsParams, TransfersParams};
use crate::response::Success;

pub type GetResult = Success<Raw<Account>>;
pub type FillsResult = Success<Raw<Page<Fill>>>;
pub type TransfersResult = Success<Raw<Page<Transfer>>>;

pub async fn get(client: &Client, params: &AccountParams) -> Result<GetResult, CliError> {
    let mut query = vec![("exclude_orders", params.exclude_orders.to_string())];
    if let Some(symbol) = &params.symbol {
        query.push(("symbol", symbol.to_string()));
    }
    Ok(Success::fetched(
        client
            .query(&format!("/api/v1/accounts/{}", params.owner), &query)
            .await?,
    ))
}

pub async fn fills(client: &Client, params: &FillsParams) -> Result<FillsResult, CliError> {
    let mut query = params.pagination()?;
    if let Some(symbol) = &params.symbol {
        query.push(("symbols", symbol.to_string()));
    }
    Ok(Success::fetched(
        client
            .query(&format!("/api/v1/accounts/{}/fills", params.owner), &query)
            .await?,
    ))
}

pub async fn transfers(
    client: &Client,
    params: &TransfersParams,
) -> Result<TransfersResult, CliError> {
    Ok(Success::fetched(
        client
            .query(
                &format!("/api/v1/accounts/{}/transfers", params.owner),
                &params.pagination()?,
            )
            .await?,
    ))
}
