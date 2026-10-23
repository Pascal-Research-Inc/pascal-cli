//! Local configuration stores only public identity and a key-file reference.

use pascal_cli::credentials::{self, ConfigureParams};
use serde_json::Value;
use std::{fs, process::Command};

const OWNER: &str = "GmaDrppBC7P5ARKV8g3djiwP89vz1jLK23V2GBjuAEGB";

#[test]
fn configure_and_status_never_expose_or_copy_the_private_key() {
    let dir = std::env::temp_dir().join(format!("pascal-credentials-test-{}", std::process::id()));
    fs::create_dir(&dir).expect("directory");
    let key = dir.join("key.json");
    let config = dir.join("config.json");
    let secret = serde_json::to_string(&vec![8u8; 32]).expect("test seed");
    fs::write(&key, &secret).expect("key file");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&key, fs::Permissions::from_mode(0o600)).expect("private file");
    }
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_pascal"))
            .args(args)
            .args(["--config", config.to_str().expect("path"), "-o", "json"])
            .output()
            .expect("CLI")
    };
    let configured = run(&[
        "auth",
        "configure",
        OWNER,
        "--key-file",
        key.to_str().expect("path"),
    ]);
    assert!(configured.status.success() && configured.stderr.is_empty());
    let value: Value = serde_json::from_slice(&configured.stdout).expect("public identity");
    assert_eq!(value["data"]["owner"], OWNER);
    assert_eq!(
        value["data"]["signer"],
        "2KW2XRd9kwqet15Aha2oK3tYvd3nWbTFH1MBiRAv1BE1"
    );
    let stored: Value =
        serde_json::from_slice(&fs::read(&config).expect("configuration")).expect("JSON");
    assert_eq!(stored.as_object().expect("config").len(), 2);
    assert!(std::path::Path::new(stored["key_file"].as_str().expect("path")).is_absolute());
    assert_eq!(fs::read_to_string(&key).expect("key"), secret);
    let status = run(&["auth", "status"]);
    assert!(status.status.success() && status.stderr.is_empty());
    assert_eq!(status.stdout, configured.stdout);
    let params = ConfigureParams {
        owner: OWNER.parse().expect("owner"),
        key_file: key.clone(),
    };
    assert!(credentials::configure(&params, &key).is_err());
    assert_eq!(fs::read_to_string(&key).expect("key"), secret);
    // Base58 files are accepted too, without putting the secret in argv.
    fs::write(&key, bs58::encode([8; 32]).into_string()).expect("base58 key");
    assert!(run(&["auth", "status"]).status.success());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&key, fs::Permissions::from_mode(0o644)).expect("permissions");
        let rejected = run(&["auth", "status"]);
        assert!(!rejected.status.success());
        fs::set_permissions(&key, fs::Permissions::from_mode(0o600)).expect("permissions");
    }
    fs::write(&key, "[\"DO_NOT_ECHO_THIS_SECRET\"]").expect("invalid key");
    let rejected = run(&["auth", "status"]);
    let error: Value = serde_json::from_slice(&rejected.stdout).expect("failure");
    assert_eq!(error["error"]["code"], "CREDENTIALS");
    assert!(!String::from_utf8_lossy(&rejected.stdout).contains("DO_NOT_ECHO"));
    assert!(rejected.stderr.is_empty());
    fs::remove_dir_all(dir).expect("remove test files");
}
