//! Shared command dispatch for the CLI and planned MCP adapter.
//! Return data and errors; the caller owns rendering and exit status.
//!
//! `markets` demonstrates a public read: fetch, map API data, and return a result.
//! Empty modules mark planned command groups.

pub mod account;
pub mod credentials;
pub mod markets;
pub mod orders;
pub mod schema;
pub mod watch;

#[cfg(test)]
mod tests;

use std::time::Duration;

use serde_json::json;

use crate::api::{Client, READ_URL};
use crate::cli::{Cli, Command, MarketsCommand};
use crate::error::CliError;
use crate::output::Success;

/// Execute a parsed command and return its data or error to the caller.
pub async fn run(cli: Cli) -> Result<Success, CliError> {
    run_at(cli, READ_URL).await
}

// Tests supply a local mock endpoint; the public entry point always uses production.
async fn run_at(cli: Cli, read_url: &str) -> Result<Success, CliError> {
    match cli.command {
        Command::Version => Ok(Success::new(
            json!({ "version": env!("CARGO_PKG_VERSION") }),
        )),
        Command::Markets(command) => {
            // Local commands, including the planned schema command, need no client.
            let client = Client::new(read_url, Duration::from_secs(cli.timeout))?;
            match command {
                MarketsCommand::List(args) => markets::list(&client, &args).await,
                MarketsCommand::Get(args) => markets::get(&client, &args).await,
            }
        }
    }
}
