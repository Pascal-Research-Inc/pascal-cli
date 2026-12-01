//! Typed results and the versioned JSON contract, independent of rendering.

use std::borrow::Cow;

use schemars::JsonSchema;
use serde::Serialize;

use crate::api::Freshness;
use crate::error::CliError;

pub const SCHEMA_VERSION: u8 = 2;

/// Successful command response.
#[derive(Serialize, JsonSchema)]
pub struct Success<T> {
    #[schemars(extend("const" = true))]
    ok: bool,
    pub data: T,
    pub meta: Meta,
}

impl<T> Success<T> {
    pub fn new(data: T) -> Self {
        Self {
            ok: true,
            data,
            meta: Meta::default(),
        }
    }

    pub fn fetched(fetched: crate::api::Fetched<T>) -> Self {
        let mut result = Self::new(fetched.data);
        result.meta.freshness = fetched.freshness;
        result
    }

    pub fn map<U>(self, f: impl FnOnce(T) -> U) -> Success<U> {
        Success {
            ok: self.ok,
            data: f(self.data),
            meta: self.meta,
        }
    }
}

/// Response metadata. Freshness values retain the API's exact string encoding.
#[derive(Serialize, JsonSchema)]
pub struct Meta {
    /// Version of the CLI JSON contract, independent of the CLI release and API version.
    #[schemars(extend("const" = SCHEMA_VERSION))]
    schema_version: u8,
    #[serde(flatten)]
    pub freshness: Freshness,
    /// Number of results before the local limit was applied.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub total: Option<usize>,
    /// Whether the local limit omitted results.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub truncated: Option<bool>,
    /// Number of batch items that failed; each item reports its own result.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub failed: Option<usize>,
}

impl Default for Meta {
    fn default() -> Self {
        Self {
            schema_version: SCHEMA_VERSION,
            freshness: Freshness::default(),
            total: None,
            truncated: None,
            failed: None,
        }
    }
}

/// Failed command response, including argument validation failures.
#[derive(Serialize, JsonSchema)]
pub struct Failure<'a> {
    #[schemars(extend("const" = false))]
    ok: bool,
    error: Cow<'a, CliError>,
}

impl<'a> Failure<'a> {
    pub fn new(error: &'a CliError) -> Self {
        Self {
            ok: false,
            error: Cow::Borrowed(error),
        }
    }

    pub fn owned(error: CliError) -> Failure<'static> {
        Failure {
            ok: false,
            error: Cow::Owned(error),
        }
    }

    pub fn error(&self) -> &CliError {
        &self.error
    }
}

/// One batch item: the response its operation would have produced alone.
#[derive(Serialize, JsonSchema)]
#[serde(untagged)]
pub enum Item<T> {
    Success(Success<T>),
    Failure(Failure<'static>),
}

impl<T> Item<T> {
    pub fn failure(&self) -> Option<&Failure<'static>> {
        match self {
            Self::Failure(failure) => Some(failure),
            Self::Success(_) => None,
        }
    }

    pub fn failed(items: &[Self]) -> usize {
        items.iter().filter_map(Self::failure).count()
    }

    /// 0 when every item succeeded, 1 when any failed, 5 when any outcome is unknown.
    pub fn exit_code(items: &[Self]) -> u8 {
        items
            .iter()
            .filter_map(Self::failure)
            .map(|failure| failure.error().exit_code)
            .max()
            .unwrap_or(0)
    }
}
