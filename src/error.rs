//! Command errors and process exit status.

use std::io;

use serde::Serialize;

/// Stable failure groups for agents; categories do not guarantee a safe retry.
#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Category {
    Validation,
    NotFound,
    RateLimit,
    Network,
    Unavailable,
    Api,
    Io,
    Internal,
}

#[derive(Debug, Serialize)]
pub struct CliError {
    pub category: Category,
    pub code: String,
    pub message: String,
    #[serde(skip)]
    pub exit_code: u8,
}

impl CliError {
    /// Preserve a machine-readable code and message from the API or runtime.
    pub fn new(category: Category, code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            category,
            code: code.into(),
            message: message.into(),
            exit_code: 1,
        }
    }

    /// Report invalid command-line input with a stable usage code and exit status.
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
