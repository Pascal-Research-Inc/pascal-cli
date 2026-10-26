//! Public account reads using the resolved owner; no credentials are required.

use crate::api::{Client, Raw};
use crate::error::CliError;
use crate::models::{
    Account, AccountHistoryTimeseries, Fill, Items, Page, PnlMovers, PositionHistory,
    PositionResolution, Transfer,
};
use crate::params::history::{
    OwnerParams, PnlMoversParams, PositionHistoryParams, ResolutionsParams, value_name,
};
use crate::params::{AccountParams, FillsParams, TransfersParams, require_owner};
use crate::response::Success;

pub type GetResult = Success<Raw<Account>>;
pub type FillsResult = Success<Raw<Page<Fill>>>;
pub type TransfersResult = Success<Raw<Page<Transfer>>>;
pub type PositionHistoryResult = Success<Raw<Page<PositionHistory>>>;
pub type ResolutionsResult = Success<Raw<Page<PositionResolution>>>;
pub type PnlResult = Success<Raw<Items<AccountHistoryTimeseries>>>;
pub type PnlMoversResult = Success<Raw<PnlMovers>>;

pub async fn position_history(
    client: &Client,
    params: &PositionHistoryParams,
) -> Result<PositionHistoryResult, CliError> {
    let owner = require_owner(params.owner.as_ref())?;
    let mut query = vec![
        ("limit", params.limit.to_string()),
        ("order_by", value_name(params.order_by)),
        ("sort_order", value_name(params.sort_order)),
    ];
    if let Some(symbols) = &params.symbols {
        query.push(("symbols", symbols.to_string()));
    }
    if let Some(cursor) = &params.before_cursor {
        query.push(("before_cursor", cursor.clone()));
    }
    Ok(Success::fetched(
        client
            .query(
                &format!("/api/v2/accounts/{owner}/position-instances"),
                &query,
            )
            .await?,
    ))
}

pub async fn resolutions(
    client: &Client,
    params: &ResolutionsParams,
) -> Result<ResolutionsResult, CliError> {
    let owner = require_owner(params.owner.as_ref())?;
    Ok(Success::fetched(
        client
            .query(
                &format!("/api/v1/accounts/{owner}/position-resolutions"),
                &params.pagination()?,
            )
            .await?,
    ))
}

pub async fn pnl(client: &Client, params: &OwnerParams) -> Result<PnlResult, CliError> {
    let owner = require_owner(params.owner.as_ref())?;
    Ok(Success::fetched(
        client
            .get(&format!("/api/v1/accounts/{owner}/history"))
            .await?,
    ))
}

pub async fn pnl_movers(
    client: &Client,
    params: &PnlMoversParams,
) -> Result<PnlMoversResult, CliError> {
    let owner = require_owner(params.owner.as_ref())?;
    let mut query = vec![
        ("window", value_name(params.window)),
        ("limit", params.limit.to_string()),
        ("order_by", value_name(params.order_by)),
        ("sort_order", value_name(params.sort_order)),
    ];
    if let Some(symbols) = &params.symbols {
        query.push(("symbols", symbols.to_string()));
    }
    Ok(Success::fetched(
        client
            .query(&format!("/api/v1/accounts/{owner}/pnl-movers"), &query)
            .await?,
    ))
}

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
