//! Configuration reads the trading key from stdin and never prints it.

use serde_json::{Value, json};
use std::{
    fs,
    io::{Read, Write},
    path::Path,
    process::{Command, Output, Stdio},
};

use pascal_cli::credentials::{Credentials, KEY_ENV, OWNER_ENV, Source};

const OWNER: &str = "GmaDrppBC7P5ARKV8g3djiwP89vz1jLK23V2GBjuAEGB";
const OTHER: &str = "11111111111111111111111111111111";
const SIGNER: &str = "2KW2XRd9kwqet15Aha2oK3tYvd3nWbTFH1MBiRAv1BE1";

/// Runs the CLI with no inherited credential variables, so only `env` applies.
fn pascal(args: &[&str], env: &[(&str, &str)], stdin: &str) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_pascal"))
        .args(args)
        .args(["-o", "json"])
        .env_remove(OWNER_ENV)
        .env_remove(KEY_ENV)
        .env_remove("PASCAL_CLI_CONFIG")
        .envs(env.iter().copied())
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
        .expect("stdin");
    child.wait_with_output().expect("CLI output")
}

fn call(config: &Path, args: &[&str], stdin: &str) -> Output {
    let config = config.to_str().expect("path");
    pascal(&[args, &["--config", config]].concat(), &[], stdin)
}

fn configure(config: &Path, owner: &str, seed: u8) -> Output {
    call(
        config,
        &["auth", "configure", "--owner", owner],
        &format!("{seed:02x}").repeat(32),
    )
}

fn json(output: &Output) -> Value {
    assert!(output.stderr.is_empty(), "{output:?}");
    serde_json::from_slice(&output.stdout).expect("JSON")
}

fn signer(owner: &str, seed: u8) -> String {
    Credentials::from_bytes(
        owner.parse().expect("owner"),
        &[seed; 32],
        Source::ConfigFile,
    )
    .expect("synthetic key")
    .identity()
    .signer
}

fn assert_signer(config: &Path, owner: &str, seed: u8) {
    let actual = Credentials::load(Some(config))
        .expect("complete configuration")
        .identity();
    assert_eq!(actual.owner.as_str(), owner);
    assert_eq!(actual.signer, signer(owner, seed));
}

fn files(dir: &Path) -> Vec<String> {
    let mut names: Vec<_> = fs::read_dir(dir)
        .expect("directory")
        .map(|entry| {
            entry
                .expect("entry")
                .file_name()
                .into_string()
                .expect("name")
        })
        .collect();
    names.sort();
    names
}

#[test]
fn configure_accepts_web_app_keys_on_stdin_and_never_exposes_them() {
    let dir = tempfile::tempdir().expect("directory");
    let config = dir.path().join("config.json");
    let run = |args: &[&str], stdin: &str| call(&config, args, stdin);
    let configure = |secret: &str| run(&["auth", "configure", "--owner", OWNER], secret);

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
        assert!(configured.status.success());
        assert_eq!(
            json(&configured)["data"],
            json!({"owner": OWNER, "signer": SIGNER, "source": "config_file"})
        );
        assert!(!String::from_utf8_lossy(&configured.stdout).contains(secret.trim()));
    }

    // One private file holds the identity; reconfiguring leaves nothing else behind.
    assert_eq!(files(dir.path()), ["config.json"]);
    let stored: Value =
        serde_json::from_slice(&fs::read(&config).expect("configuration")).expect("JSON");
    let keys: Vec<_> = stored.as_object().expect("config").keys().collect();
    assert_eq!(keys, ["owner", "trading_private_key"]);
    let status = run(&["auth", "status"], "");
    assert!(status.status.success());
    assert_eq!(json(&status)["data"]["signer"], SIGNER);
    assert_eq!(json(&status)["data"]["source"], "config_file");

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = |path: &Path| fs::metadata(path).expect("metadata").permissions().mode();
        assert_eq!(mode(&config) & 0o777, 0o600);
        fs::set_permissions(&config, fs::Permissions::from_mode(0o644)).expect("permissions");
        let readable = run(&["auth", "status"], "");
        assert!(!readable.status.success());
        assert!(
            json(&readable)["error"]["message"]
                .as_str()
                .expect("message")
                .contains("chmod 600")
        );
        // Reconfiguration replaces the file with a new private one.
        assert!(configure(&"08".repeat(32)).status.success());
        assert_eq!(mode(&config) & 0o777, 0o600);
    }

    // Invalid or wallet keys fail without echoing input or replacing the stored key.
    let before = fs::read(&config).expect("config");
    let wallet = {
        let pair = ring::signature::Ed25519KeyPair::from_seed_unchecked(&[9; 32]).expect("pair");
        bs58::encode(ring::signature::KeyPair::public_key(&pair).as_ref()).into_string()
    };
    for (args, secret) in [
        (
            vec!["auth", "configure", "--owner", OWNER],
            "DO_NOT_ECHO_THIS_SECRET",
        ),
        (vec!["auth", "configure", "--owner", OWNER], ""),
        (
            vec!["auth", "configure", "--owner", wallet.as_str()],
            &"09".repeat(32),
        ),
    ] {
        let rejected = run(&args, secret);
        assert!(!rejected.status.success());
        assert_eq!(json(&rejected)["error"]["code"], "CREDENTIALS");
        assert!(!String::from_utf8_lossy(&rejected.stdout).contains("DO_NOT_ECHO"));
    }
    assert_eq!(fs::read(&config).expect("config"), before);
    assert_eq!(files(dir.path()), ["config.json"]);
}

#[test]
fn configurations_in_one_directory_keep_independent_signers() {
    let dir = tempfile::tempdir().expect("directory");
    let a = dir.path().join("a.json");
    let b = dir.path().join("b.json");
    assert!(configure(&a, OWNER, 8).status.success());
    let original = fs::read(&a).expect("original config");
    assert!(configure(&b, OWNER, 9).status.success());
    assert_eq!(fs::read(&a).expect("a"), original);
    assert_signer(&a, OWNER, 8);
    assert_signer(&b, OWNER, 9);
    let mut previous = fs::File::open(&a).expect("reader holds old configuration");
    assert!(configure(&a, OWNER, 10).status.success());
    let mut snapshot = Vec::new();
    previous
        .read_to_end(&mut snapshot)
        .expect("old configuration remains readable");
    assert_eq!(
        snapshot, original,
        "replacement does not truncate the old file"
    );
    assert_signer(&a, OWNER, 10);
    assert_signer(&b, OWNER, 9);
    assert_eq!(files(dir.path()), ["a.json", "b.json"]);
}

#[test]
fn older_configurations_are_replaced_and_failed_writes_leave_nothing_behind() {
    let dir = tempfile::tempdir().expect("directory");
    let config = dir.path().join("config.json");
    let key_file = dir.path().join("config.json.trading-key-older");
    fs::write(&key_file, "older key").expect("older key file");
    let older = json!({"owner":OWNER,"key_file":key_file}).to_string();
    fs::write(&config, &older).expect("older config");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&config, fs::Permissions::from_mode(0o600)).expect("permissions");
    }
    let status = call(&config, &["auth", "status"], "");
    assert!(!status.status.success());
    assert_eq!(
        json(&status)["error"]["message"],
        "invalid configuration file; run `pascal auth configure` again"
    );
    assert!(configure(&config, OWNER, 8).status.success());
    assert_signer(&config, OWNER, 8);
    // Files the CLI did not create are never deleted.
    assert_eq!(fs::read(&key_file).expect("older key"), b"older key");

    let blocked = dir.path().join("blocked.json");
    fs::create_dir(&blocked).expect("prevent config replacement");
    assert!(!configure(&blocked, OWNER, 9).status.success());
    assert_eq!(
        files(dir.path()),
        [
            "blocked.json",
            "config.json",
            "config.json.trading-key-older"
        ],
        "failed writes remove staged files"
    );
}

#[test]
fn environment_credentials_replace_the_default_file_only() {
    let root = tempfile::tempdir().expect("directory");
    let xdg = root.path().to_str().expect("path");
    let default = root.path().join("pascal/config.json");
    assert!(configure(&default, OWNER, 8).status.success());
    let key = "09".repeat(32);
    let both = [
        ("XDG_CONFIG_HOME", xdg),
        (OWNER_ENV, OTHER),
        (KEY_ENV, key.as_str()),
    ];
    let status = |env: &[(&str, &str)], args: &[&str]| {
        pascal(&[&["auth", "status"], args].concat(), env, "")
    };

    // Both variables replace the default file.
    let output = status(&both, &[]);
    assert!(output.status.success());
    assert_eq!(
        json(&output)["data"],
        json!({"owner": OTHER, "signer": signer(OTHER, 9), "source": "environment"})
    );
    assert!(!String::from_utf8_lossy(&output.stdout).contains(&key));
    let preview = pascal(
        &["order", "cancel", "--client-order-id", "42", "--dry-run"],
        &both,
        "",
    );
    assert_eq!(
        json(&preview)["data"]["operation"]["cancel"]["owner"],
        OTHER,
        "the variables also set the default owner"
    );

    // A named configuration file wins over the variables.
    let named = default.to_str().expect("path");
    for (env, args) in [
        (vec![("PASCAL_CLI_CONFIG", named)], vec![]),
        (vec![], vec!["--config", named]),
    ] {
        let output = status(&[&both[..], &env].concat(), &args);
        assert_eq!(json(&output)["data"]["source"], "config_file");
        assert_eq!(json(&output)["data"]["owner"], OWNER);
    }

    // Neither variable, or empty values, fall back to the default file.
    let output = status(&[both[0], (OWNER_ENV, ""), (KEY_ENV, "")], &[]);
    assert_eq!(json(&output)["data"]["source"], "config_file");

    // One variable alone is an error, never a mix of sources.
    for single in [both[1], both[2]] {
        let output = status(&[both[0], single], &[]);
        assert!(!output.status.success());
        let error = &json(&output)["error"];
        assert_eq!(error["code"], "CREDENTIALS");
        assert_eq!(
            error["message"],
            "set both PASCAL_OWNER_PUBLIC_KEY and PASCAL_TRADING_PRIVATE_KEY, or neither"
        );
    }

    // An invalid key names its variable without echoing the value.
    let output = status(
        &[both[0], both[1], (KEY_ENV, "DO_NOT_ECHO_THIS_SECRET")],
        &[],
    );
    assert!(!output.status.success());
    let message = json(&output)["error"]["message"].to_string();
    assert!(message.contains(KEY_ENV) && !message.contains("DO_NOT_ECHO"));
}

#[test]
fn concurrent_readers_see_complete_owner_and_signer_pairs_during_reconfiguration() {
    use std::sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    };
    let dir = tempfile::tempdir().expect("directory");
    let config = dir.path().join("config.json");
    assert!(configure(&config, OWNER, 8).status.success());
    let expected = [(OWNER, signer(OWNER, 8)), (OTHER, signer(OTHER, 9))];
    let stop = Arc::new(AtomicBool::new(false));
    let reader = {
        let config = config.clone();
        let stop = stop.clone();
        std::thread::spawn(move || {
            let mut reads = 0;
            while !stop.load(Ordering::Relaxed) {
                let identity = Credentials::load(Some(&config))
                    .expect("atomic configuration")
                    .identity();
                assert!(expected.iter().any(|(owner, signer)| {
                    identity.owner.as_str() == *owner && identity.signer == *signer
                }));
                reads += 1;
                std::thread::yield_now();
            }
            reads
        })
    };
    let results: Vec<_> = (0..12)
        .map(|i| {
            let (owner, seed) = if i % 2 == 0 { (OTHER, 9) } else { (OWNER, 8) };
            configure(&config, owner, seed)
        })
        .collect();
    stop.store(true, Ordering::Relaxed);
    assert!(reader.join().expect("reader") > 0);
    assert!(results.iter().all(|output| output.status.success()));
}
