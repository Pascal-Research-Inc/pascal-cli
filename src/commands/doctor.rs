//! One readiness report: each thing that can stop an order, with a fix for each
//! problem. Doctor only reads; it never signs or submits anything.

use std::time::{SystemTime, UNIX_EPOCH};

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::auth;
use crate::api::{Client, Raw};
use crate::credentials::{Credentials, Source};
use crate::error::CliError;
use crate::models::Account;
use crate::params::orders::UsdAmount;
use crate::response::Success;

pub type DoctorResult = Success<Doctor>;

/// Readiness to trade with the loaded credentials.
#[derive(Serialize, JsonSchema)]
pub struct Doctor {
    /// True when no check failed; warnings do not make it false.
    pub ready: bool,
    /// In order: api_clock, region, credentials, trading_key, collateral, open_orders,
    /// order_limit.
    pub checks: Vec<Check>,
}

#[derive(Serialize, JsonSchema)]
pub struct Check {
    /// Stable check name.
    pub name: String,
    pub status: Status,
    /// What the check found.
    pub detail: String,
    /// How to fix a warning or failure.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub remedy: Option<String>,
}

/// ok: nothing to do. warn: trading works, but something needs attention soon.
/// fail: orders will be rejected until it is fixed. skipped: an earlier check failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Ok,
    Warn,
    Fail,
    Skipped,
}

/// Writes expire 5,000 ms after their timestamp, so a larger offset leaves too
/// little room for network time.
const MAX_CLOCK_OFFSET_MS: i128 = 2_000;
/// A trading key expiring sooner than this is a warning.
const KEY_WARNING_MS: i128 = 7 * 24 * 60 * 60 * 1000;
const CONFIGURE: &str = "Run `pascal auth configure --owner OWNER`, or set PASCAL_OWNER_PUBLIC_KEY and PASCAL_TRADING_PRIVATE_KEY.";

#[derive(Deserialize)]
struct Time {
    server_time_ms: String,
}

#[derive(Deserialize)]
struct GeoRestriction {
    status: String,
}

/// `limit` is the --max-order-usd in effect, or why the configured one is invalid.
pub async fn run(
    client: &Client,
    credentials: Result<&Credentials, CliError>,
    limit: Result<Option<UsdAmount>, String>,
) -> Result<DoctorResult, CliError> {
    let mut checks = Vec::new();
    match credentials {
        Ok(credentials) => {
            let owner = &credentials.owner;
            let account_path = format!("/api/v1/accounts/{owner}");
            let (clock, geo, key, account) = tokio::join!(
                clock(client),
                region(client),
                auth::check(client, credentials),
                client.get::<Raw<Account>>(&account_path),
            );
            checks.push(clock);
            checks.push(geo);
            let identity = credentials.identity();
            let source = match identity.source {
                Source::Environment => "environment variables",
                Source::ConfigFile => "configuration file",
            };
            checks.push(check(
                "credentials",
                Status::Ok,
                format!("{source}: owner {owner}, signer {}", identity.signer),
                None,
            ));
            checks.push(trading_key(key));
            checks.extend(account_checks(account.map(|a| a.data.typed)));
        }
        Err(error) => {
            let (clock, geo) = tokio::join!(clock(client), region(client));
            checks.push(clock);
            checks.push(geo);
            let remedy = error.hint.clone().unwrap_or_else(|| CONFIGURE.into());
            checks.push(check(
                "credentials",
                Status::Fail,
                error.message,
                Some(remedy),
            ));
            for name in ["trading_key", "collateral", "open_orders"] {
                checks.push(check(
                    name,
                    Status::Skipped,
                    "needs credentials".into(),
                    None,
                ));
            }
        }
    }
    checks.push(order_limit(limit));
    Ok(Success::new(Doctor {
        ready: checks.iter().all(|c| c.status != Status::Fail),
        checks,
    }))
}

/// The per-order collateral limit agents must stay within. Having none is fine.
fn order_limit(limit: Result<Option<UsdAmount>, String>) -> Check {
    match limit {
        Ok(Some(limit)) => check(
            "order_limit",
            Status::Ok,
            format!("each order may lock at most {limit} USD of collateral"),
            None,
        ),
        Ok(None) => check(
            "order_limit",
            Status::Ok,
            "no per-order limit is set".into(),
            None,
        ),
        Err(error) => check(
            "order_limit",
            Status::Fail,
            error,
            Some(
                "Set PASCAL_CLI_MAX_ORDER_USD to a positive USD amount, such as 50, or unset it."
                    .into(),
            ),
        ),
    }
}

fn check(name: &str, status: Status, detail: String, remedy: Option<String>) -> Check {
    Check {
        name: name.into(),
        status,
        detail,
        remedy,
    }
}

fn now_ms() -> i128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| {
            i128::try_from(elapsed.as_millis()).unwrap_or(0)
        })
}

/// Compare this machine's clock with Pascal's, allowing for the request's travel time.
async fn clock(client: &Client) -> Check {
    let sent = now_ms();
    let time = client.get::<Time>("/api/v1/time").await;
    let local = (sent + now_ms()) / 2;
    let server = match time.map(|t| t.data.server_time_ms.parse::<i128>()) {
        Ok(Ok(server)) => server,
        Ok(Err(_)) => {
            return check(
                "api_clock",
                Status::Fail,
                "Pascal's API returned an invalid time".into(),
                Some("Try again later.".into()),
            );
        }
        Err(error) => {
            return check(
                "api_clock",
                Status::Fail,
                format!("Pascal's API could not be reached: {}", error.message),
                Some("Check the network connection and try again.".into()),
            );
        }
    };
    let offset = local - server;
    if offset.abs() > MAX_CLOCK_OFFSET_MS {
        let direction = if offset > 0 { "ahead of" } else { "behind" };
        return check(
            "api_clock",
            Status::Fail,
            format!(
                "this clock is {} ms {direction} Pascal's; writes expire 5,000 ms after they are signed",
                offset.abs()
            ),
            Some("Enable automatic time sync on this machine.".into()),
        );
    }
    check(
        "api_clock",
        Status::Ok,
        format!("API reachable; clock offset {offset} ms"),
        None,
    )
}

/// Check whether this machine's region has trading restrictions.
async fn region(client: &Client) -> Check {
    match client.get::<GeoRestriction>("/api/v1/geo-restrictions").await {
        Ok(fetched) => match fetched.data.status.as_str() {
            "unrestricted" => check(
                "region",
                Status::Ok,
                "unrestricted; full trading is available".into(),
                None,
            ),
            "close_only" => check(
                "region",
                Status::Warn,
                "close-only region; exposure-increasing orders will be rejected with GEO_RESTRICTED, only reduce-only orders and cancels are allowed".into(),
                Some("Only submit reduce-only orders (such as `pascal order sell`) or cancels from this region.".into()),
            ),
            "trading_restricted" => check(
                "region",
                Status::Fail,
                "Trading is restricted in this region (GEO_RESTRICTED).".into(),
                Some("You can still cancel open orders. You cannot place new orders, even to close a position.".into()),
            ),
            "withdraw_only" => check(
                "region",
                Status::Fail,
                "withdraw-only region; all order placement is restricted with GEO_RESTRICTED".into(),
                Some("Order placement is not available in this region; only cancels and withdrawals are allowed.".into()),
            ),
            "blocked" => check(
                "region",
                Status::Fail,
                "blocked region; all write operations are restricted with GEO_RESTRICTED".into(),
                Some("Trading is not available in this region.".into()),
            ),
            other => check(
                "region",
                Status::Warn,
                format!("unrecognized geo-restriction status: {other}"),
                None,
            ),
        },
        Err(error) if error.code == "INVALID_GEO_HEADERS" => check(
            "region",
            Status::Fail,
            format!("region could not be determined: {}", error.message),
            Some("Try again later.".into()),
        ),
        Err(error) => check(
            "region",
            Status::Warn,
            format!("could not check geo restrictions: {}", error.message),
            Some("Try again later.".into()),
        ),
    }
}

fn trading_key(result: Result<auth::CheckResult, CliError>) -> Check {
    let key = match result {
        Ok(result) => result.data.key.typed,
        Err(error) => {
            let remedy = error.hint.unwrap_or_else(|| "Try again later.".into());
            return check("trading_key", Status::Fail, error.message, Some(remedy));
        }
    };
    let expires = key.expiration_ts_ms.parse::<i128>().unwrap_or_default();
    let days = (expires - now_ms()) / (24 * 60 * 60 * 1000);
    let detail = format!("{} is active and expires in {days} days", key.name);
    if expires - now_ms() < KEY_WARNING_MS {
        return check(
            "trading_key",
            Status::Warn,
            detail,
            Some("Renew the trading key in the Pascal web app before it expires.".into()),
        );
    }
    check("trading_key", Status::Ok, detail, None)
}

fn account_checks(account: Result<Account, CliError>) -> [Check; 2] {
    let account = match account {
        Ok(account) => account,
        Err(error) => {
            return [
                check(
                    "collateral",
                    Status::Fail,
                    format!("the account could not be read: {}", error.message),
                    Some("Try again later.".into()),
                ),
                check(
                    "open_orders",
                    Status::Skipped,
                    "needs the account".into(),
                    None,
                ),
            ];
        }
    };
    let collateral = account.collateral_usd.unwrap_or_else(|| "0".into());
    let funded = collateral.bytes().any(|c| matches!(c, b'1'..=b'9'));
    let collateral = if funded {
        check(
            "collateral",
            Status::Ok,
            format!("{collateral} USD free"),
            None,
        )
    } else {
        check(
            "collateral",
            Status::Warn,
            "no free collateral, so orders that open positions will be rejected".into(),
            Some("Deposit USDC in the Pascal web app.".into()),
        )
    };
    let mut markets: Vec<&str> = account.orders.iter().map(|o| o.symbol.as_str()).collect();
    markets.sort_unstable();
    markets.dedup();
    let orders = check(
        "open_orders",
        Status::Ok,
        format!(
            "{} open orders in {} markets",
            account.orders.len(),
            markets.len()
        ),
        None,
    );
    [collateral, orders]
}
