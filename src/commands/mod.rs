//! Shared command dispatch returning typed results without presentation.

pub mod markets;
pub mod schema;

#[cfg(test)]
mod tests;

use std::time::Duration;

use schemars::JsonSchema;
use serde::Serialize;

use crate::api::{Client, READ_URL};
use crate::cli::{Cli, Command, MarketCommand};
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
        Command::Market(MarketCommand::List(params)) => markets::list(&client()?, params)
            .await
            .map(CommandResult::MarketList),
        Command::Market(MarketCommand::Get(params)) => markets::get(&client()?, params)
            .await
            .map(|result| CommandResult::MarketGet(Box::new(result))),
    }
}
