//! Public read API transport: bounded requests, envelope decoding, and errors.
//!
//! Read commands reuse `get` and `post`. Signed writes will use a separate write URL
//! and credentials module; signing and order reconciliation belong above transport.

use std::time::Duration;

use reqwest::{RequestBuilder, StatusCode};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::error::{Category, CliError};

pub const READ_URL: &str = "https://data.pascal.trade";

pub struct Client {
    http: reqwest::Client,
    read_url: String,
}

/// Preserve the API's exact sequence numbers and timestamps as strings.
#[derive(Debug, Default, Deserialize, Serialize)]
pub struct Freshness {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub seq: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub state_time_ms: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub server_time_ms: Option<String>,
}

pub struct Fetched<T> {
    pub data: T,
    pub freshness: Freshness,
}

#[derive(Deserialize)]
struct Envelope<T> {
    #[serde(flatten)]
    result: ApiResult<T>,
    #[serde(flatten)]
    freshness: Freshness,
}

#[derive(Deserialize)]
#[serde(tag = "status", content = "data", rename_all = "snake_case")]
enum ApiResult<T> {
    Success(T),
    Error { code: String, message: String },
}

impl Client {
    pub fn new(read_url: &str, timeout: Duration) -> Result<Self, CliError> {
        let http = reqwest::Client::builder()
            .user_agent(concat!("pascal-cli/", env!("CARGO_PKG_VERSION")))
            // Covers connecting and reading the complete response body.
            .timeout(timeout)
            .retry(reqwest::retry::never())
            .build()
            .map_err(|error| CliError::new(Category::Internal, "HTTP_CLIENT", error.to_string()))?;
        Ok(Self {
            http,
            read_url: read_url.trim_end_matches('/').to_owned(),
        })
    }

    pub async fn get<T: DeserializeOwned>(&self, path: &str) -> Result<Fetched<T>, CliError> {
        self.send(self.http.get(format!("{}{path}", self.read_url)))
            .await
    }

    /// Some public reads, such as exact-symbol search, take a JSON request body.
    pub async fn post<T: DeserializeOwned>(
        &self,
        path: &str,
        body: &impl Serialize,
    ) -> Result<Fetched<T>, CliError> {
        self.send(
            self.http
                .post(format!("{}{path}", self.read_url))
                .json(body),
        )
        .await
    }

    /// Make one request without retries and decode Pascal's success/error envelope.
    async fn send<T: DeserializeOwned>(
        &self,
        request: RequestBuilder,
    ) -> Result<Fetched<T>, CliError> {
        let response = request.send().await.map_err(transport_error)?;
        let status = response.status();
        let body = response.bytes().await.map_err(transport_error)?;
        let envelope: Envelope<T> = serde_json::from_slice(&body).map_err(|error| {
            if status.is_success() {
                CliError::new(
                    Category::Api,
                    "INVALID_RESPONSE",
                    format!("Invalid API response: {error}"),
                )
            } else {
                http_error(status)
            }
        })?;
        match envelope.result {
            ApiResult::Success(data) if status.is_success() => Ok(Fetched {
                data,
                freshness: envelope.freshness,
            }),
            ApiResult::Success(_) => Err(http_error(status)),
            ApiResult::Error { code, message } => Err(api_error(status, code, message)),
        }
    }
}

fn http_error(status: StatusCode) -> CliError {
    api_error(
        status,
        format!("HTTP_{}", status.as_u16()),
        format!("API returned HTTP {status}."),
    )
}

fn api_error(status: StatusCode, code: String, message: String) -> CliError {
    // Known API codes take precedence; HTTP status classifies unknown codes too.
    let category = match code.as_str() {
        "INVALID_JSON" | "INVALID_REQUEST" => Category::Validation,
        "SYMBOL_NOT_FOUND" => Category::NotFound,
        "RATE_LIMITED" => Category::RateLimit,
        "NOT_READY"
        | "BACKPRESSURE"
        | "HISTORY_NOT_READY"
        | "BAD_GATEWAY"
        | "SERVICE_UNAVAILABLE"
        | "TIMEOUT" => Category::Unavailable,
        _ => match status {
            StatusCode::TOO_MANY_REQUESTS => Category::RateLimit,
            StatusCode::BAD_GATEWAY
            | StatusCode::SERVICE_UNAVAILABLE
            | StatusCode::GATEWAY_TIMEOUT => Category::Unavailable,
            _ => Category::Api,
        },
    };
    CliError::new(category, code, message)
}

fn transport_error(error: reqwest::Error) -> CliError {
    let code = if error.is_timeout() {
        "TIMEOUT"
    } else {
        "NETWORK_ERROR"
    };
    CliError::new(Category::Network, code, error.to_string())
}
