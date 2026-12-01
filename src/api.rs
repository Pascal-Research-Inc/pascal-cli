//! Public API transport: bounded requests, envelope decoding, and errors.

use std::time::Duration;

use reqwest::{RequestBuilder, StatusCode};
use schemars::JsonSchema;
use serde::de::{self, DeserializeOwned};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::Value;

use crate::error::{Category, CliError};

pub const READ_URL: &str = "https://data.pascal.trade";
pub const WRITE_URL: &str = "https://trade.pascal.trade";

pub struct Client {
    http: reqwest::Client,
    read_url: String,
    write_url: String,
}

/// Freshness of the data, copied from the API response as exact strings.
#[derive(Debug, Default, Deserialize, Serialize, JsonSchema)]
pub struct Freshness {
    /// Global exchange sequence number of the data; higher is newer.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub seq: Option<String>,
    /// Matching engine time of the data, in Unix milliseconds.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub state_time_ms: Option<String>,
    /// API server time of the response, in Unix milliseconds.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub server_time_ms: Option<String>,
    /// API arrival timestamp, when provided on write responses.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub server_receive_time_ms: Option<String>,
}

pub struct Fetched<T> {
    pub data: T,
    pub freshness: Freshness,
}

/// An API object as returned, plus a typed view of it. The typed view checks the
/// response and drives rendering; output serializes the JSON unchanged, so fields
/// the CLI does not model pass through.
#[derive(JsonSchema)]
#[schemars(with = "T")]
pub struct Raw<T> {
    pub json: Value,
    pub typed: T,
}

impl<'de, T: DeserializeOwned> Deserialize<'de> for Raw<T> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let json = Value::deserialize(deserializer)?;
        let typed = T::deserialize(&json).map_err(de::Error::custom)?;
        Ok(Self { json, typed })
    }
}

impl<T> Serialize for Raw<T> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.json.serialize(serializer)
    }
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
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(|error| CliError::new(Category::Internal, "HTTP_CLIENT", error.to_string()))?;
        Ok(Self {
            http,
            read_url: read_url.trim_end_matches('/').to_owned(),
            write_url: WRITE_URL.into(),
        })
    }

    /// Inject a write endpoint for local contract tests; the binary uses production.
    pub fn with_write_url(mut self, url: &str) -> Self {
        self.write_url = url.trim_end_matches('/').into();
        self
    }

    /// Submit exactly one signed item and unwrap its batch envelope. Never retries.
    pub async fn write<T: DeserializeOwned>(
        &self,
        path: &str,
        body: &Value,
    ) -> Result<Fetched<T>, CliError> {
        let mut items = self.write_batch(path, body).await?;
        items.pop().expect("one result per submitted item")
    }

    /// Submit signed items in one request. Returns each item's result in request
    /// order, or one request-level error. Never retries.
    pub async fn write_batch<T: DeserializeOwned>(
        &self,
        path: &str,
        body: &Value,
    ) -> Result<Vec<Result<Fetched<T>, CliError>>, CliError> {
        let submitted = body.as_array().map_or(0, Vec::len);
        let response = self
            .http
            .post(format!("{}{path}", self.write_url))
            .json(body)
            .send()
            .await
            .map_err(transport_error)?;
        let status = response.status();
        let bytes = response.bytes().await.map_err(transport_error)?;
        let value: Value = serde_json::from_slice(&bytes).map_err(|_| http_or_invalid(status))?;
        match value {
            Value::Array(items) if items.len() == submitted => Ok(items
                .into_iter()
                .map(|item| write_result(status, item))
                .collect()),
            // Request-level rejections use a single error envelope instead of a batch.
            Value::Object(_) if value["status"] == "error" => {
                Err(match write_result::<Value>(status, value) {
                    Err(error) => error,
                    Ok(_) => http_or_invalid(status),
                })
            }
            _ => Err(http_or_invalid(status)),
        }
    }

    pub async fn get<T: DeserializeOwned>(&self, path: &str) -> Result<Fetched<T>, CliError> {
        self.send(self.http.get(format!("{}{path}", self.read_url)))
            .await
    }

    pub async fn query<T: DeserializeOwned>(
        &self,
        path: &str,
        query: &impl Serialize,
    ) -> Result<Fetched<T>, CliError> {
        self.send(
            self.http
                .get(format!("{}{path}", self.read_url))
                .query(query),
        )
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

/// Decode one write envelope. HTTP 200 means at least one item in the batch succeeded.
fn write_result<T: DeserializeOwned>(
    status: StatusCode,
    envelope: Value,
) -> Result<Fetched<T>, CliError> {
    let envelope: Envelope<T> =
        serde_json::from_value(envelope).map_err(|_| http_or_invalid(status))?;
    match envelope.result {
        ApiResult::Success(data) if status.is_success() => Ok(Fetched {
            data,
            freshness: envelope.freshness,
        }),
        ApiResult::Success(_) => Err(http_error(status)),
        ApiResult::Error { code, message } => {
            let mut error = api_error(status, code, message);
            if status.is_server_error() {
                error.category = Category::Unavailable;
            }
            Err(error)
        }
    }
}

fn http_or_invalid(status: StatusCode) -> CliError {
    if status.is_success() {
        CliError::new(
            Category::Api,
            "INVALID_RESPONSE",
            "Invalid write response; the operation may have applied",
        )
    } else {
        http_error(status)
    }
}

fn http_error(status: StatusCode) -> CliError {
    api_error(
        status,
        format!("HTTP_{}", status.as_u16()),
        format!("API returned HTTP {status}."),
    )
}

pub(crate) fn api_error(status: StatusCode, code: String, message: String) -> CliError {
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
