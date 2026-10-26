//! One local owner and private trading-key file. Secret material is never printed.

use std::{
    fs,
    io::{IsTerminal, Read, Write},
    path::{Path, PathBuf},
};

use clap::Args;
use ring::signature::{Ed25519KeyPair, KeyPair};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use tempfile::NamedTempFile;
use zeroize::Zeroizing;

use crate::{
    error::{Category, CliError},
    params::Owner,
};

#[derive(Debug, Args, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ConfigureParams {
    /// Account owner's public key shown in the Pascal web app.
    pub owner: Owner,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Config {
    owner: Owner,
    key_file: PathBuf,
}

impl Config {
    fn load(path: &Path) -> Result<Self, CliError> {
        let bytes = fs::read(path)
            .map_err(|_| invalid("cannot read configuration; run `pascal auth configure`"))?;
        serde_json::from_slice(&bytes).map_err(|_| invalid("invalid configuration file"))
    }
}

/// Read the default public account without opening its trading-key file.
pub fn configured_owner(path: Option<&Path>) -> Result<Owner, CliError> {
    Ok(Config::load(&config_path(path)?)?.owner)
}

/// Public identity derived from the configured key; contains no private key bytes.
#[derive(Serialize, JsonSchema)]
pub struct Identity {
    /// Configured account owner's public key.
    pub owner: Owner,
    /// Trading key's derived public key.
    pub signer: String,
}

pub struct Credentials {
    pub owner: Owner,
    key: Ed25519KeyPair,
}

impl Credentials {
    pub fn from_bytes(owner: Owner, bytes: &[u8]) -> Result<Self, CliError> {
        let key = match bytes.len() {
            32 => Ed25519KeyPair::from_seed_unchecked(bytes),
            64 => Ed25519KeyPair::from_seed_and_public_key(&bytes[..32], &bytes[32..]),
            _ => {
                return Err(invalid(
                    "key must contain a 32-byte seed or a 64-byte keypair",
                ));
            }
        }
        .map_err(|_| invalid("invalid trading key"))?;
        let credentials = Self { owner, key };
        if credentials.identity().signer == credentials.owner.as_str() {
            return Err(invalid(
                "use a separate authorized trading key, not the owner's wallet key",
            ));
        }
        Ok(credentials)
    }

    pub fn load(path: &Path) -> Result<Self, CliError> {
        let config = Config::load(path)?;
        Self::read_key(config.owner, &config.key_file)
    }

    fn read_key(owner: Owner, path: &Path) -> Result<Self, CliError> {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(path)
                .map_err(|_| invalid("cannot read trading-key file"))?
                .permissions()
                .mode();
            if mode & 0o077 != 0 {
                return Err(invalid(
                    "trading-key file must be private; run chmod 600 on it",
                ));
            }
        }
        let contents =
            Zeroizing::new(fs::read(path).map_err(|_| invalid("cannot read trading-key file"))?);
        let text = std::str::from_utf8(&contents)
            .map_err(|_| invalid("trading key must be base58, hex, or a JSON byte array"))?;
        Self::from_bytes(owner, &parse_key(text)?)
    }

    pub fn identity(&self) -> Identity {
        Identity {
            owner: self.owner.clone(),
            signer: bs58::encode(self.key.public_key().as_ref()).into_string(),
        }
    }

    pub fn sign(&self, message: &[u8]) -> String {
        bs58::encode(self.key.sign(message).as_ref()).into_string()
    }

    pub fn public_key(&self) -> &[u8] {
        self.key.public_key().as_ref()
    }
}

pub fn config_path(path: Option<&Path>) -> Result<PathBuf, CliError> {
    if let Some(path) = path {
        return Ok(path.into());
    }
    let root = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))
        .ok_or_else(|| invalid("set --config when HOME and XDG_CONFIG_HOME are unavailable"))?;
    Ok(root.join("pascal/config.json"))
}

/// Reads the trading-key secret from a hidden prompt or piped stdin, never from argv.
pub fn configure(params: &ConfigureParams, path: &Path) -> Result<Identity, CliError> {
    let secret = Zeroizing::new(if std::io::stdin().is_terminal() {
        rpassword::prompt_password("Trading key private key: ")
            .map_err(|_| invalid("cannot read trading key"))?
    } else {
        let mut text = String::new();
        std::io::stdin()
            .read_to_string(&mut text)
            .map_err(|_| invalid("cannot read trading key from stdin"))?;
        text
    });
    let bytes = parse_key(&secret)?;
    let credentials = Credentials::from_bytes(params.owner.clone(), &bytes)?;
    // Older configurations may still share this filename.
    if path.ends_with("trading-key") {
        return Err(invalid("configuration file cannot be named trading-key"));
    }
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    fs::create_dir_all(parent).map_err(|_| invalid("cannot create configuration directory"))?;
    let parent =
        fs::canonicalize(parent).map_err(|_| invalid("cannot open configuration directory"))?;
    let path = parent.join(
        path.file_name()
            .ok_or_else(|| invalid("invalid configuration path"))?,
    );
    let encoded = Zeroizing::new(bs58::encode(&*bytes).into_string());
    let key = stage_private(&path, ".trading-key-", encoded.as_bytes())?;
    let config = Config {
        owner: params.owner.clone(),
        key_file: key.path().to_owned(),
    };
    let pending = stage_private(
        &path,
        ".tmp-",
        &serde_json::to_vec_pretty(&config).expect("configuration JSON"),
    )?;
    // Publish only after both files are complete. Never overwrite a key another config may use.
    let (_, key_file) = key
        .keep()
        .map_err(|_| invalid("cannot save trading-key file"))?;
    if pending.persist(&path).is_err() {
        let _ = fs::remove_file(key_file);
        return Err(invalid("cannot replace configuration file"));
    }
    Ok(credentials.identity())
}

/// Accepts the formats of the public Python quickstart: JSON bytes, 64-character hex, or base58.
fn parse_key(text: &str) -> Result<Zeroizing<Vec<u8>>, CliError> {
    let text = text.trim();
    let hex = |text: &str| {
        (0..text.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(text.get(i..i + 2)?, 16).ok())
            .collect::<Option<Vec<u8>>>()
    };
    let bytes = if text.starts_with('[') {
        serde_json::from_str::<Vec<u8>>(text).map_err(|_| invalid("invalid key byte array"))?
    } else if let Some(bytes) = hex(text).filter(|_| text.len() == 64) {
        bytes
    } else {
        bs58::decode(text)
            .into_vec()
            .map_err(|_| invalid("trading key must be base58, hex, or a JSON byte array"))?
    };
    Ok(Zeroizing::new(bytes))
}

/// Stage a complete file beside its destination (mode 600 on Unix).
fn stage_private(path: &Path, suffix: &str, bytes: &[u8]) -> Result<NamedTempFile, CliError> {
    let error = || invalid("cannot write configuration files");
    let mut prefix = path.file_name().ok_or_else(error)?.to_os_string();
    prefix.push(suffix);
    let mut file = tempfile::Builder::new()
        .prefix(&prefix)
        .tempfile_in(path.parent().expect("absolute configuration path"))
        .map_err(|_| error())?;
    file.write_all(bytes).map_err(|_| error())?;
    file.as_file().sync_all().map_err(|_| error())?;
    Ok(file)
}

fn invalid(message: &str) -> CliError {
    CliError::new(Category::Validation, "CREDENTIALS", message)
}
