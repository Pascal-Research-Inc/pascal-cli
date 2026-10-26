//! Public account reads using the resolved owner; no credentials are required.

use crate::api::{Client, Raw};
use crate::error::CliError;
use crate::models::{Account, Fill, Page, Transfer};
use crate::params::{AccountParams, FillsParams, TransfersParams, require_owner};
use crate::response::Success;

pub type GetResult = Success<Raw<Account>>;
pub type FillsResult = Success<Raw<Page<Fill>>>;
pub type TransfersResult = Success<Raw<Page<Transfer>>>;

pub async fn get(client: &Client, params: &AccountParams) -> Result<GetResult, CliError> {
    let owner = require_owner(params.owner.as_ref())?;
    let mut query = vec![("exclude_orders", params.exclude_orders.to_string())];
    if let Some(symbol) = &params.symbol {
        query.push(("symbol", symbol.to_string()));
    }
    Ok(Success::fetched(
        client
            .query(&format!("/api/v1/accounts/{owner}"), &query)
            .await?,
    ))
}

pub async fn fills(client: &Client, params: &FillsParams) -> Result<FillsResult, CliError> {
    let owner = require_owner(params.owner.as_ref())?;
    let mut query = params.pagination()?;
    if let Some(symbol) = &params.symbol {
        query.push(("symbols", symbol.to_string()));
    }
    Ok(Success::fetched(
        client
            .query(&format!("/api/v1/accounts/{owner}/fills"), &query)
            .await?,
    ))
}

pub async fn transfers(
    client: &Client,
    params: &TransfersParams,
) -> Result<TransfersResult, CliError> {
    let owner = require_owner(params.owner.as_ref())?;
    Ok(Success::fetched(
        client
            .query(
                &format!("/api/v1/accounts/{owner}/transfers"),
                &params.pagination()?,
            )
            .await?,
    ))
}
