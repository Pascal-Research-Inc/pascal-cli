//! Shared command dispatch returning typed results without presentation.

pub mod accounts;
pub mod auth;
pub mod doctor;
pub mod markets;
pub mod orders;
pub mod schema;

#[cfg(test)]
mod tests;

use std::path::Path;
use std::time::Duration;

use schemars::JsonSchema;
use serde::Serialize;

use crate::agent;
use crate::api::{Client, READ_URL};
use crate::cli::{
    AccountCommand, AgentCommand, AuthCommand, Cli, Command, MarketCommand, OrderCommand,
    OrderGroup, OrderRead,
};
use crate::credentials::{self, Credentials, Identity};
use crate::error::CliError;
use crate::params::orders::{OrderId, UsdAmount};
use crate::response::{Item, SCHEMA_VERSION, Success};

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
    OrderList(Box<orders::ListResult>),
    OrderStatus(Box<orders::StatusResult>),
    OrderBatch(Box<orders::BatchResult>),
    Doctor(Box<doctor::DoctorResult>),
    AgentInstall(Box<agent::InstallResult>),
    OrderBatchPreview(Success<Vec<orders::Preview>>),
    AuthCheck(Box<auth::CheckResult>),
    OrderPreview(Success<orders::Preview>),
}

impl CommandResult {
    /// Exit status for a successful response: a batch or cancel across markets with
    /// failed items exits 1, or 5 if any outcome is unknown, so scripts notice.
    pub fn exit_code(&self) -> u8 {
        match self {
            Self::OrderBatch(result) => result.data.exit_code(),
            Self::Doctor(result) => u8::from(!result.data.ready),
            Self::OrderCancelAll(result) => match &result.data {
                orders::CancelAllData::AllMarkets(items) => Item::exit_code(items),
                orders::CancelAllData::Market(_) => 0,
            },
            _ => 0,
        }
    }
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
    resolve_defaults(&mut cli.command, credentials, cli.global.config.as_deref())?;
    check_max_order(&cli.command, None)?;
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
            let config = cli.global.config.as_deref();
            let identity = match command {
                AuthCommand::Configure(params) => credentials::configure(params, config)?,
                AuthCommand::Status => Credentials::load(config)?.identity(),
                AuthCommand::Check => {
                    return execute(
                        &client()?,
                        &mut cli.command,
                        Some(&Credentials::load(config)?),
                    )
                    .await;
                }
            };
            Ok(CommandResult::Identity(Success::new(identity)))
        }
        Command::Order(_) => execute(&client()?, &mut cli.command, credentials).await,
        Command::Doctor(_) => {
            let loaded = Credentials::load(cli.global.config.as_deref());
            doctor::run(&client()?, loaded.as_ref().map_err(Clone::clone))
                .await
                .map(|r| CommandResult::Doctor(Box::new(r)))
        }
        Command::Mcp(_) => Err(CliError::usage("mcp is a stdio service")),
        Command::Agent(AgentCommand::Install(params)) => {
            agent::install(params).map(|r| CommandResult::AgentInstall(Box::new(r)))
        }
        Command::Agent(AgentCommand::Context) => Err(CliError::usage("agent context prints text")),
        Command::Watch(_) => Err(CliError::usage("watch is a streaming service")),
        Command::Market(_) | Command::Account(_) => {
            execute(&client()?, &mut cli.command, None).await
        }
    }
}

/// Fill in local defaults before previewing, confirming, or signing. A new order
/// gets a client order ID. A missing owner becomes the signing account when
/// credentials are loaded, otherwise the configured account. An order's explicit
/// owner must match the signing account; reads may name any public account.
/// Values already set are kept, so the prompt and the request always agree.
pub fn resolve_defaults(
    command: &mut Command,
    credentials: Option<&Credentials>,
    config: Option<&Path>,
) -> Result<(), CliError> {
    let default_owner = || match credentials {
        Some(credentials) => Ok(credentials.owner.clone()),
        None => credentials::configured_owner(config),
    };
    let orders: Vec<&mut OrderCommand> = match command {
        Command::Order(OrderGroup::Write(order)) => vec![order],
        Command::Order(OrderGroup::Batch(batch)) => batch.orders.iter_mut().collect(),
        _ => {
            if let Some(owner) = command.owner_mut()
                && owner.is_none()
            {
                *owner = Some(default_owner()?);
            }
            return Ok(());
        }
    };
    // Look the default up once, even for a batch.
    let default = if orders.iter().any(|order| order.owner().is_none()) {
        Some(default_owner()?)
    } else {
        None
    };
    for order in orders {
        if let Some(id) = order.client_order_id_mut()
            && id.is_none()
        {
            *id = Some(OrderId::generate()?);
        }
        let owner = order.owner_mut();
        if let (Some(requested), Some(credentials)) = (owner.as_ref(), credentials)
            && requested.as_str() != credentials.owner.as_str()
        {
            return Err(CliError::usage(
                "requested owner does not match the configured owner",
            ));
        }
        if owner.is_none() {
            *owner = default.clone();
        }
    }
    Ok(())
}

/// Enforce --max-order-usd on every order that can add exposure, including each
/// batch item. `limit` is the MCP server's; CLI commands carry their own. Runs
/// before previews, prompts, and signing, so an order over the limit is never sent.
pub fn check_max_order(command: &Command, limit: Option<&UsdAmount>) -> Result<(), CliError> {
    let Command::Order(group) = command else {
        return Ok(());
    };
    let own = group
        .write_options()
        .and_then(|write| write.max_order_usd.as_ref());
    let Some(limit) = limit.or(own) else {
        return Ok(());
    };
    let orders: Vec<&OrderCommand> = match group {
        OrderGroup::Write(order) => vec![order],
        OrderGroup::Batch(batch) => batch.orders.iter().collect(),
        OrderGroup::Read(_) => return Ok(()),
    };
    let batch = orders.len() > 1;
    for (index, order) in orders.into_iter().enumerate() {
        let placement = match order {
            OrderCommand::Place(params) => Some(params.clone()),
            _ => order.exchange_order(),
        };
        if let Some(placement) = placement {
            placement.check_limit(limit).map_err(|mut error| {
                if batch {
                    error.message = format!("item {}: {}", index + 1, error.message);
                }
                error
            })?;
        }
    }
    Ok(())
}

/// The CLI and MCP both dispatch through these same typed operations. Callers
/// resolve owners first.
pub async fn execute(
    client: &Client,
    command: &mut Command,
    credentials: Option<&Credentials>,
) -> Result<CommandResult, CliError> {
    match command {
        Command::Market(command) => match command {
            MarketCommand::List(p) => markets::list(client, p)
                .await
                .map(CommandResult::MarketList),
            MarketCommand::Get(p) => markets::get(client, p)
                .await
                .map(|r| CommandResult::MarketGet(Box::new(r))),
            MarketCommand::Event(p) => markets::event(client, p)
                .await
                .map(CommandResult::MarketList),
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
        Command::Order(OrderGroup::Read(OrderRead::List(p))) => orders::list(client, p)
            .await
            .map(|r| CommandResult::OrderList(Box::new(r))),
        Command::Order(OrderGroup::Read(OrderRead::Status(p))) => orders::status(client, p)
            .await
            .map(|r| CommandResult::OrderStatus(Box::new(r))),
        Command::Order(OrderGroup::Batch(batch)) if batch.write.dry_run => {
            orders::preview_batch(batch).map(CommandResult::OrderBatchPreview)
        }
        Command::Order(OrderGroup::Batch(batch)) => {
            let credentials =
                credentials.ok_or_else(|| CliError::usage("trading is not enabled"))?;
            orders::execute_batch(client, credentials, batch)
                .await
                .map(|r| CommandResult::OrderBatch(Box::new(r)))
        }
        Command::Order(OrderGroup::Write(command)) if command.write().dry_run => {
            orders::preview(command).map(CommandResult::OrderPreview)
        }
        Command::Order(OrderGroup::Write(command)) => {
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
        // MCP: the server's credentials exist only with --enable-trading.
        Command::Doctor(_) => {
            let credentials = credentials.ok_or_else(|| {
                let mut error = CliError::usage("trading is not enabled on this MCP server");
                error.hint = Some("Start the server with `pascal mcp --enable-trading`.".into());
                error
            });
            doctor::run(client, credentials)
                .await
                .map(|r| CommandResult::Doctor(Box::new(r)))
        }
        Command::Schema(_)
        | Command::Version
        | Command::Mcp(_)
        | Command::Agent(_)
        | Command::Watch(_)
        | Command::Auth(_) => Err(CliError::usage("expected an API operation")),
    }
}
