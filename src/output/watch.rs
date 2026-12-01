//! Append-only human stream output. Book updates display changed levels, not a rebuilt book.

use std::io::{self, Write};

use serde_json::Value;

use super::{OutputFormat, details, sanitize, table, utc, write_json};
use crate::response::Success;
use crate::watch::models::StreamEvent;

pub fn write_stream(
    out: &mut impl Write,
    event: &StreamEvent,
    format: OutputFormat,
) -> io::Result<()> {
    if matches!(format, OutputFormat::Json) {
        return write_json(out, &Success::new(event));
    }
    match event {
        StreamEvent::Connected {
            connection,
            subscription,
        } => {
            writeln!(
                out,
                "Connected #{connection}: {subscription}; awaiting snapshot"
            )?;
        }
        StreamEvent::Reconnecting { error, retry_in_ms } => {
            writeln!(
                out,
                "{} [{}]. Messages may have been missed; discard prior state. Reconnecting in {retry_in_ms} ms.",
                sanitize(&error.message),
                sanitize(&error.code)
            )?;
        }
        StreamEvent::Message {
            connection,
            message,
        } => {
            out.write_all(
                details(&[
                    ("Connection", connection.to_string()),
                    ("Channel", cell(&message["channel"])),
                    ("Type", cell(&message["type"])),
                    (
                        "Target",
                        cell(
                            message
                                .get("symbol")
                                .or_else(|| message.get("owner"))
                                .unwrap_or(&Value::Null),
                        ),
                    ),
                    ("Sequence", cell(&message["seq"])),
                    ("State time (UTC)", utc(&cell(&message["state_time_ms"]))),
                ])
                .as_bytes(),
            )?;
            out.write_all(payload(message).as_bytes())?;
            writeln!(out)?;
        }
    }
    out.flush()
}

fn cell(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Null => "-".into(),
        value => value.to_string(),
    }
}

fn payload(message: &Value) -> String {
    let data = &message["data"];
    match message["channel"].as_str() {
        Some("book") => {
            let rows = [("bids", "BID"), ("asks", "ASK")]
                .into_iter()
                .flat_map(|(key, side)| {
                    data[key]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .map(move |level| vec![side.into(), cell(&level[0]), cell(&level[1])])
                })
                .collect::<Vec<_>>();
            let mut text = table(&["SIDE", "PRICE", "CONTRACTS (0 = REMOVE)"], &rows);
            if let Some(spec) = data.get("spec") {
                text.push_str(&format!("Spec: {spec}\n"));
            }
            text
        }
        Some("trades" | "all_trades" | "filtered_trades") => rows(
            data,
            &[
                ("TRADE ID", "trade_id"),
                ("SYMBOL", "symbol"),
                ("TAKER", "taker_side"),
                ("PRICE", "price"),
                ("CONTRACTS", "size"),
                ("TIME (UTC)", "trade_ts_ms"),
            ],
        ),
        Some("candles" | "mark_price_candles") => rows(
            data,
            &[
                ("OPEN TIME (UTC)", "time"),
                ("OPEN", "open"),
                ("HIGH", "high"),
                ("LOW", "low"),
                ("CLOSE", "close"),
                ("VOLUME", "volume"),
            ],
        ),
        // Preserve every account change and market attribute in the human view too.
        _ => serde_json::to_string_pretty(data).expect("JSON value") + "\n",
    }
}

fn rows(data: &Value, columns: &[(&str, &str)]) -> String {
    let headers = columns
        .iter()
        .map(|(header, _)| *header)
        .collect::<Vec<_>>();
    let rows = data
        .as_array()
        .into_iter()
        .flatten()
        .map(|item| {
            columns
                .iter()
                .map(|(header, key)| {
                    let value = cell(&item[key]);
                    if header.contains("(UTC)") {
                        utc(&value)
                    } else {
                        value
                    }
                })
                .collect()
        })
        .collect::<Vec<_>>();
    table(&headers, &rows)
}
