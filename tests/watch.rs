//! Public documentation fixtures and real local WebSocket protocol tests.

use std::{io, time::Duration};

use clap::Parser;
use futures_util::{SinkExt, StreamExt};
use pascal_cli::cli::{Cli, Command};
use pascal_cli::commands::schema;
use pascal_cli::output::{self, OutputFormat};
use pascal_cli::params::SchemaParams;
use pascal_cli::response::Success;
use pascal_cli::watch::{self, Error, models::StreamEvent, params::WatchCommand};
use serde_json::{Value, json};
use tokio::net::{TcpListener, TcpStream};
use tokio_tungstenite::tungstenite::{
    Message,
    protocol::{CloseFrame, frame::coding::CloseCode},
};
use tokio_tungstenite::{WebSocketStream, accept_async};

const SYMBOL: &str = "SIM_EVENT_1.MARKET_1";
const OWNER: &str = "GmaDrppBC7P5ARKV8g3djiwP89vz1jLK23V2GBjuAEGB";

fn command(args: &[&str]) -> WatchCommand {
    let cli = Cli::try_parse_from([&["pascal", "watch"], args].concat()).expect("watch arguments");
    let Command::Watch(command) = cli.command else {
        panic!("watch")
    };
    command
}

fn fixtures() -> Vec<Value> {
    serde_json::from_str(include_str!("fixtures/websocket.json")).expect("public examples")
}

fn example(channel: &str, kind: &str) -> Value {
    fixtures()
        .into_iter()
        .find(|v| v["channel"] == channel && v["type"] == kind)
        .expect("example")
}

fn args(channel: &str) -> Vec<&str> {
    match channel {
        "book" => vec!["book", SYMBOL],
        "trades" => vec!["trades", SYMBOL],
        "all_trades" => vec!["all-trades"],
        "filtered_trades" => vec!["filtered-trades"],
        "candles" => vec!["candles", SYMBOL, "--interval", "1m"],
        "mark_price_candles" => vec!["mark-price-candles", SYMBOL, "--interval", "1m"],
        "account" => vec!["account", "--owner", OWNER],
        "market_update" => vec!["markets"],
        _ => panic!("unknown public channel"),
    }
}

#[test]
fn public_examples_match_runtime_models_and_stream_schemas() {
    let catalog = schema::run(&SchemaParams {
        command: vec!["watch".into()],
    })
    .expect("watch catalog")
    .data;
    let envelope = jsonschema::validator_for(&catalog.stream).expect("stream schema");
    assert_eq!(catalog.commands.len(), 8);
    let mut examples = fixtures();
    let mut filtered = example("all_trades", "snapshot");
    filtered["channel"] = json!("filtered_trades");
    examples.push(filtered);
    let account = json!({"channel":"account", "owner":OWNER, "type":"update", "data":{"collateral_usd":"0.000000", "new_field":null}});
    examples.push(account);
    for message in examples {
        let channel = message["channel"].as_str().expect("channel");
        let args = args(channel);
        let command = command(&args);
        if message["type"] == "error" {
            let error = watch::validate_message(&command, &message).expect_err("public rejection");
            assert_eq!(error.code, "SYMBOL_NOT_FOUND");
            assert!(!error.retryable);
            assert_eq!(error.details.as_deref(), Some(&message));
            continue;
        }
        watch::validate_message(&command, &message).expect("documented payload");
        let definition = catalog
            .commands
            .iter()
            .find(|c| c.command == format!("watch {}", args[0]))
            .expect("command schema");
        jsonschema::validator_for(&definition.output)
            .expect("payload schema")
            .validate(&message["data"])
            .expect("payload conforms");
        let mut out = Vec::new();
        output::write_stream(
            &mut out,
            &StreamEvent::Message {
                connection: 1,
                message: message.clone(),
            },
            OutputFormat::Json,
        )
        .expect("JSON line");
        let result: Value = serde_json::from_slice(&out).expect("one JSON envelope");
        assert_eq!(
            result["data"]["message"], message,
            "exact API JSON retained"
        );
        assert_eq!(out.last(), Some(&b'\n'));
        envelope
            .validate(&result)
            .expect("stream envelope conforms");
    }
    for (input, valid) in [
        (json!({"symbol":SYMBOL}), true),
        (json!({"symbol":SYMBOL,"count":0}), false),
        (json!({"symbol":SYMBOL,"duration":0}), false),
        (json!({"symbol":SYMBOL,"unknown":1}), false),
    ] {
        let definition = catalog
            .commands
            .iter()
            .find(|c| c.command == "watch book")
            .expect("book schema");
        assert_eq!(
            jsonschema::validator_for(&definition.input)
                .expect("input schema")
                .is_valid(&input),
            valid
        );
        assert_eq!(
            serde_json::from_value::<watch::params::MarketParams>(input).is_ok(),
            valid
        );
    }
}

async fn listener() -> (TcpListener, String) {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("local WebSocket server");
    let url = format!("ws://{}/ws", listener.local_addr().expect("address"));
    (listener, url)
}

async fn accept(listener: &TcpListener) -> WebSocketStream<TcpStream> {
    let (tcp, _) = listener.accept().await.expect("TCP connection");
    accept_async(tcp).await.expect("WebSocket upgrade")
}

async fn receive(socket: &mut WebSocketStream<TcpStream>) -> Value {
    let frame = socket.next().await.expect("frame").expect("valid frame");
    serde_json::from_str(frame.to_text().expect("text")).expect("JSON")
}

async fn send(socket: &mut WebSocketStream<TcpStream>, value: &Value) {
    socket
        .send(Message::Text(value.to_string().into()))
        .await
        .expect("send");
}

#[tokio::test]
async fn every_channel_subscribes_and_streams_snapshots_and_updates_losslessly() {
    for channel in [
        "book",
        "trades",
        "all_trades",
        "filtered_trades",
        "candles",
        "mark_price_candles",
        "account",
        "market_update",
    ] {
        let (listener, url) = listener().await;
        let mut snapshot = match channel {
            "filtered_trades" => example("all_trades", "snapshot"),
            "account" => {
                let reads: Value = serde_json::from_str(include_str!("fixtures/reads.json"))
                    .expect("REST examples");
                json!({"channel":"account", "owner":OWNER, "type":"snapshot", "data":reads["account"]["data"]})
            }
            _ => fixtures()
                .into_iter()
                .find(|v| v["channel"] == channel && v["type"] != "error")
                .expect("example"),
        };
        snapshot["channel"] = json!(channel);
        snapshot["type"] = json!("snapshot");
        snapshot["seq"] = json!("9007199254740993");
        snapshot["extra"] = json!({"unchanged":null});
        let mut update = if channel == "book" {
            example("book", "update")
        } else {
            snapshot.clone()
        };
        update["type"] = json!("update");
        update["seq"] = snapshot["seq"].clone(); // Global sequences can repeat or skip.
        let expected = vec![snapshot.clone(), update.clone()];
        let server = tokio::spawn(async move {
            let mut socket = accept(&listener).await;
            let subscription = receive(&mut socket).await;
            let mut descriptor = json!({"channel":channel});
            for key in ["symbol", "owner", "interval"] {
                if let Some(value) = snapshot.get(key) {
                    descriptor[key] = value.clone();
                }
            }
            if channel == "account" {
                descriptor["exclude_orders"] = json!(true);
            }
            assert_eq!(
                subscription,
                json!({"type":"subscribe", "channels":[descriptor]})
            );
            send(&mut socket, &json!({"type":"pong"})).await; // Does not count as data.
            send(&mut socket, &snapshot).await;
            send(&mut socket, &update).await;
        });
        let mut arguments = args(channel);
        arguments.extend(["--count", "2"]);
        if channel == "account" {
            arguments.push("--exclude-orders");
        }
        let mut messages = Vec::new();
        watch::stream(
            &url,
            &command(&arguments),
            Duration::from_secs(3),
            |event| {
                if let StreamEvent::Message {
                    message,
                    connection,
                } = event
                {
                    assert_eq!(*connection, 1);
                    messages.push(message.clone());
                }
                Ok(())
            },
        )
        .await
        .expect("bounded stream");
        server.await.expect("server");
        assert_eq!(messages, expected);
    }
}

#[tokio::test]
async fn reconnect_announces_lost_continuity_and_starts_with_a_new_snapshot() {
    let (listener, url) = listener().await;
    let mut replacement = example("book", "snapshot");
    replacement["data"]["asks"] = json!([]);
    replacement["seq"] = json!("999999");
    let expected = replacement.clone();
    let server = tokio::spawn(async move {
        let mut first = accept(&listener).await;
        let subscription = receive(&mut first).await;
        send(&mut first, &example("book", "snapshot")).await;
        first
            .close(Some(CloseFrame {
                code: CloseCode::Policy,
                reason: "closed".into(),
            }))
            .await
            .expect("close first connection");
        let mut second = accept(&listener).await;
        assert_eq!(receive(&mut second).await, subscription, "resubscribe");
        send(&mut second, &replacement).await;
    });
    let mut events = Vec::new();
    watch::stream(
        &url,
        &command(&["book", SYMBOL, "--count", "2"]),
        Duration::from_secs(3),
        |event| {
            events.push(serde_json::to_value(Success::new(event)).expect("event"));
            Ok(())
        },
    )
    .await
    .expect("reconnected stream");
    server.await.expect("server");
    let kinds: Vec<_> = events
        .iter()
        .map(|v| v["data"]["event"].as_str().expect("kind"))
        .collect();
    assert_eq!(
        kinds,
        [
            "connected",
            "message",
            "reconnecting",
            "connected",
            "message"
        ]
    );
    assert_eq!(events[2]["data"]["retry_in_ms"], 1000);
    assert_eq!(events[4]["data"]["connection"], 2);
    assert_eq!(
        events[4]["data"]["message"], expected,
        "fresh snapshot is not merged with old state"
    );
}

#[tokio::test]
async fn invalid_messages_and_server_rejections_stop_without_retrying() {
    for (frame, expected) in [
        (Message::Text("not JSON".into()), "INVALID_RESPONSE"),
        (
            Message::Text(example("book", "update").to_string().into()),
            "INVALID_RESPONSE",
        ),
        (
            Message::Text(example("book", "error").to_string().into()),
            "SYMBOL_NOT_FOUND",
        ),
        (Message::Binary(vec![0, 1, 2].into()), "INVALID_RESPONSE"),
    ] {
        let (listener, url) = listener().await;
        let server = tokio::spawn(async move {
            let mut socket = accept(&listener).await;
            receive(&mut socket).await;
            socket.send(frame).await.expect("send invalid frame");
        });
        let error = watch::stream(
            &url,
            &command(&["book", SYMBOL]),
            Duration::from_secs(3),
            |_| Ok(()),
        )
        .await
        .expect_err("terminal error");
        let Error::Api(error) = error else {
            panic!("API error")
        };
        assert_eq!(error.code, expected);
        assert!(!error.retryable);
        server.await.expect("server");
    }
}

#[tokio::test]
async fn duration_bounds_a_quiet_stream_and_no_reconnect_exits_on_disconnect() {
    for no_reconnect in [false, true] {
        let (listener, url) = listener().await;
        let server = tokio::spawn(async move {
            let mut socket = accept(&listener).await;
            receive(&mut socket).await;
            send(&mut socket, &example("book", "snapshot")).await;
            if no_reconnect {
                socket.close(None).await.expect("close");
            } else {
                let _ = socket.next().await;
            }
        });
        let mut args = vec!["book", SYMBOL, "--duration", "1"];
        if no_reconnect {
            args.push("--no-reconnect");
        }
        let result = watch::stream(&url, &command(&args), Duration::from_secs(3), |_| Ok(())).await;
        if no_reconnect {
            let Err(Error::Api(error)) = result else {
                panic!("disconnect error")
            };
            assert_eq!(error.code, "STREAM_DISCONNECTED");
        } else {
            result.expect("duration reached");
        }
        server.await.expect("server");
    }
}

#[tokio::test]
async fn incoming_frames_keep_streams_alive_and_silence_times_out() {
    // Both cases run together so this test takes one heartbeat interval.
    async fn case(respond: bool) {
        let (listener, url) = listener().await;
        let server = tokio::spawn(async move {
            let mut socket = accept(&listener).await;
            receive(&mut socket).await;
            send(&mut socket, &example("book", "snapshot")).await;
            assert_eq!(receive(&mut socket).await, json!({"type":"ping"}));
            if respond {
                send(&mut socket, &example("book", "update")).await;
                socket
                    .send(Message::Ping(vec![1, 2, 3].into()))
                    .await
                    .expect("control ping");
                assert_eq!(
                    socket.next().await.expect("control pong").expect("pong"),
                    Message::Pong(vec![1, 2, 3].into())
                );
                // Traffic keeps the stream alive even without a JSON pong.
                tokio::time::sleep(Duration::from_secs(3)).await;
                send(&mut socket, &example("book", "update")).await;
            } else {
                let _ = socket.next().await;
            }
        });
        let result = tokio::time::timeout(
            Duration::from_secs(26),
            watch::stream(
                &url,
                &command(&["book", SYMBOL, "--count", "3", "--no-reconnect"]),
                Duration::from_secs(2),
                |_| Ok(()),
            ),
        )
        .await
        .expect("test deadline");
        if respond {
            result.expect("quiet stream survives request timeout");
        } else {
            let Err(Error::Api(error)) = result else {
                panic!("heartbeat timeout")
            };
            assert_eq!(error.code, "TIMEOUT");
        }
        server.await.expect("server");
    }
    tokio::join!(case(true), case(false));
}

#[test]
fn human_updates_are_explicit_and_output_errors_are_preserved() {
    let mut message = example("book", "update");
    message["symbol"] = json!("X.\u{1b}[31mY\n");
    let event = StreamEvent::Message {
        connection: 2,
        message,
    };
    let mut out = Vec::new();
    output::write_stream(&mut out, &event, OutputFormat::Table).expect("human update");
    let text = String::from_utf8(out).expect("text");
    assert!(text.contains("update") && text.contains("0 = REMOVE"));
    assert!(!text.contains('\u{1b}'));
    struct Closed;
    impl io::Write for Closed {
        fn write(&mut self, _: &[u8]) -> io::Result<usize> {
            Err(io::ErrorKind::BrokenPipe.into())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
    assert_eq!(
        output::write_stream(&mut Closed, &event, OutputFormat::Json)
            .expect_err("closed pipe")
            .kind(),
        io::ErrorKind::BrokenPipe
    );
}
