//! Command errors.

use std::io;

use schemars::JsonSchema;
use serde::Serialize;
use serde_json::Value;

/// Failure group. Categories do not guarantee that repeating an operation is safe.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Category {
    /// The request was invalid; correct it before trying again.
    Validation,
    /// The requested symbol or command does not exist.
    NotFound,
    /// Too many requests; slow down before retrying.
    RateLimit,
    /// The request did not complete, such as a timeout or connection failure.
    Network,
    /// The API is temporarily unavailable; retry after a delay.
    Unavailable,
    /// Any other API error, including unexpected responses.
    Api,
    /// Writing output failed.
    Io,
    /// The CLI failed locally.
    Internal,
    /// A submitted write may have applied. Inspect account state before another write.
    UnknownOutcome,
}

/// A failed command.
#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct CliError {
    pub category: Category,
    /// Stable code: Pascal's API error code, such as `SYMBOL_NOT_FOUND`, or a CLI code,
    /// such as `TIMEOUT`, `NETWORK_ERROR`, `INVALID_RESPONSE`, or `HTTP_<status>`.
    pub code: String,
    /// Human-readable detail; may change between versions.
    pub message: String,
    /// Whether repeating the same read later may succeed.
    pub retryable: bool,
    /// Public failure context, including write reconciliation details. Never includes key material.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub details: Option<Box<Value>>,
    #[serde(skip)]
    pub exit_code: u8,
}

impl CliError {
    pub fn new(category: Category, code: impl Into<String>, message: impl Into<String>) -> Self {
        let retryable = matches!(
            category,
            Category::RateLimit | Category::Network | Category::Unavailable
        );
        Self {
            category,
            code: code.into(),
            message: message.into(),
            retryable,
            details: None,
            exit_code: 1,
        }
    }

    pub fn usage(message: impl Into<String>) -> Self {
        Self {
            exit_code: 2,
            ..Self::new(Category::Validation, "USAGE", message)
        }
    }

    /// Report a failure to write or serialize command output.
    pub fn output(error: io::Error) -> Self {
        Self::new(
            Category::Io,
            "OUTPUT_FAILED",
            format!("Could not write output: {error}"),
        )
    }
}
