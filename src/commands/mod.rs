//! Shared command dispatch returning typed results without presentation.

pub mod accounts;
pub mod auth;
pub mod markets;
pub mod orders;
pub mod schema;

#[cfg(test)]
mod tests;

use std::time::Duration;

use schemars::JsonSchema;
use serde::Serialize;

use crate::api::{Client, READ_URL};
use crate::cli::{AccountCommand, AuthCommand, Cli, Command, MarketCommand};
use crate::credentials::{self, Credentials, Identity};
use crate::error::CliError;
use crate::params::require_owner;
use crate::response::{SCHEMA_VERSION, Success};

#[derive(Serialize, JsonSchema)]
pub struct Version {
    pub version: String,
    #[schemars(extend("const" = SCHEMA_VERSION))]
    pub schema_version: u8,
}

pub type VersionResult = Success<Version>;
pub type IdentityResult = Success<Identity>;

/// Results stay typed until a transport adapter serializes them.
#[derive(Serialize)]
#[serde(untagged)]
pub enum CommandResult {
    MarketList(markets::ListResult),
    MarketGet(Box<markets::GetResult>),
    MarketBook(Box<markets::BookResult>),
    MarketTrades(Box<markets::TradesResult>),
    MarketCandles(markets::CandlesResult),
    MarketMarkPriceCandles(markets::MarkPriceCandlesResult),
    MarketBatchCandles(markets::BatchCandlesResult),
    MarketBatchTrades(markets::BatchTradesResult),
    MarketResolved(markets::ListResult),
    AccountGet(Box<accounts::GetResult>),
    AccountFills(Box<accounts::FillsResult>),
    AccountTransfers(Box<accounts::TransfersResult>),
    AccountPositionHistory(Box<accounts::PositionHistoryResult>),
    AccountResolutions(Box<accounts::ResolutionsResult>),
    AccountPnl(Box<accounts::PnlResult>),
    AccountPnlMovers(Box<accounts::PnlMoversResult>),
    Version(VersionResult),
    Schema(Box<Success<schema::Catalog>>),
    Identity(IdentityResult),
    OrderPlace(Box<orders::PlaceResult>),
    OrderCancel(Box<orders::CancelResult>),
    OrderCancelAll(Box<orders::CancelAllResult>),
    AuthCheck(Box<auth::CheckResult>),
    OrderPreview(Success<orders::Preview>),
}

pub async fn run(
    cli: &mut Cli,
    credentials: Option<&Credentials>,
) -> Result<CommandResult, CliError> {
    run_at(cli, READ_URL, credentials).await
}

// Test endpoints are injected here; the public CLI always uses production.
async fn run_at(
    cli: &mut Cli,
    read_url: &str,
    credentials: Option<&Credentials>,
) -> Result<CommandResult, CliError> {
    cli.command.resolve_owner(|| match credentials {
        Some(credentials) => Ok(credentials.owner.clone()),
        None => credentials::configured_owner(cli.global.config.as_deref()),
    })?;
    if cli.global.dry_run {
        let Command::Order(command) = &cli.command else {
            return Err(CliError::usage(
                "--dry-run is only available for order commands",
            ));
        };
        return orders::preview(command).map(CommandResult::OrderPreview);
    }
    let client = || Client::new(read_url, Duration::from_secs(cli.global.timeout.get()));
    match &cli.command {
        Command::Schema(params) => {
            schema::run(params).map(|result| CommandResult::Schema(Box::new(result)))
        }
        Command::Version => Ok(CommandResult::Version(Success::new(Version {
            version: env!("CARGO_PKG_VERSION").into(),
            schema_version: SCHEMA_VERSION,
        }))),
        Command::Auth(command) => {
            let path = credentials::config_path(cli.global.config.as_deref())?;
            let identity = match command {
                AuthCommand::Configure(params) => credentials::configure(params, &path)?,
                AuthCommand::Status => Credentials::load(&path)?.identity(),
                AuthCommand::Check => {
                    return execute(
                        &client()?,
                        &mut cli.command,
                        Some(&Credentials::load(&path)?),
                    )
                    .await;
                }
            };
            Ok(CommandResult::Identity(Success::new(identity)))
        }
        Command::Order(_) => execute(&client()?, &mut cli.command, credentials).await,
        Command::Mcp(_) => Err(CliError::usage("mcp is a stdio service")),
        Command::Watch(_) => Err(CliError::usage("watch is a streaming service")),
        Command::Market(_) | Command::Account(_) => {
            execute(&client()?, &mut cli.command, None).await
        }
    }
}

/// The CLI and MCP both dispatch through these same typed operations.
pub async fn execute(
    client: &Client,
    command: &mut Command,
    credentials: Option<&Credentials>,
) -> Result<CommandResult, CliError> {
    command.resolve_owner(|| require_owner(credentials.map(|c| &c.owner)).cloned())?;
    match command {
        Command::Market(command) => match command {
            MarketCommand::List(p) => markets::list(client, p)
                .await
                .map(CommandResult::MarketList),
            MarketCommand::Get(p) => markets::get(client, p)
                .await
                .map(|r| CommandResult::MarketGet(Box::new(r))),
            MarketCommand::Search(p) => markets::search(client, p)
                .await
                .map(CommandResult::MarketList),
            MarketCommand::Book(p) => markets::book(client, p)
                .await
                .map(|r| CommandResult::MarketBook(Box::new(r))),
            MarketCommand::Trades(p) => markets::trades(client, p)
                .await
                .map(|r| CommandResult::MarketTrades(Box::new(r))),
            MarketCommand::Candles(p) => markets::candles(client, p)
                .await
                .map(CommandResult::MarketCandles),
            MarketCommand::MarkPriceCandles(p) => markets::mark_price_candles(client, p)
                .await
                .map(CommandResult::MarketMarkPriceCandles),
            MarketCommand::MarkPriceCandlesBatch(p) => markets::mark_price_candles_batch(client, p)
                .await
                .map(CommandResult::MarketBatchCandles),
            MarketCommand::TradesBatch(p) => markets::trades_batch(client, p)
                .await
                .map(CommandResult::MarketBatchTrades),
            MarketCommand::Resolved(p) => markets::resolved(client, p)
                .await
                .map(CommandResult::MarketResolved),
        },
        Command::Account(command) => match command {
            AccountCommand::Get(p) => accounts::get(client, p)
                .await
                .map(|r| CommandResult::AccountGet(Box::new(r))),
            AccountCommand::Fills(p) => accounts::fills(client, p)
                .await
                .map(|r| CommandResult::AccountFills(Box::new(r))),
            AccountCommand::Transfers(p) => accounts::transfers(client, p)
                .await
                .map(|r| CommandResult::AccountTransfers(Box::new(r))),
            AccountCommand::PositionHistory(p) => accounts::position_history(client, p)
                .await
                .map(|r| CommandResult::AccountPositionHistory(Box::new(r))),
            AccountCommand::Resolutions(p) => accounts::resolutions(client, p)
                .await
                .map(|r| CommandResult::AccountResolutions(Box::new(r))),
            AccountCommand::Pnl(p) => accounts::pnl(client, p)
                .await
                .map(|r| CommandResult::AccountPnl(Box::new(r))),
            AccountCommand::PnlMovers(p) => accounts::pnl_movers(client, p)
                .await
                .map(|r| CommandResult::AccountPnlMovers(Box::new(r))),
        },
        Command::Order(command) => {
            let credentials =
                credentials.ok_or_else(|| CliError::usage("trading is not enabled"))?;
            orders::execute(client, credentials, command).await
        }
        Command::Auth(AuthCommand::Check) => {
            let credentials = credentials
                .ok_or_else(|| CliError::usage("auth check requires configured credentials"))?;
            auth::check(client, credentials)
                .await
                .map(|result| CommandResult::AuthCheck(Box::new(result)))
        }
        Command::Schema(_)
        | Command::Version
        | Command::Mcp(_)
        | Command::Watch(_)
        | Command::Auth(_) => Err(CliError::usage("expected an API operation")),
    }
}
