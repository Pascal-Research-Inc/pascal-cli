//! Binary permits transcribed from the public request-signing documentation.
//! https://docs.pascal.trade/llms/request-signing.txt

use ring::digest::{SHA256, digest};
use serde::Serialize;
use serde_json::{Value, json};

use crate::params::orders::{OrderId, PlaceParams, Side, TimeInForce};
use crate::{
    cli::OrderCommand,
    credentials::Credentials,
    error::{Category, CliError},
};

pub const RECV_WINDOW_MS: u32 = 5000;

#[derive(Serialize)]
pub struct RequestAuth {
    pub client_ts_ms: String,
    pub recv_window_ms: String,
    pub owner: String,
    pub signer: String,
    pub signature: String,
}

/// One signed request and its public reconciliation information.
pub struct SignedRequest {
    pub path: &'static str,
    pub body: Value,
    pub reference: Value,
}

/// Callers assign the ID before confirmation, so prompts, previews, and errors show it.
fn client_order_id(params: &PlaceParams) -> Result<u64, CliError> {
    params
        .client_order_id
        .as_ref()
        .map(OrderId::value)
        .ok_or_else(|| {
            CliError::new(
                Category::Internal,
                "CLIENT_ORDER_ID",
                "no client order ID was assigned before signing",
            )
        })
}

/// Construct the exact bytes to sign. All reserved bytes start at zero.
pub fn permit(
    credentials: &Credentials,
    command: &OrderCommand,
    timestamp: u64,
) -> Result<Vec<u8>, CliError> {
    if let Some(order) = command.exchange_order() {
        return permit(credentials, &OrderCommand::Place(order), timestamp);
    }
    command.validate()?;
    if command
        .owner()
        .is_some_and(|owner| owner.as_str() != credentials.owner.as_str())
    {
        return Err(CliError::usage(
            "requested owner does not match the configured owner",
        ));
    }
    let (kind, length) = match command {
        OrderCommand::Place(_) | OrderCommand::Buy(_) | OrderCommand::Sell(_) => (1, 232),
        OrderCommand::Cancel(_) => (2, 96),
        OrderCommand::CancelAll(_) => (10, 120),
    };
    let mut bytes = vec![0; length];
    bytes[..3].copy_from_slice(&[1, kind, 3]); // Version 1, production deployment.
    bytes[4..8].copy_from_slice(&RECV_WINDOW_MS.to_le_bytes());
    bytes[8..16].copy_from_slice(&timestamp.to_le_bytes());
    bs58::decode(credentials.owner.as_str())
        .onto(&mut bytes[16..48])
        .expect("validated owner");
    bytes[48..80].copy_from_slice(credentials.public_key());
    match command {
        OrderCommand::Place(p) => {
            for (offset, value) in [
                (80, p.size.value()),
                (88, p.price.micro_usd()),
                (96, client_order_id(p)?),
                (
                    104,
                    p.replace_client_order_id
                        .as_ref()
                        .map_or(u64::MAX, |id| id.value()),
                ),
                (112, p.expires_ts_ms.as_ref().map_or(0, |id| id.value())),
            ] {
                bytes[offset..offset + 8].copy_from_slice(&value.to_le_bytes());
            }
            let symbol = p.symbol.as_str().as_bytes();
            bytes[152..152 + symbol.len()].copy_from_slice(symbol);
            bytes[188..220].copy_from_slice(
                digest(&SHA256, b"pascal.place_order.offchain_fields.v1").as_ref(),
            );
            bytes[221] = match p.side {
                Side::Bid => 0,
                Side::Ask => 1,
            };
            bytes[223] = match p.tif {
                TimeInForce::Gtc => 0,
                TimeInForce::Gtt => 1,
                TimeInForce::Ioc => 2,
            };
            bytes[224] = u8::from(p.post_only)
                | (u8::from(p.reduce_only) << 1)
                | (u8::from(p.allow_missing_replace) << 2)
                | (u8::from(p.replace_with_open_size) << 3);
        }
        OrderCommand::Cancel(p) => {
            let (by, id) = match (&p.client_order_id, &p.order_id) {
                (Some(id), None) => (0, id),
                (None, Some(id)) => (1, id),
                _ => unreachable!("validated cancel"),
            };
            bytes[80] = by;
            bytes[88..96].copy_from_slice(&id.value().to_le_bytes());
        }
        OrderCommand::CancelAll(p) => {
            let symbol = p.symbol.as_ref().ok_or_else(|| {
                CliError::new(
                    Category::Internal,
                    "CANCEL_ALL",
                    "--all-markets is signed as one cancel per market",
                )
            })?;
            let symbol = symbol.as_str().as_bytes();
            bytes[88..88 + symbol.len()].copy_from_slice(symbol);
        }
        OrderCommand::Buy(_) | OrderCommand::Sell(_) => unreachable!("signed as place orders"),
    }
    Ok(bytes)
}

pub fn sign(
    credentials: &Credentials,
    command: &OrderCommand,
    timestamp: u64,
) -> Result<SignedRequest, CliError> {
    // Buys and sells are signed and sent as the place orders they map to.
    if let Some(order) = command.exchange_order() {
        return sign(credentials, &OrderCommand::Place(order), timestamp);
    }
    let bytes = permit(credentials, command, timestamp)?;
    let (path, body) = match command {
        OrderCommand::Place(p) => ("/api/v1/orders", serde_json::to_value(p)),
        OrderCommand::Cancel(p) => ("/api/v1/cancels", serde_json::to_value(p)),
        OrderCommand::CancelAll(p) => ("/api/v1/mass-cancels", serde_json::to_value(p)),
        OrderCommand::Buy(_) | OrderCommand::Sell(_) => unreachable!("signed as place orders"),
    };
    let mut body = body.expect("order parameters");
    body.as_object_mut().expect("order object").remove("owner");
    let reference = json!({"operation":path,"owner":credentials.owner,"parameters":body,
        "client_ts_ms":timestamp.to_string(),"recv_window_ms":RECV_WINDOW_MS.to_string()});
    let auth = RequestAuth {
        client_ts_ms: timestamp.to_string(),
        recv_window_ms: RECV_WINDOW_MS.to_string(),
        owner: credentials.owner.to_string(),
        signer: credentials.identity().signer,
        signature: credentials.sign(&bytes),
    };
    body["auth"] = serde_json::to_value(auth).expect("auth JSON");
    Ok(SignedRequest {
        path,
        body: json!([body]),
        reference,
    })
}
