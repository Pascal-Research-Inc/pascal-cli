//! Explicit public-API verification of the configured local trading identity.

use std::time::{SystemTime, UNIX_EPOCH};

use schemars::JsonSchema;
use serde::Serialize;

use crate::{
    api::{Client, Fetched, Raw},
    credentials::Credentials,
    error::{Category, CliError},
    models::TradingKey,
    params::Owner,
    response::Success,
};

/// The owner and matching active-key record at the time of this check.
#[derive(Serialize, JsonSchema)]
pub struct CheckedIdentity {
    /// Configured account owner's public key.
    pub owner: Owner,
    /// Matching public trading-key record, including its expiration.
    pub key: Raw<TradingKey>,
}

pub type CheckResult = Success<CheckedIdentity>;

pub async fn check(client: &Client, credentials: &Credentials) -> Result<CheckResult, CliError> {
    let signer = credentials.identity().signer;
    let fetched = client
        .get::<Vec<Raw<TradingKey>>>(&format!(
            "/api/v1/accounts/{}/trading-keys",
            credentials.owner
        ))
        .await?;
    let key = fetched
        .data
        .into_iter()
        .find(|key| key.typed.trading_key == signer)
        .ok_or_else(|| {
            CliError::new(
                Category::Validation,
                "TRADING_KEY_INACTIVE",
                format!(
                    "Signer {signer} is not listed as active for owner {}",
                    credentials.owner
                ),
            )
        })?;
    let expiration = key.typed.expiration_ts_ms.parse::<u64>().map_err(|_| {
        CliError::new(
            Category::Api,
            "INVALID_RESPONSE",
            "Invalid trading-key expiration",
        )
    })?;
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|error| CliError::new(Category::Internal, "CLOCK", error.to_string()))?
        .as_millis();
    if u128::from(expiration) <= now {
        return Err(CliError::new(
            Category::Validation,
            "TRADING_KEY_EXPIRED",
            format!("Trading key expired at {}", key.typed.expiration_ts_ms),
        ));
    }
    Ok(Success::fetched(Fetched {
        data: CheckedIdentity {
            owner: credentials.owner.clone(),
            key,
        },
        freshness: fetched.freshness,
    }))
}
