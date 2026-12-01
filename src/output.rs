//! Presentation adapter. Shared operations never build human output.

mod history;
mod markets;
mod orders;
mod reads;
mod watch;

pub use watch::write_stream;

use std::io::{self, IsTerminal, Write};

use clap::ValueEnum;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::commands::CommandResult;
use crate::credentials::Source;
use crate::error::CliError;
use crate::response::Failure;

#[derive(Debug, Clone, Copy, ValueEnum, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum OutputFormat {
    /// One JSON response, or one event per line for watch streams.
    Json,
    /// Human-readable output.
    Table,
}

impl OutputFormat {
    pub fn resolve(requested: Option<Self>) -> Self {
        requested.unwrap_or_else(|| {
            if io::stdout().is_terminal() {
                Self::Table
            } else {
                Self::Json
            }
        })
    }
}

pub fn print_success(result: &CommandResult, format: OutputFormat) -> io::Result<()> {
    write_success(&mut io::stdout().lock(), result, format)
}

pub fn write_success(
    out: &mut impl Write,
    result: &CommandResult,
    format: OutputFormat,
) -> io::Result<()> {
    match format {
        OutputFormat::Json => write_json(out, result),
        OutputFormat::Table => {
            let human = match result {
                CommandResult::MarketList(result) => markets::list(&result.data),
                CommandResult::MarketGet(result) => markets::get(&result.data.typed),
                CommandResult::MarketBook(r) => reads::book(&r.data.typed),
                CommandResult::MarketTrades(r) => reads::trades(&r.data.typed),
                CommandResult::MarketCandles(r) => reads::candles(&r.data),
                CommandResult::MarketMarkPriceCandles(r) => history::mark_price_candles(&r.data),
                CommandResult::MarketBatchCandles(r) => history::batch_candles(&r.data.typed),
                CommandResult::MarketBatchTrades(r) => history::batch_trades(&r.data.typed),
                CommandResult::MarketResolved(r) => history::resolved(&r.data),
                CommandResult::AccountGet(r) => reads::account(&r.data.typed),
                CommandResult::AccountFills(r) => reads::fills(&r.data.typed),
                CommandResult::AccountTransfers(r) => reads::transfers(&r.data.typed),
                CommandResult::AccountPositionHistory(r) => {
                    history::position_history(&r.data.typed)
                }
                CommandResult::AccountResolutions(r) => history::resolutions(&r.data.typed),
                CommandResult::AccountPnl(r) => history::pnl(&r.data.typed),
                CommandResult::AccountPnlMovers(r) => history::pnl_movers(&r.data.typed),
                CommandResult::Identity(r) => details(&[
                    ("Owner", r.data.owner.to_string()),
                    ("Signer", r.data.signer.clone()),
                    (
                        "Source",
                        match r.data.source {
                            Source::Environment => "environment variables",
                            Source::ConfigFile => "configuration file",
                        }
                        .into(),
                    ),
                ]),
                CommandResult::AuthCheck(r) => details(&[
                    ("Owner", r.data.owner.to_string()),
                    ("Signer", r.data.key.typed.trading_key.clone()),
                    ("Name", r.data.key.typed.name.clone()),
                    (
                        "Expires at (Unix ms)",
                        r.data.key.typed.expiration_ts_ms.clone(),
                    ),
                ]),
                CommandResult::OrderPreview(r) => {
                    serde_json::to_string_pretty(&r.data).map_err(io::Error::other)? + "\n"
                }
                CommandResult::OrderPlace(r) => orders::placed(&r.data.typed),
                CommandResult::OrderCancel(r) => orders::order(&r.data.typed),
                CommandResult::OrderCancelAll(r) => orders::cancel_all(&r.data),
                CommandResult::OrderList(r) => orders::open(&r.data.typed),
                CommandResult::OrderStatus(r) => orders::status(&r.data),
                CommandResult::OrderBatch(r) => orders::batch(&r.data),
                CommandResult::Doctor(r) => doctor(&r.data),
                CommandResult::AgentInstall(r) => table(
                    &["SKILL", "ACTION", "PATH"],
                    &r.data
                        .skills
                        .iter()
                        .map(|s| {
                            let action = serde_json::to_value(s.action).expect("action");
                            vec![
                                s.name.clone(),
                                action.as_str().unwrap_or_default().replace('_', " "),
                                s.path.clone(),
                            ]
                        })
                        .collect::<Vec<_>>(),
                ),
                CommandResult::OrderBatchPreview(r) => {
                    serde_json::to_string_pretty(&r.data).map_err(io::Error::other)? + "\n"
                }
                CommandResult::Version(result) => details(&[
                    ("Version", result.data.version.clone()),
                    ("JSON schema", result.data.schema_version.to_string()),
                ]),
                CommandResult::Schema(result) => {
                    serde_json::to_string_pretty(&result.data).map_err(io::Error::other)? + "\n"
                }
            };
            out.write_all(human.as_bytes())?;
            out.flush()
        }
    }
}

pub fn print_error(error: &CliError, format: OutputFormat) -> io::Result<()> {
    match format {
        OutputFormat::Json => write_json(&mut io::stdout().lock(), &Failure::new(error)),
        OutputFormat::Table => {
            let mut stderr = io::stderr().lock();
            writeln!(
                stderr,
                "error: {} [{}]",
                sanitize(&error.message),
                sanitize(&error.code)
            )?;
            if let Some(hint) = &error.hint {
                writeln!(stderr, "hint: {}", sanitize(hint))?;
            }
            if let Some(details) = &error.details {
                writeln!(stderr, "Request details: {details}")?;
            }
            stderr.flush()
        }
    }
}

fn write_json(out: &mut impl Write, value: &impl Serialize) -> io::Result<()> {
    serde_json::to_writer(&mut *out, value).map_err(|error| {
        io::Error::new(error.io_error_kind().unwrap_or(io::ErrorKind::Other), error)
    })?;
    writeln!(out)?;
    out.flush()
}

/// Keep API text on one line and prevent terminal escape sequences from rendering.
fn sanitize(text: &str) -> String {
    text.chars()
        .map(|ch| if ch.is_control() { ' ' } else { ch })
        .collect()
}

/// Align rows under headers. Every row has one cell per header.
pub fn table(headers: &[&str], rows: &[Vec<String>]) -> String {
    if rows.is_empty() {
        return "No results found.\n".into();
    }
    let headers: Vec<String> = headers.iter().map(|header| sanitize(header)).collect();
    let rows: Vec<Vec<String>> = rows
        .iter()
        .map(|row| row.iter().map(|cell| sanitize(cell)).collect())
        .collect();
    let mut widths = vec![0; headers.len()];
    for row in std::iter::once(&headers).chain(&rows) {
        for (width, cell) in widths.iter_mut().zip(row) {
            *width = (*width).max(cell.chars().count());
        }
    }
    let mut text = String::new();
    for row in std::iter::once(&headers).chain(&rows) {
        let cells: Vec<String> = row
            .iter()
            .zip(&widths)
            .map(|(cell, width)| format!("{cell:<width$}"))
            .collect();
        text.push_str(cells.join("  ").trim_end());
        text.push('\n');
    }
    text
}

/// Align label and value pairs.
pub fn details(rows: &[(&str, String)]) -> String {
    let width = rows.iter().map(|(label, _)| label.len()).max().unwrap_or(0);
    rows.iter()
        .map(|(label, value)| format!("{label:<width$}  {}\n", sanitize(value)))
        .collect()
}

/// Shorten text to at most `max` characters for a table cell.
pub fn truncate(text: &str, max: usize) -> String {
    let text = sanitize(text);
    if max == 0 {
        return String::new();
    }
    if text.chars().count() <= max {
        return text;
    }
    let mut short: String = text.chars().take(max - 1).collect();
    short.push('…');
    short
}

/// Display a missing value as `-`.
pub fn or_dash(value: Option<&str>) -> String {
    value.unwrap_or("-").to_owned()
}

fn doctor(result: &crate::commands::doctor::Doctor) -> String {
    use crate::commands::doctor::Status;
    let status = |status: Status| match status {
        Status::Ok => "ok",
        Status::Warn => "warn",
        Status::Fail => "FAIL",
        Status::Skipped => "skipped",
    };
    let rows: Vec<_> = result
        .checks
        .iter()
        .map(|c| vec![c.name.clone(), status(c.status).into(), c.detail.clone()])
        .collect();
    let mut text = table(&["CHECK", "STATUS", "DETAIL"], &rows);
    let fixes: Vec<_> = result
        .checks
        .iter()
        .filter_map(|c| c.remedy.as_ref().map(|r| format!("{}: {r}\n", c.name)))
        .collect();
    if !fixes.is_empty() {
        text.push_str("\nTo fix\n");
        text.push_str(&fixes.concat());
    }
    text.push_str(if result.ready {
        "\nReady to trade.\n"
    } else {
        "\nNot ready to trade.\n"
    });
    text
}
