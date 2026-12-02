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
                CommandResult::AccountGet(r) => {
                    reads::account(&r.data.account.typed, r.data.symbol.is_some())
                }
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

/// Format Unix milliseconds as a UTC time, such as `2026-12-01 14:05:09`. Text that
/// is not a timestamp is shown unchanged.
pub fn utc(ms: &str) -> String {
    let Ok(ms) = ms.parse::<i64>() else {
        return ms.to_owned();
    };
    let seconds = ms.div_euclid(1000);
    let (days, time) = (seconds.div_euclid(86_400), seconds.rem_euclid(86_400));
    // Days since 1970 to a calendar date (Howard Hinnant's civil_from_days).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let day_of_era = z.rem_euclid(146_097);
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted_month = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * shifted_month + 2) / 5 + 1;
    let month = if shifted_month < 10 {
        shifted_month + 3
    } else {
        shifted_month - 9
    };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02} {:02}:{:02}:{:02}",
        time / 3600,
        time % 3600 / 60,
        time % 60
    )
}

/// A signed decimal string with at most six decimal places, in millionths.
pub fn micro(value: &str) -> Option<i128> {
    let (sign, digits) = match value.strip_prefix('-') {
        Some(digits) => (-1, digits),
        None => (1, value),
    };
    let (whole, fraction) = digits.split_once('.').unwrap_or((digits, ""));
    if !whole.bytes().all(|c| c.is_ascii_digit())
        || fraction.len() > 6
        || !fraction.bytes().all(|c| c.is_ascii_digit())
    {
        return None;
    }
    let micro =
        whole.parse::<i128>().ok()? * 1_000_000 + format!("{fraction:0<6}").parse::<i128>().ok()?;
    Some(sign * micro)
}

/// Millionths as a decimal string with six places, such as `-1.250000`.
pub fn decimal(micro: i128) -> String {
    let sign = if micro < 0 { "-" } else { "" };
    let micro = micro.abs();
    format!("{sign}{}.{:06}", micro / 1_000_000, micro % 1_000_000)
}

/// The other outcome's price, 1 minus this one; `-` when it is not a price.
pub fn opposite(price: &str) -> String {
    price
        .parse::<crate::params::orders::Price>()
        .map_or_else(|_| "-".into(), |p| p.complement().to_string())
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

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{decimal, history, markets, micro, opposite, reads, utc};

    #[test]
    fn times_are_utc_and_other_text_is_unchanged() {
        assert_eq!(utc("0"), "1970-01-01 00:00:00");
        assert_eq!(utc("951782400000"), "2000-02-29 00:00:00");
        assert_eq!(utc("1731536000123"), "2024-11-13 22:13:20");
        assert_eq!(utc("-1000"), "1969-12-31 23:59:59");
        assert_eq!(utc("soon"), "soon");
        assert_eq!(opposite("0.139000"), "0.861000");
        assert_eq!(opposite("1"), "0.000000");
        assert_eq!(opposite("-"), "-");
        assert_eq!(micro("-1.5").map(decimal).as_deref(), Some("-1.500000"));
        assert_eq!(micro("0.000001").map(decimal).as_deref(), Some("0.000001"));
        assert_eq!(micro("-0.000000").map(decimal).as_deref(), Some("0.000000"));
        assert_eq!(micro("1.0000001"), None);
        assert_eq!(micro("1e3"), None);
    }

    #[test]
    fn the_book_is_a_ladder_with_the_spread_between_asks_and_bids() {
        let book = serde_json::from_value(json!({
            "bids": [["0.139000", "614"], ["0.128000", "3395"]],
            "asks": [["0.149000", "5"], ["0.150000", "1413"]]
        }))
        .expect("book");
        let text = reads::book(&book);
        let lines: Vec<_> = text.lines().collect();
        assert_eq!(lines[0], "SIDE    YES PRICE  CONTRACTS  NO PRICE");
        assert_eq!(lines[1], "ASK     0.150000   1413       0.850000");
        assert_eq!(lines[2], "ASK     0.149000   5          0.851000");
        assert_eq!(lines[3], "SPREAD  0.010000");
        assert_eq!(lines[4], "BID     0.139000   614        0.861000");
        assert_eq!(lines[5], "BID     0.128000   3395       0.872000");
    }

    #[test]
    fn positions_show_the_outcome_held_at_its_own_prices_and_pnl_after_fees() {
        let mut yes = position("A.YES", "2000", "0.200000", "0.038000");
        yes["cumulative_fees_usd"] = json!("-0.010000");
        let mut no = position("B.NO", "-50", "0.300000", "0.250000");
        no["realized_pnl_usd"] = json!("0.500000");
        no["unrealized_pnl_usd"] = json!("-1.250000");
        no["cumulative_fees_usd"] = json!("0.020000");
        let account = serde_json::from_value(json!({
            "orders": [], "pending_deposits": [], "pending_withdrawals": [],
            "positions": [yes, no]
        }))
        .expect("account");
        let text = reads::account(&account, false);
        assert!(text.contains("PNL USD (AFTER FEES)"));
        // A maker rebate adds to PnL; fees paid subtract from realized plus unrealized.
        assert!(text.contains("A.YES   Yes      2000       0.200000   0.038000  1.010000"));
        assert!(text.contains("B.NO    No       50         0.700000   0.750000  -0.770000"));
    }

    #[test]
    fn account_value_is_free_collateral_plus_positions_at_the_mark() {
        let account = serde_json::from_value(json!({
            "collateral_usd": "1.150000",
            "orders": [], "pending_deposits": [], "pending_withdrawals": [],
            "positions": [
                // 2000 Yes at a 0.038 mark is worth 76; 50 No at a 0.25 mark is worth 37.5.
                position("A.YES", "2000", "0.200000", "0.038000"),
                position("B.NO", "-50", "0.300000", "0.250000"),
            ]
        }))
        .expect("account");
        let all = reads::account(&account, false);
        assert!(all.contains("Account value USD") && all.contains("114.650000"));
        assert!(all.contains("Free collateral USD") && all.contains("1.150000"));
        assert!(all.contains("Positions value USD") && all.contains("113.500000"));
        let one = reads::account(&account, true);
        assert!(!one.contains("Account value"));
        assert!(one.contains("Positions value USD (this market)"));
    }

    fn position(symbol: &str, size: &str, entry: &str, mark: &str) -> serde_json::Value {
        json!({"symbol": symbol, "size": size, "average_entry_price": entry, "mark_price": mark,
            "cumulative_increasing_contracts": "0", "cumulative_increasing_notional_usd": "0",
            "cumulative_reducing_contracts": "0", "cumulative_reducing_notional_usd": "0",
            "cumulative_fees_usd": "0", "realized_pnl_usd": "0", "unrealized_pnl_usd": "1.000000",
            "seq": "1", "update_seq": "1", "open_ts_ms": "0", "update_ts_ms": "0"})
    }

    /// The public example market, with its interest and resolution replaced.
    fn market(
        symbol: &str,
        long: &str,
        short: &str,
        resolution: Option<&str>,
    ) -> serde_json::Value {
        let examples: serde_json::Value =
            serde_json::from_str(include_str!("../tests/fixtures/reads.json")).expect("examples");
        let mut market = examples["markets"]["data"][0].clone();
        market["symbol"] = json!(symbol);
        market["long_interest"] = json!(long);
        market["short_interest"] = json!(short);
        market["resolution"] = resolution.map_or(
            serde_json::Value::Null,
            |price| json!({"price": price, "seq": "1", "market_resolution_ts_ms": "0"}),
        );
        market
    }

    #[test]
    fn open_interest_is_one_line_unless_long_and_short_differ() {
        let get = |long, short| {
            markets::get(&serde_json::from_value(market("A.B", long, short, None)).expect("market"))
        };
        let normal = get("250", "250");
        assert!(normal.contains("Open interest") && normal.contains("250"));
        assert!(!normal.contains("Long interest"));
        let mece = get("57633", "0");
        assert!(mece.contains("Long interest") && mece.contains("57633"));
        assert!(mece.contains("Short interest"));
        assert!(!mece.contains("Open interest"));
    }

    #[test]
    fn market_tables_mark_resolved_markets_only_when_there_are_some() {
        let table = |markets: Vec<serde_json::Value>| {
            markets::list(&serde_json::from_value::<Vec<_>>(json!(markets)).expect("markets"))
        };
        let live = table(vec![market("A.LIVE", "1", "1", None)]);
        assert!(!live.contains("STATUS"));
        let mixed = table(vec![
            market("A.LIVE", "1", "1", None),
            market("A.WON", "1", "1", Some("1.000000")),
            market("A.LOST", "1", "1", Some("0.000000")),
            market("A.HALF", "1", "1", Some("0.500000")),
        ]);
        let status = |symbol: &str| {
            let line = mixed.lines().find(|l| l.starts_with(symbol)).expect("row");
            line.split("  ")
                .map(str::trim)
                .filter(|c| !c.is_empty())
                .nth(3)
                .expect("status")
                .to_owned()
        };
        assert!(mixed.lines().next().expect("header").contains("STATUS"));
        assert_eq!(status("A.LIVE"), "live");
        assert_eq!(status("A.WON"), "resolved Yes");
        assert_eq!(status("A.LOST"), "resolved No");
        assert_eq!(status("A.HALF"), "resolved 0.500000");
    }

    #[test]
    fn pnl_reports_each_series_change_exactly() {
        let series =
            |start: &str, end: &str| json!([["1764547200000", start], ["1765152000000", end]]);
        let history = serde_json::from_value(json!({"items": [{"timeframe": "week", "data": {
            "account_value_history": series("100.000000", "98.250000"),
            "total_pnl_history": series("-1.5", "2.000001"),
            "trading_pnl_history": series("0", "0"),
            "referral_rewards_received_history": [],
            "builder_fees_received_history": [],
            "user_rewards_received_history": []
        }}]}))
        .expect("history");
        let text = history::pnl(&history);
        assert!(text.contains("Last 7 days, 2025-12-01 00:00:00 to 2025-12-08 00:00:00 UTC"));
        assert!(text.contains("Account value  100.000000  98.250000  -1.750000"));
        assert!(text.contains("Total PnL      -1.5        2.000001   +3.500001"));
        assert!(text.contains("Trading PnL    0           0          +0.000000"));
        assert!(!text.contains("Referral rewards"));
    }
}
