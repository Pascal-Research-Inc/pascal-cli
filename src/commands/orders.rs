//! Signed, single-item order writes. Unknown outcomes are never automatically retried.

use std::time::{SystemTime, UNIX_EPOCH};

use schemars::JsonSchema;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

use super::CommandResult;
use crate::{
    api::{Client, Raw},
    cli::OrderCommand,
    credentials::Credentials,
    error::{Category, CliError},
    models::{Cancellation, Order, Placement},
    params::orders::PlaceParams,
    response::Success,
    signing,
};

pub type PlaceResult = Success<Raw<Placement>>;
pub type CancelResult = Success<Raw<Order>>;
pub type CancelAllResult = Success<Raw<Cancellation>>;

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
    let timestamp = u64::try_from(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|_| {
                CliError::new(
                    Category::Internal,
                    "CLOCK",
                    "system clock is before the Unix epoch",
                )
            })?
            .as_millis(),
    )
    .map_err(|_| CliError::new(Category::Internal, "CLOCK", "timestamp overflow"))?;
    let request = signing::sign(credentials, command, timestamp)?;
    match command {
        OrderCommand::Buy(_) | OrderCommand::Sell(_) | OrderCommand::Place(_) => {
            send(client, &request)
                .await
                .map(|r| CommandResult::OrderPlace(Box::new(r)))
        }
        OrderCommand::Cancel(_) => send(client, &request)
            .await
            .map(|r| CommandResult::OrderCancel(Box::new(r))),
        OrderCommand::CancelAll(_) => send(client, &request)
            .await
            .map(|r| CommandResult::OrderCancelAll(Box::new(r))),
    }
}

async fn send<T: DeserializeOwned>(
    client: &Client,
    request: &signing::SignedRequest,
) -> Result<Success<T>, CliError> {
    match client.write(request.path, &request.body).await {
        Ok(fetched) => Ok(Success::fetched(fetched)),
        Err(mut error) => {
            let mut details = request.reference.clone();
            // A missing or untrustworthy acknowledgement cannot establish whether a write applied.
            if matches!(error.category, Category::Network | Category::Unavailable)
                || error.code.starts_with("HTTP_")
                || error.code == "INVALID_RESPONSE"
            {
                details["cause_code"] = error.code.clone().into();
                error.category = Category::UnknownOutcome;
                error.code = "WRITE_OUTCOME_UNKNOWN".into();
                error.message = "The write may have applied. Inspect account orders and fills using the request details before submitting another write; absence from one cached snapshot is not proof of rejection.".into();
            }
            error.retryable = false;
            error.details = Some(Box::new(details));
            Err(error)
        }
    }
}
