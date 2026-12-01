//! Signed, single-item order writes, and public order lookups. Unknown outcomes are
//! never automatically retried.

use std::time::{SystemTime, UNIX_EPOCH};

use futures_util::future::join_all;
use schemars::JsonSchema;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use super::CommandResult;
use crate::{
    api::{Client, Fetched, Raw},
    cli::OrderCommand,
    credentials::Credentials,
    error::{Category, CliError},
    models::{Account, Cancellation, Fill, Order, Page, Placement},
    params::orders::{
        BatchParams, CancelAllParams, MASS_CANCEL_LIMIT, OrderId, OrderListParams,
        OrderStatusParams, OutcomeParams, PlaceParams,
    },
    params::{Owner, Symbol, require_owner},
    response::{Failure, Item, Success},
    signing::{self, SignedRequest},
};

pub type PlaceResult = Success<Raw<Placement>>;
pub type CancelResult = Success<Raw<Order>>;
pub type CancelAllResult = Success<CancelAllData>;
pub type ListResult = Success<Raw<Vec<Order>>>;
pub type BatchResult = Success<BatchData>;

/// Each item's own response, in request order: what that order would have returned
/// alone. meta.failed counts the failed items.
#[derive(Serialize, JsonSchema)]
#[serde(untagged)]
pub enum BatchData {
    Placements(Vec<Item<Raw<Placement>>>),
    Cancels(Vec<Item<Raw<Order>>>),
}

impl BatchData {
    pub fn failed(&self) -> usize {
        match self {
            Self::Placements(items) => Item::failed(items),
            Self::Cancels(items) => Item::failed(items),
        }
    }

    pub fn exit_code(&self) -> u8 {
        match self {
            Self::Placements(items) => Item::exit_code(items),
            Self::Cancels(items) => Item::exit_code(items),
        }
    }
}

/// Orders cancelled in one market, or in every market with open orders.
#[derive(Serialize, JsonSchema)]
#[serde(untagged)]
pub enum CancelAllData {
    /// The orders that were resting in the one market.
    Market(Raw<Cancellation>),
    /// One response per market that had open orders, like order batch items;
    /// meta.failed counts the failed markets.
    AllMarkets(Vec<Item<Raw<Cancellation>>>),
}

/// Dry-run data: one preview, or one per item for order batch.
#[derive(JsonSchema)]
#[serde(untagged)]
pub enum PreviewData {
    One(Preview),
    Batch(Vec<Preview>),
}
pub type StatusResult = Success<OrderStatus>;

/// Fills checked by `order status`: the newest page, at the API's largest size.
const STATUS_FILLS: u32 = 500;

/// Where one order stands. Pascal has no endpoint for looking up an order, so this
/// combines the account snapshot's open orders with the newest page of fills.
#[derive(Serialize, JsonSchema)]
pub struct OrderStatus {
    /// open: resting on the book. closed: no longer open, with fills. not_found:
    /// neither open nor in the newest fills, which does not prove it was rejected.
    pub status: State,
    /// The open order; present when status is open.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub order: Option<Raw<Order>>,
    /// Contracts filled: the open order's total, otherwise the sum of matching fills.
    pub filled_contracts: String,
    /// Matching fills from the newest page, newest first.
    pub fills: Vec<Raw<Fill>>,
    /// Exchange order IDs of the matching fills; more than one means the client order ID was reused.
    pub order_ids: Vec<String>,
    /// Present when older fills exist; continue with account fills --before-cursor.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_cursor: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum State {
    Open,
    Closed,
    NotFound,
}

pub async fn list(client: &Client, params: &OrderListParams) -> Result<ListResult, CliError> {
    let fetched = snapshot(client, params.owner.as_ref(), params.symbol.as_ref()).await?;
    let Raw { mut json, typed } = fetched.data;
    Ok(Success::fetched(Fetched {
        data: Raw {
            json: json["orders"].take(),
            typed: typed.orders,
        },
        freshness: fetched.freshness,
    }))
}

pub async fn status(client: &Client, params: &OrderStatusParams) -> Result<StatusResult, CliError> {
    params.validate()?;
    let owner = require_owner(params.owner.as_ref())?;
    let mut query = vec![("limit", STATUS_FILLS.to_string())];
    if let Some(symbol) = &params.symbol {
        query.push(("symbols", symbol.to_string()));
    }
    let fills_path = format!("/api/v1/accounts/{owner}/fills");
    let (account, fills) = tokio::try_join!(
        snapshot(client, Some(owner), params.symbol.as_ref()),
        client.query::<Raw<Page<Fill>>>(&fills_path, &query),
    )?;
    let client_id = params.client_order_id.as_ref().map(OrderId::as_str);
    let order_id = params.order_id.as_ref().map(OrderId::as_str);
    let Raw { mut json, typed } = account.data;
    let order = split(json["orders"].take(), typed.orders)
        .into_iter()
        .find(|o| {
            client_id == Some(o.typed.client_order_id.as_str())
                || order_id == Some(o.typed.id.as_str())
        });
    // An open order's fills match its exchange ID, which is never reused.
    let exchange_id = order
        .as_ref()
        .map(|o| o.typed.id.clone())
        .or(order_id.map(str::to_owned));
    let Raw { mut json, typed } = fills.data;
    let fills: Vec<_> = split(json["items"].take(), typed.items)
        .into_iter()
        .filter(|f| match &exchange_id {
            Some(id) => &f.typed.order_id == id,
            None => client_id == Some(f.typed.client_order_id.as_str()),
        })
        .collect();
    let mut order_ids = Vec::new();
    for fill in &fills {
        if !order_ids.contains(&fill.typed.order_id) {
            order_ids.push(fill.typed.order_id.clone());
        }
    }
    let filled_contracts = match &order {
        Some(order) => order.typed.size_filled.clone(),
        None => fills
            .iter()
            .map(|f| f.typed.fill_size.parse::<u128>().unwrap_or_default())
            .sum::<u128>()
            .to_string(),
    };
    let status = match (&order, fills.is_empty()) {
        (Some(_), _) => State::Open,
        (None, false) => State::Closed,
        (None, true) => State::NotFound,
    };
    Ok(Success::fetched(Fetched {
        data: OrderStatus {
            status,
            order,
            filled_contracts,
            fills,
            order_ids,
            next_cursor: typed.next_cursor,
        },
        freshness: account.freshness,
    }))
}

async fn snapshot(
    client: &Client,
    owner: Option<&Owner>,
    symbol: Option<&Symbol>,
) -> Result<Fetched<Raw<Account>>, CliError> {
    let owner = require_owner(owner)?;
    let query: Vec<_> = symbol
        .map(|s| ("symbol", s.to_string()))
        .into_iter()
        .collect();
    client
        .query(&format!("/api/v1/accounts/{owner}"), &query)
        .await
}

/// Pair each raw JSON item with its typed view.
fn split<T>(json: Value, typed: Vec<T>) -> Vec<Raw<T>> {
    let Value::Array(items) = json else {
        return Vec::new();
    };
    items
        .into_iter()
        .zip(typed)
        .map(|(json, typed)| Raw { json, typed })
        .collect()
}

/// The command that shows whether an uncertain write applied.
fn check_command(command: &OrderCommand, owner: &Owner) -> String {
    let id = |id: &Option<OrderId>| id.as_ref().map_or("", OrderId::as_str).to_owned();
    let lookup = match command {
        OrderCommand::Buy(OutcomeParams {
            client_order_id,
            symbol,
            ..
        })
        | OrderCommand::Sell(OutcomeParams {
            client_order_id,
            symbol,
            ..
        })
        | OrderCommand::Place(PlaceParams {
            client_order_id,
            symbol,
            ..
        }) => format!(
            "status --client-order-id {} --symbol {symbol}",
            id(client_order_id)
        ),
        OrderCommand::Cancel(p) => match &p.order_id {
            Some(order_id) => format!("status --order-id {order_id}"),
            None => format!("status --client-order-id {}", id(&p.client_order_id)),
        },
        OrderCommand::CancelAll(p) => match &p.symbol {
            Some(symbol) => format!("list --symbol {symbol}"),
            None => "list".into(),
        },
    };
    format!("pascal order {lookup} --owner {owner}")
}

/// Locally validated order parameters. This does not establish exchange acceptance.
#[derive(Serialize, JsonSchema)]
pub struct Preview {
    /// Always true; this operation has not been signed or submitted.
    #[schemars(extend("const" = true))]
    dry_run: bool,
    /// Normalized order inputs, including the resolved owner.
    #[schemars(with = "OrderCommand")]
    pub operation: Value,
    /// The bid or ask a buy or sell is sent as; absent for other operations.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Option<PlaceParams>")]
    pub exchange_order: Option<Value>,
}

pub fn preview(command: &OrderCommand) -> Result<Success<Preview>, CliError> {
    command.validate()?;
    Ok(Success::new(Preview {
        dry_run: true,
        operation: serde_json::to_value(command).expect("order parameters"),
        exchange_order: command
            .exchange_order()
            .map(|order| serde_json::to_value(order).expect("exchange order")),
    }))
}

pub async fn execute(
    client: &Client,
    credentials: &Credentials,
    command: &OrderCommand,
) -> Result<CommandResult, CliError> {
    command.validate()?;
    if let OrderCommand::CancelAll(params) = command
        && params.all_markets
    {
        return cancel_all_markets(client, credentials, params)
            .await
            .map(|r| CommandResult::OrderCancelAll(Box::new(r)));
    }
    let request = signing::sign(credentials, command, now_ms()?)?;
    let check = check_command(command, &credentials.owner);
    match command {
        OrderCommand::Buy(_) | OrderCommand::Sell(_) | OrderCommand::Place(_) => {
            send(client, &request, check)
                .await
                .map(|r| CommandResult::OrderPlace(Box::new(r)))
        }
        OrderCommand::Cancel(_) => send(client, &request, check)
            .await
            .map(|r| CommandResult::OrderCancel(Box::new(r))),
        OrderCommand::CancelAll(_) => send(client, &request, check)
            .await
            .map(|r| CommandResult::OrderCancelAll(Box::new(r.map(CancelAllData::Market)))),
    }
}

/// The kill switch. Pascal cancels one market per mass cancel, so this cancels every
/// market with open orders in the account snapshot, 10 markets per request, with the
/// requests sent together. Each market reports its own result, so a failed request
/// never hides the markets that were cancelled.
async fn cancel_all_markets(
    client: &Client,
    credentials: &Credentials,
    params: &CancelAllParams,
) -> Result<CancelAllResult, CliError> {
    let snapshot = snapshot(client, Some(&credentials.owner), None).await?;
    let mut symbols: Vec<&str> = Vec::new();
    for order in &snapshot.data.typed.orders {
        if !symbols.contains(&order.symbol.as_str()) {
            symbols.push(&order.symbol);
        }
    }
    let timestamp = now_ms()?;
    let mut requests = Vec::new();
    let mut checks = Vec::new();
    for symbol in symbols {
        let symbol = symbol.parse().map_err(|_| {
            CliError::new(
                Category::Api,
                "INVALID_RESPONSE",
                "invalid symbol in account orders",
            )
        })?;
        let market = OrderCommand::CancelAll(params.market(symbol));
        requests.push(signing::sign(credentials, &market, timestamp)?);
        checks.push(check_command(&market, &credentials.owner));
    }
    let sent = requests
        .chunks(MASS_CANCEL_LIMIT)
        .zip(checks.chunks(MASS_CANCEL_LIMIT))
        .map(|(requests, checks)| send_items(client, requests, checks));
    let items: Vec<_> = join_all(sent).await.into_iter().flatten().collect();
    let failed = Item::failed(&items);
    let mut result = Success::fetched(Fetched {
        data: CancelAllData::AllMarkets(items),
        freshness: snapshot.freshness,
    });
    result.meta.failed = Some(failed);
    Ok(result)
}

/// Sign every item with one timestamp and send them in a single request. Each item
/// succeeds or fails on its own; failures never stop the other items.
pub async fn execute_batch(
    client: &Client,
    credentials: &Credentials,
    batch: &BatchParams,
) -> Result<BatchResult, CliError> {
    let timestamp = now_ms()?;
    let requests = batch
        .orders
        .iter()
        .map(|order| signing::sign(credentials, order, timestamp))
        .collect::<Result<Vec<_>, _>>()?;
    let checks: Vec<_> = batch
        .orders
        .iter()
        .map(|order| check_command(order, &credentials.owner))
        .collect();
    let data = if batch.orders.cancels() {
        BatchData::Cancels(send_batch(client, &requests, &checks).await?)
    } else {
        BatchData::Placements(send_batch(client, &requests, &checks).await?)
    };
    let mut result = Success::new(data);
    result.meta.failed = Some(result.data.failed());
    Ok(result)
}

pub fn preview_batch(batch: &BatchParams) -> Result<Success<Vec<Preview>>, CliError> {
    batch
        .orders
        .iter()
        .map(|order| preview(order).map(|preview| preview.data))
        .collect::<Result<_, _>>()
        .map(Success::new)
}

fn now_ms() -> Result<u64, CliError> {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|elapsed| u64::try_from(elapsed.as_millis()).ok())
        .ok_or_else(|| CliError::new(Category::Internal, "CLOCK", "invalid system clock"))
}

async fn send<T: DeserializeOwned>(
    client: &Client,
    request: &SignedRequest,
    check: String,
) -> Result<Success<T>, CliError> {
    client
        .write(request.path, &request.body)
        .await
        .map(Success::fetched)
        .map_err(|error| write_error(error, &request.reference, &check))
}

/// Send signed items together. All items share one endpoint, which the batch
/// validation guarantees.
async fn send_batch<T: DeserializeOwned>(
    client: &Client,
    requests: &[SignedRequest],
    checks: &[String],
) -> Result<Vec<Item<T>>, CliError> {
    let path = requests[0].path;
    let body = Value::Array(requests.iter().map(|r| r.body[0].clone()).collect());
    match client.write_batch(path, &body).await {
        Ok(results) => Ok(items(results, requests, checks)),
        // The request itself failed, so every item shares one outcome.
        Err(mut error) => {
            let unknown = uncertain(&error);
            let items: Vec<_> = requests
                .iter()
                .zip(checks)
                .map(|(request, check)| {
                    let mut item = json!({"parameters": request.reference["parameters"]});
                    if unknown {
                        item["check_command"] = check.as_str().into();
                    }
                    item
                })
                .collect();
            let first = &requests[0].reference;
            let mut details = json!({"operation": path, "owner": first["owner"],
                "client_ts_ms": first["client_ts_ms"], "recv_window_ms": first["recv_window_ms"],
                "items": items});
            if unknown {
                mark_unknown(&mut error, &mut details);
            }
            error.retryable = false;
            error.details = Some(Box::new(details));
            Err(error)
        }
    }
}

/// Send one request of items, reporting a failed request as each item's own failure.
async fn send_items<T: DeserializeOwned>(
    client: &Client,
    requests: &[SignedRequest],
    checks: &[String],
) -> Vec<Item<T>> {
    let body = Value::Array(requests.iter().map(|r| r.body[0].clone()).collect());
    match client.write_batch(requests[0].path, &body).await {
        Ok(results) => items(results, requests, checks),
        Err(error) => requests
            .iter()
            .zip(checks)
            .map(|(request, check)| {
                Item::Failure(Failure::owned(write_error(
                    error.clone(),
                    &request.reference,
                    check,
                )))
            })
            .collect(),
    }
}

fn items<T>(
    results: Vec<Result<Fetched<T>, CliError>>,
    requests: &[SignedRequest],
    checks: &[String],
) -> Vec<Item<T>> {
    results
        .into_iter()
        .zip(requests.iter().zip(checks))
        .map(|(result, (request, check))| match result {
            Ok(fetched) => Item::Success(Success::fetched(fetched)),
            Err(error) => Item::Failure(Failure::owned(write_error(
                error,
                &request.reference,
                check,
            ))),
        })
        .collect()
}

/// Attach a failed write's public request details. A write that may have applied
/// becomes WRITE_OUTCOME_UNKNOWN and names the command that checks it.
fn write_error(mut error: CliError, reference: &Value, check: &str) -> CliError {
    let mut details = reference.clone();
    if uncertain(&error) {
        details["check_command"] = check.into();
        mark_unknown(&mut error, &mut details);
    }
    error.retryable = false;
    error.details = Some(Box::new(details));
    error
}

/// A missing or untrustworthy acknowledgement cannot establish whether a write applied.
fn uncertain(error: &CliError) -> bool {
    matches!(error.category, Category::Network | Category::Unavailable)
        || error.code.starts_with("HTTP_")
        || error.code == "INVALID_RESPONSE"
}

fn mark_unknown(error: &mut CliError, details: &mut Value) {
    details["cause_code"] = error.code.clone().into();
    error.category = Category::UnknownOutcome;
    error.code = "WRITE_OUTCOME_UNKNOWN".into();
    error.message = "The write may have applied. Check it with details.check_command before any other write; an order missing from one snapshot is not proof it was rejected.".into();
    error.exit_code = 5;
}
