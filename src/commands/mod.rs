//! Shared command dispatch returning typed results without presentation.

pub mod accounts;
pub mod markets;
pub mod schema;

#[cfg(test)]
mod tests;

use std::time::Duration;

use schemars::JsonSchema;
use serde::Serialize;

use crate::api::{Client, READ_URL};
use crate::cli::{AccountCommand, Cli, Command, MarketCommand};
use crate::error::CliError;
use crate::response::{SCHEMA_VERSION, Success};

#[derive(Serialize, JsonSchema)]
pub struct Version {
    pub version: String,
    #[schemars(extend("const" = SCHEMA_VERSION))]
    pub schema_version: u8,
}

pub type VersionResult = Success<Version>;

/// Results stay typed until a transport adapter serializes them.
#[derive(Serialize)]
#[serde(untagged)]
pub enum CommandResult {
    MarketList(markets::ListResult),
    MarketGet(Box<markets::GetResult>),
    MarketBook(Box<markets::BookResult>),
    MarketTrades(Box<markets::TradesResult>),
    MarketCandles(markets::CandlesResult),
    AccountGet(Box<accounts::GetResult>),
    AccountFills(Box<accounts::FillsResult>),
    AccountTransfers(Box<accounts::TransfersResult>),
    Version(VersionResult),
    Schema(Box<Success<schema::Catalog>>),
}

pub async fn run(cli: &Cli) -> Result<CommandResult, CliError> {
    run_at(cli, READ_URL).await
}

// Test endpoints are injected here; the public CLI always uses production.
async fn run_at(cli: &Cli, read_url: &str) -> Result<CommandResult, CliError> {
    let client = || Client::new(read_url, Duration::from_secs(cli.global.timeout.get()));
    match &cli.command {
        Command::Schema(params) => {
            schema::run(params).map(|result| CommandResult::Schema(Box::new(result)))
        }
        Command::Version => Ok(CommandResult::Version(Success::new(Version {
            version: env!("CARGO_PKG_VERSION").into(),
            schema_version: SCHEMA_VERSION,
        }))),
        Command::Mcp => Err(CliError::usage("mcp is a stdio service")),
        Command::Market(_) | Command::Account(_) => execute(&client()?, &cli.command).await,
    }
}

/// The CLI and MCP both dispatch through these same typed operations.
pub async fn execute(client: &Client, command: &Command) -> Result<CommandResult, CliError> {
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
        },
        Command::Schema(_) | Command::Version | Command::Mcp => {
            Err(CliError::usage("expected a read operation"))
        }
    }
}
