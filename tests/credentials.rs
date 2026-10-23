//! Configuration reads the trading key from stdin and never prints it.

use serde_json::Value;
use std::{
    fs,
    io::Write,
    process::{Command, Output, Stdio},
};

const OWNER: &str = "GmaDrppBC7P5ARKV8g3djiwP89vz1jLK23V2GBjuAEGB";
const SIGNER: &str = "2KW2XRd9kwqet15Aha2oK3tYvd3nWbTFH1MBiRAv1BE1";

#[test]
fn configure_accepts_web_app_keys_on_stdin_and_never_exposes_them() {
    let dir = std::env::temp_dir().join(format!("pascal-credentials-test-{}", std::process::id()));
    fs::create_dir(&dir).expect("directory");
    let config = dir.join("config.json");
    let run = |args: &[&str], stdin: &str| -> Output {
        let mut child = Command::new(env!("CARGO_BIN_EXE_pascal"))
            .args(args)
            .args(["--config", config.to_str().expect("path"), "-o", "json"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("CLI");
        child
            .stdin
            .take()
            .expect("stdin")
            .write_all(stdin.as_bytes())
            .expect("write stdin");
        child.wait_with_output().expect("CLI output")
    };
    let configure = |secret: &str| run(&["auth", "configure", OWNER], secret);

    // The public quickstart accepts base58, 64-character hex, and JSON byte arrays.
    let seed = [8u8; 32];
    let keypair_base58 = {
        let pair = ring::signature::Ed25519KeyPair::from_seed_unchecked(&seed).expect("pair");
        let mut bytes = seed.to_vec();
        bytes.extend_from_slice(ring::signature::KeyPair::public_key(&pair).as_ref());
        bs58::encode(bytes).into_string()
    };
    for secret in [
        format!("{keypair_base58}\n"),
        "08".repeat(32),
        serde_json::to_string(&seed).expect("JSON seed"),
    ] {
        let configured = configure(&secret);
        assert!(configured.status.success() && configured.stderr.is_empty());
        let value: Value = serde_json::from_slice(&configured.stdout).expect("identity");
        assert_eq!(
            value["data"],
            serde_json::json!({"owner": OWNER, "signer": SIGNER})
        );
        assert!(!String::from_utf8_lossy(&configured.stdout).contains(secret.trim()));
    }

    let stored: Value =
        serde_json::from_slice(&fs::read(&config).expect("configuration")).expect("JSON");
    assert_eq!(stored.as_object().expect("config").len(), 2);
    let key = std::path::PathBuf::from(stored["key_file"].as_str().expect("path"));
    assert!(key.is_absolute() && key.ends_with("trading-key"));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        for file in [&config, &key] {
            let mode = fs::metadata(file).expect("metadata").permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
    }
    let status = run(&["auth", "status"], "");
    assert!(status.status.success() && status.stderr.is_empty());
    let value: Value = serde_json::from_slice(&status.stdout).expect("identity");
    assert_eq!(value["data"]["signer"], SIGNER);

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&key, fs::Permissions::from_mode(0o644)).expect("permissions");
        assert!(!run(&["auth", "status"], "").status.success());
        // Reconfiguring tightens an existing file.
        assert!(configure(&"08".repeat(32)).status.success());
        let mode = fs::metadata(&key).expect("metadata").permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }

    // Invalid or wallet keys fail without echoing input or replacing the stored key.
    let before = fs::read(&key).expect("key");
    let wallet = {
        let pair = ring::signature::Ed25519KeyPair::from_seed_unchecked(&[9; 32]).expect("pair");
        bs58::encode(ring::signature::KeyPair::public_key(&pair).as_ref()).into_string()
    };
    for (args, secret) in [
        (vec!["auth", "configure", OWNER], "DO_NOT_ECHO_THIS_SECRET"),
        (vec!["auth", "configure", OWNER], ""),
        (vec!["auth", "configure", wallet.as_str()], &"09".repeat(32)),
    ] {
        let rejected = run(&args, secret);
        assert!(!rejected.status.success() && rejected.stderr.is_empty());
        let error: Value = serde_json::from_slice(&rejected.stdout).expect("failure");
        assert_eq!(error["error"]["code"], "CREDENTIALS");
        assert!(!String::from_utf8_lossy(&rejected.stdout).contains("DO_NOT_ECHO"));
    }
    assert_eq!(fs::read(&key).expect("key"), before);
    fs::remove_dir_all(dir).expect("remove test files");
}
