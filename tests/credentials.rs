//! Configuration reads the trading key from stdin and never prints it.

use serde_json::Value;
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
};

use pascal_cli::credentials::Credentials;

const OWNER: &str = "GmaDrppBC7P5ARKV8g3djiwP89vz1jLK23V2GBjuAEGB";
const SIGNER: &str = "2KW2XRd9kwqet15Aha2oK3tYvd3nWbTFH1MBiRAv1BE1";

fn call(config: &Path, args: &[&str], stdin: &str) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_pascal"))
        .args(args)
        .arg("--config")
        .arg(config)
        .args(["-o", "json"])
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

fn configure(config: &Path, owner: &str, seed: u8) -> Output {
    call(
        config,
        &["auth", "configure", owner],
        &format!("{seed:02x}").repeat(32),
    )
}

fn key_path(config: &Path) -> PathBuf {
    let stored: Value = serde_json::from_slice(&fs::read(config).expect("config")).expect("JSON");
    PathBuf::from(stored["key_file"].as_str().expect("key path"))
}

fn assert_signer(config: &Path, owner: &str, seed: u8) {
    let expected = Credentials::from_bytes(owner.parse().expect("owner"), &[seed; 32])
        .expect("synthetic key")
        .identity();
    let actual = Credentials::load(config)
        .expect("complete configuration")
        .identity();
    assert_eq!(actual.owner.as_str(), owner);
    assert_eq!(actual.signer, expected.signer);
}

#[test]
fn configure_accepts_web_app_keys_on_stdin_and_never_exposes_them() {
    let dir = std::env::temp_dir().join(format!("pascal-credentials-test-{}", std::process::id()));
    fs::create_dir(&dir).expect("directory");
    let config = dir.join("config.json");
    let run = |args: &[&str], stdin: &str| call(&config, args, stdin);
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
    let mut key = key_path(&config);
    assert!(
        key.is_absolute()
            && key
                .file_name()
                .expect("name")
                .to_string_lossy()
                .starts_with("config.json.trading-key-")
    );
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
        // Reconfiguration creates a new private file without modifying the old one.
        fs::set_permissions(&config, fs::Permissions::from_mode(0o644))
            .expect("config permissions");
        assert!(configure(&"08".repeat(32)).status.success());
        let replacement = key_path(&config);
        assert_ne!(replacement, key);
        key = replacement;
        let mode = fs::metadata(&key).expect("metadata").permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
        assert_eq!(
            fs::metadata(&config)
                .expect("config metadata")
                .permissions()
                .mode()
                & 0o777,
            0o600
        );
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

#[test]
fn configurations_in_one_directory_keep_independent_signers() {
    let dir = tempfile::tempdir().expect("directory");
    let a = dir.path().join("a.json");
    let b = dir.path().join("b.json");
    assert!(configure(&a, OWNER, 8).status.success());
    let original = fs::read(&a).expect("original config");
    let original_key = key_path(&a);
    assert!(configure(&b, OWNER, 9).status.success());
    assert_ne!(key_path(&a), key_path(&b));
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
    assert_ne!(key_path(&a), original_key);
    assert_signer(&a, OWNER, 10);
    assert_signer(&b, OWNER, 9);
    assert!(original_key.is_file(), "old readers retain their key file");
}

#[test]
fn failed_replacement_and_legacy_migration_leave_shared_keys_untouched() {
    let dir = tempfile::tempdir().expect("directory");
    let a = dir.path().join("a.json");
    let b = dir.path().join("b.json");
    assert!(configure(&a, OWNER, 8).status.success());
    let legacy_key = dir.path().join("trading-key");
    fs::rename(key_path(&a), &legacy_key).expect("legacy key");
    let legacy = serde_json::json!({"owner":OWNER,"key_file":legacy_key});
    fs::write(&a, legacy.to_string()).expect("legacy config");
    let before_config = fs::read(&a).expect("config");
    let before_key = fs::read(&legacy_key).expect("key");
    fs::create_dir(&b).expect("prevent config replacement");
    let failure = configure(&b, OWNER, 9);
    assert!(!failure.status.success());
    assert_eq!(fs::read(&a).expect("config"), before_config);
    assert_eq!(fs::read(&legacy_key).expect("legacy key"), before_key);
    assert_signer(&a, OWNER, 8);
    assert_eq!(
        fs::read_dir(dir.path()).expect("directory").count(),
        3,
        "failed writes remove staged files"
    );
    fs::remove_dir(&b).expect("remove blocked destination");
    fs::write(&b, legacy.to_string()).expect("second legacy config");
    assert!(configure(&b, OWNER, 9).status.success());
    assert_eq!(fs::read(&legacy_key).expect("legacy key"), before_key);
    assert_signer(&a, OWNER, 8);
    assert_signer(&b, OWNER, 9);
    assert!(!configure(&legacy_key, OWNER, 10).status.success());
    assert_eq!(
        fs::read(&legacy_key).expect("reserved legacy key"),
        before_key
    );
}

#[test]
fn concurrent_readers_see_complete_owner_and_signer_pairs_during_reconfiguration() {
    use std::sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    };
    let dir = tempfile::tempdir().expect("directory");
    let config = dir.path().join("config.json");
    let other = "11111111111111111111111111111111";
    assert!(configure(&config, OWNER, 8).status.success());
    let expected = [
        Credentials::from_bytes(OWNER.parse().expect("owner"), &[8; 32])
            .expect("key")
            .identity(),
        Credentials::from_bytes(other.parse().expect("owner"), &[9; 32])
            .expect("key")
            .identity(),
    ];
    let stop = Arc::new(AtomicBool::new(false));
    let reader = {
        let config = config.clone();
        let stop = stop.clone();
        std::thread::spawn(move || {
            let mut reads = 0;
            while !stop.load(Ordering::Relaxed) {
                let identity = Credentials::load(&config)
                    .expect("atomic configuration")
                    .identity();
                assert!(
                    expected
                        .iter()
                        .any(|pair| pair.owner.as_str() == identity.owner.as_str()
                            && pair.signer == identity.signer)
                );
                reads += 1;
                std::thread::yield_now();
            }
            reads
        })
    };
    let results: Vec<_> = (0..12)
        .map(|i| {
            let (owner, seed) = if i % 2 == 0 { (other, 9) } else { (OWNER, 8) };
            configure(&config, owner, seed)
        })
        .collect();
    stop.store(true, Ordering::Relaxed);
    assert!(reader.join().expect("reader") > 0);
    assert!(results.iter().all(|output| output.status.success()));
}
