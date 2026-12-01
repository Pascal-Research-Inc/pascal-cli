//! Setup shared by integration tests.

use std::{fs, path::Path};

/// Write a private configuration file holding a synthetic trading-key seed.
pub fn write_config(path: &Path, owner: &str, seed: u8) {
    let config = serde_json::json!({
        "owner": owner,
        "trading_private_key": bs58::encode([seed; 32]).into_string(),
    });
    fs::write(path, config.to_string()).expect("config");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o600)).expect("permissions");
    }
}
