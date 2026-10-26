//! Public market-data streams. No credentials, cached state, or historical replay.

pub mod models;
pub mod params;

use std::{future::Future, io, time::Duration};

use futures_util::{SinkExt, StreamExt};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use tokio::net::TcpStream;
use tokio::time::{Instant, sleep, timeout};
use tokio_tungstenite::tungstenite::{self, Message as Frame};
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream, connect_async};

use crate::error::{Category, CliError};
use crate::models::{Book, Candle, MarkPriceCandle, Trade};
use crate::output::{self, OutputFormat};
use models::{AccountUpdate, MarketUpdate, Message, StreamEvent};
use params::WatchCommand;

pub const WS_URL: &str = "wss://data.pascal.trade/ws";
const HEARTBEAT: Duration = Duration::from_secs(20);
type Socket = WebSocketStream<MaybeTlsStream<TcpStream>>;

#[derive(Debug)]
pub enum Error {
    Api(CliError),
    Output(io::Error),
}

impl From<CliError> for Error {
    fn from(error: CliError) -> Self {
        Self::Api(error)
    }
}

impl From<io::Error> for Error {
    fn from(error: io::Error) -> Self {
        Self::Output(error)
    }
}

pub async fn run(
    command: &WatchCommand,
    wait: Duration,
    format: OutputFormat,
) -> Result<(), Error> {
    let mut out = io::stdout().lock();
    tokio::select! {
        result = stream(WS_URL, command, wait, |event| output::write_stream(&mut out, event, format)) => result,
        result = tokio::signal::ctrl_c() => result.map_err(Error::Output),
    }
}

/// The endpoint and event sink are injectable for local tests; the CLI uses WS_URL.
pub async fn stream(
    url: &str,
    command: &WatchCommand,
    wait: Duration,
    mut emit: impl FnMut(&StreamEvent) -> io::Result<()>,
) -> Result<(), Error> {
    let deadline = async {
        match command.options().duration {
            Some(seconds) => sleep(Duration::from_secs(seconds.get())).await,
            None => std::future::pending().await,
        }
    };
    tokio::select! {
        result = follow(url, command, wait, &mut emit) => result,
        () = deadline => Ok(()),
    }
}

async fn follow(
    url: &str,
    command: &WatchCommand,
    wait: Duration,
    emit: &mut impl FnMut(&StreamEvent) -> io::Result<()>,
) -> Result<(), Error> {
    let mut count = 0_u64;
    let mut connection = 0_u64;
    let mut delay = Duration::from_secs(1);
    loop {
        connection += 1;
        let previous_count = count;
        let error = match session(url, command, wait, connection, &mut count, emit).await {
            Ok(()) => return Ok(()),
            Err(Error::Api(error)) if error.retryable && !command.options().no_reconnect => error,
            Err(error) => return Err(error),
        };
        if count != previous_count {
            delay = Duration::from_secs(1);
        }
        emit(&StreamEvent::Reconnecting {
            error,
            retry_in_ms: delay.as_millis() as u64,
        })?;
        sleep(delay).await;
        delay = (delay * 2).min(Duration::from_secs(30));
    }
}

async fn session(
    url: &str,
    command: &WatchCommand,
    wait: Duration,
    connection: u64,
    count: &mut u64,
    emit: &mut impl FnMut(&StreamEvent) -> io::Result<()>,
) -> Result<(), Error> {
    let subscription = command.subscription()?;
    let (mut socket, _) = bounded(wait, connect_async(url)).await?;
    send(
        &mut socket,
        json!({"type":"subscribe", "channels":[subscription]}),
        wait,
    )
    .await?;
    emit(&StreamEvent::Connected {
        connection,
        subscription,
    })?;
    let mut heartbeat = tokio::time::interval(HEARTBEAT);
    heartbeat.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    heartbeat.reset();
    let idle_timeout = HEARTBEAT + wait;
    let idle_deadline = sleep(idle_timeout);
    tokio::pin!(idle_deadline);
    let mut snapshot_received = false;
    loop {
        tokio::select! {
            frame = socket.next() => {
                let frame = frame.ok_or_else(disconnected)?.map_err(transport_error)?;
                idle_deadline.as_mut().reset(Instant::now() + idle_timeout);
                match frame {
                    Frame::Text(text) => {
                        let value: Value = serde_json::from_str(&text)
                            .map_err(|_| invalid("Expected a JSON text message"))?;
                        if value["type"] == "pong" {
                            continue;
                        }
                        validate_message(command, &value)?;
                        if !snapshot_received && value["type"] != "snapshot" {
                            return Err(invalid("Expected a snapshot before updates on a fresh subscription").into());
                        }
                        snapshot_received = true;
                        emit(&StreamEvent::Message { connection, message: value })?;
                        *count = count.saturating_add(1);
                        if command.options().count.is_some_and(|limit| *count >= limit.get()) { return Ok(()); }
                    }
                    Frame::Ping(_) => { bounded(wait, socket.flush()).await?; }
                    Frame::Pong(_) => {}
                    Frame::Close(_) => return Err(disconnected().into()),
                    _ => return Err(invalid("Expected a JSON text message").into()),
                }
            }
            _ = heartbeat.tick() => {
                send(&mut socket, json!({"type":"ping"}), wait).await?;
            }
            () = &mut idle_deadline => return Err(timed_out().into()),
        }
    }
}

async fn send(socket: &mut Socket, value: Value, wait: Duration) -> Result<(), CliError> {
    bounded(wait, socket.send(Frame::Text(value.to_string().into()))).await
}

async fn bounded<T>(
    wait: Duration,
    future: impl Future<Output = Result<T, tungstenite::Error>>,
) -> Result<T, CliError> {
    timeout(wait, future)
        .await
        .map_err(|_| timed_out())?
        .map_err(transport_error)
}

/// Check the documented shape without reserializing or dropping additive API fields.
pub fn validate_message(command: &WatchCommand, value: &Value) -> Result<(), CliError> {
    if value["type"] == "error" {
        let code = value["data"]["code"]
            .as_str()
            .ok_or_else(|| invalid("Missing error code"))?;
        let message = value["data"]["message"]
            .as_str()
            .ok_or_else(|| invalid("Missing error message"))?;
        let mut error = crate::api::api_error(reqwest::StatusCode::OK, code.into(), message.into());
        error.details = Some(Box::new(value.clone()));
        return Err(error);
    }
    let message: Message<Value> = decode(value)?;
    if !matches!(message.kind.as_str(), "snapshot" | "update") {
        return Err(invalid("Expected a snapshot, update, or error"));
    }
    match command {
        WatchCommand::Book(_) => {
            decode::<Book>(&message.data)?;
        }
        WatchCommand::Trades(_) | WatchCommand::AllTrades(_) | WatchCommand::FilteredTrades(_) => {
            decode::<Vec<Trade>>(&message.data)?;
        }
        WatchCommand::Candles(_) => {
            decode::<Vec<Candle>>(&message.data)?;
        }
        WatchCommand::MarkPriceCandles(_) => {
            decode::<Vec<MarkPriceCandle>>(&message.data)?;
        }
        WatchCommand::Account(_) => {
            decode::<AccountUpdate>(&message.data)?;
        }
        WatchCommand::Markets(_) => {
            decode::<Vec<MarketUpdate>>(&message.data)?;
        }
    }
    Ok(())
}

fn decode<T: DeserializeOwned>(value: &Value) -> Result<T, CliError> {
    T::deserialize(value).map_err(|error| invalid(&format!("Invalid WebSocket payload: {error}")))
}

fn invalid(message: &str) -> CliError {
    CliError::new(Category::Api, "INVALID_RESPONSE", message)
}

fn timed_out() -> CliError {
    CliError::new(
        Category::Network,
        "TIMEOUT",
        "WebSocket connection, write, or inactivity timed out",
    )
}

fn disconnected() -> CliError {
    CliError::new(
        Category::Network,
        "STREAM_DISCONNECTED",
        "WebSocket disconnected; messages may have been missed",
    )
}

fn transport_error(error: tungstenite::Error) -> CliError {
    if let tungstenite::Error::Http(response) = &error {
        return crate::api::api_error(
            response.status(),
            format!("HTTP_{}", response.status().as_u16()),
            "WebSocket upgrade rejected".into(),
        );
    }
    let category = match error {
        tungstenite::Error::Io(_)
        | tungstenite::Error::ConnectionClosed
        | tungstenite::Error::Protocol(
            tungstenite::error::ProtocolError::ResetWithoutClosingHandshake,
        ) => Category::Network,
        _ => Category::Api,
    };
    CliError::new(category, "WEBSOCKET_ERROR", error.to_string())
}
