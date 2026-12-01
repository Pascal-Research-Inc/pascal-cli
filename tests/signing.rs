//! Independent checks against the published signing bytes and signatures.

use pascal_cli::{
    cli::OrderCommand,
    credentials::{Credentials, Source},
    signing,
};
use serde_json::{Value, json};

const OWNER: &str = "GmaDrppBC7P5ARKV8g3djiwP89vz1jLK23V2GBjuAEGB";

#[test]
fn published_permits_and_signatures_match_exactly() {
    let fixtures: Value =
        serde_json::from_str(include_str!("fixtures/signing.json")).expect("vectors");
    let credentials =
        Credentials::from_bytes(OWNER.parse().expect("owner"), &[8; 32], Source::ConfigFile)
            .expect("key");
    for (sample, operation) in [
        ("place", "place"),
        ("cancel", "cancel"),
        ("cancel_all", "cancel-all"),
    ] {
        let fixture = &fixtures[sample];
        let mut input = fixture["request"].clone();
        input.as_object_mut().expect("object").remove("auth");
        input["owner"] = json!(OWNER);
        let command: OrderCommand =
            serde_json::from_value(json!({(operation):input})).expect("parameters");
        let bytes = signing::permit(&credentials, &command, 1731536000000).expect("permit");
        let hex: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
        assert_eq!(hex, fixture["vector"]["message_hex"], "{sample}");
        assert_eq!(
            credentials.identity().signer,
            fixture["vector"]["public_key"]
        );
        let signed = signing::sign(&credentials, &command, 1731536000000).expect("signed");
        assert_eq!(
            signed.body[0]["auth"], fixture["request"]["auth"],
            "{sample}"
        );
        assert!(signed.reference.get("auth").is_none());
        assert!(signed.reference["parameters"].get("auth").is_none());
        input.as_object_mut().expect("parameters").remove("owner");
        let defaulted: OrderCommand =
            serde_json::from_value(json!({(operation):input})).expect("optional owner");
        assert_eq!(
            signing::sign(&credentials, &defaulted, 1731536000000)
                .expect("default owner")
                .body,
            signed.body
        );
    }
}

#[test]
fn alternate_order_options_are_bound_into_the_permit() {
    let credentials =
        Credentials::from_bytes(OWNER.parse().expect("owner"), &[8; 32], Source::ConfigFile)
            .expect("key");
    let command: OrderCommand = serde_json::from_value(json!({"place": {
        "owner":OWNER,"symbol":"SIM_EVENT_1.MARKET_1","side":"ASK","price":"0.123456",
        "size":"9007199254740993","client_order_id":"9007199254740994","tif":"IOC","reduce_only":true
    }})).expect("place");
    let bytes = signing::permit(&credentials, &command, 123).expect("permit");
    assert_eq!(&bytes[80..88], &9007199254740993u64.to_le_bytes());
    assert_eq!(&bytes[88..96], &123456u64.to_le_bytes());
    assert_eq!(&bytes[104..112], &u64::MAX.to_le_bytes());
    assert_eq!(&bytes[112..120], &[0; 8]);
    assert_eq!(&bytes[221..225], &[1, 0, 2, 2]);
    let cancel: OrderCommand =
        serde_json::from_value(json!({"cancel":{"owner":OWNER,"order_id":"9007199254740995"}}))
            .expect("cancel");
    let bytes = signing::permit(&credentials, &cancel, 123).expect("permit");
    assert_eq!(bytes[80], 1);
    assert_eq!(&bytes[88..96], &9007199254740995u64.to_le_bytes());
}

#[test]
fn keypair_public_half_is_checked_and_owner_wallet_keys_are_rejected() {
    let credentials =
        Credentials::from_bytes(OWNER.parse().expect("owner"), &[8; 32], Source::ConfigFile)
            .expect("key");
    let mut pair = vec![8; 32];
    pair.extend_from_slice(credentials.public_key());
    assert!(
        Credentials::from_bytes(OWNER.parse().expect("owner"), &pair, Source::ConfigFile).is_ok()
    );
    pair[63] ^= 1;
    assert!(
        Credentials::from_bytes(OWNER.parse().expect("owner"), &pair, Source::ConfigFile).is_err()
    );
    assert!(
        Credentials::from_bytes(OWNER.parse().expect("owner"), &[7; 32], Source::ConfigFile)
            .is_err()
    );
}
