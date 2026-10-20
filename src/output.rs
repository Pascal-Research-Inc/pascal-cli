//! Result formatting. Diagnostics and human-readable errors use stderr.

use std::io::{self, IsTerminal, Write};

use clap::ValueEnum;
use serde::Serialize;
use serde_json::{Map, Value};

use crate::api::Freshness;
use crate::error::CliError;

pub const OUTPUT_ENV: &str = "PASCAL_CLI_OUTPUT";

#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum OutputFormat {
    /// One JSON response
    Json,
    /// Human-readable output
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

/// Project the same fields for both JSON and human-readable output.
pub struct Fields(Option<Vec<String>>);

impl Fields {
    pub fn parse(value: &str, available: &[&str]) -> Result<Self, CliError> {
        if value.trim() == "all" {
            return Ok(Self(None));
        }
        let mut fields = Vec::new();
        for field in value.split(',').map(str::trim) {
            if !available.contains(&field) {
                return Err(CliError::usage(format!(
                    "Unknown field {field:?}. Use 'all' alone or choose from: {}.",
                    available.join(", ")
                )));
            }
            if !fields.iter().any(|selected| selected == field) {
                fields.push(field.to_owned());
            }
        }
        Ok(Self(Some(fields)))
    }

    pub fn project(&self, mut row: Map<String, Value>) -> Map<String, Value> {
        match &self.0 {
            None => row,
            Some(fields) => fields
                .iter()
                .map(|field| (field.clone(), row.remove(field).unwrap_or(Value::Null)))
                .collect(),
        }
    }
}

/// Objects become key/value lines; arrays become tables with columns in data order.
fn render_human(out: &mut impl Write, data: &Value) -> io::Result<()> {
    let table: Vec<Vec<String>> = match data {
        Value::Object(object) if !object.is_empty() => object
            .iter()
            .map(|(key, value)| vec![key.clone(), cell(value)])
            .collect(),
        Value::Array(rows) => {
            if rows.is_empty() {
                return writeln!(out, "No results found.");
            }
            let mut columns = Vec::new();
            if rows.iter().all(Value::is_object) {
                for key in rows
                    .iter()
                    .filter_map(Value::as_object)
                    .flat_map(|row| row.keys())
                {
                    if !columns.contains(&key.as_str()) {
                        columns.push(key.as_str());
                    }
                }
            }
            if columns.is_empty() {
                std::iter::once(vec!["VALUE".into()])
                    .chain(rows.iter().map(|row| vec![cell(row)]))
                    .collect()
            } else {
                let headers = columns
                    .iter()
                    .map(|field| field.replace('_', " ").to_uppercase());
                std::iter::once(headers.collect())
                    .chain(
                        rows.iter()
                            .map(|row| columns.iter().map(|field| cell(&row[*field])).collect()),
                    )
                    .collect()
            }
        }
        value => return writeln!(out, "{}", cell(value)),
    };
    write_table(out, &table)
}

fn write_table(out: &mut impl Write, rows: &[Vec<String>]) -> io::Result<()> {
    let widths: Vec<_> = (0..rows[0].len())
        .map(|column| {
            rows.iter()
                .map(|row| row[column].chars().count())
                .max()
                .unwrap_or(0)
        })
        .collect();
    for row in rows {
        for (column, value) in row.iter().enumerate() {
            if column > 0 {
                write!(out, "  ")?;
            }
            if column + 1 == row.len() {
                write!(out, "{value}")?;
            } else {
                write!(out, "{value:<width$}", width = widths[column])?;
            }
        }
        writeln!(out)?;
    }
    Ok(())
}

fn cell(value: &Value) -> String {
    match value {
        Value::Null => "-".into(),
        Value::String(value) => value.replace(['\n', '\r', '\t'], " "),
        value => value.to_string(),
    }
}

#[derive(Serialize)]
pub struct Success {
    ok: bool,
    pub data: Value,
    pub meta: Meta,
}

impl Success {
    pub fn new(data: Value) -> Self {
        Self {
            ok: true,
            data,
            meta: Meta {
                schema_version: 1,
                ..Meta::default()
            },
        }
    }
}

/// Commands add metadata as needed; planned paginated reads will add cursors here.
#[derive(Default, Serialize)]
pub struct Meta {
    schema_version: u8,
    #[serde(flatten)]
    pub freshness: Freshness,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub total: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub truncated: Option<bool>,
}

#[derive(Serialize)]
struct Failure<'a> {
    ok: bool,
    error: &'a CliError,
}

// Watch commands will own their NDJSON lifecycle rather than using a single response.
pub fn print_success(success: &Success, format: OutputFormat) -> io::Result<()> {
    let mut stdout = io::stdout().lock();
    match format {
        OutputFormat::Json => write_json(&mut stdout, success),
        OutputFormat::Table => {
            render_human(&mut stdout, &success.data)?;
            stdout.flush()
        }
    }
}

pub fn print_error(error: &CliError, format: OutputFormat) -> io::Result<()> {
    match format {
        OutputFormat::Json => write_json(&mut io::stdout().lock(), &Failure { ok: false, error }),
        OutputFormat::Table => write_line(
            &mut io::stderr().lock(),
            &format!("error: {} [{}]", error.message, error.code),
        ),
    }
}

fn write_json(out: &mut impl Write, value: &impl Serialize) -> io::Result<()> {
    let text = serde_json::to_string(value).map_err(io::Error::other)?;
    write_line(out, &text)
}

fn write_line(out: &mut impl Write, text: &str) -> io::Result<()> {
    writeln!(out, "{text}")?;
    out.flush()
}

#[cfg(test)]
mod tests {
    use super::render_human;
    use serde_json::json;

    #[test]
    fn generic_rendering_handles_missing_fields_empty_results_and_nested_values() {
        for (data, expected) in [
            (json!([]), "No results found.\n"),
            (json!({}), "{}\n"),
            (json!([{"a": "x"}, {"b": "y"}]), "A  B\nx  -\n-  y\n"),
            (json!(["x", 7]), "VALUE\nx\n7\n"),
            (json!([{"x": 1}, false]), "VALUE\n{\"x\":1}\nfalse\n"),
            (json!(true), "true\n"),
            (
                json!({"first": "hello\nworld", "nested": {"a": 1}, "missing": null}),
                "first    hello world\nnested   {\"a\":1}\nmissing  -\n",
            ),
        ] {
            let mut output = Vec::new();
            render_human(&mut output, &data).expect("render human output");
            assert_eq!(String::from_utf8(output).expect("UTF-8 output"), expected);
        }
    }
}
