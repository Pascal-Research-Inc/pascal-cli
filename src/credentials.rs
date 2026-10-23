//! One local owner and trading-key file reference. Secret material is never serialized.

use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};

use clap::Args;
use ring::signature::{Ed25519KeyPair, KeyPair};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

use crate::{
    error::{Category, CliError},
    params::Owner,
};

#[derive(Debug, Args, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ConfigureParams {
    /// Account owner's public key; never supply a wallet private key.
    pub owner: Owner,
    /// Existing file containing a base58 seed/keypair or a Solana JSON byte array.
    #[arg(long)]
    pub key_file: PathBuf,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Config {
    owner: Owner,
    key_file: PathBuf,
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
        let bytes = fs::read(path)
            .map_err(|_| invalid("cannot read configuration; run `pascal auth configure`"))?;
        let config: Config =
            serde_json::from_slice(&bytes).map_err(|_| invalid("invalid configuration file"))?;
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
            .map_err(|_| invalid("key file must contain base58 text or a JSON byte array"))?
            .trim();
        let bytes = Zeroizing::new(if text.starts_with('[') {
            serde_json::from_str::<Vec<u8>>(text).map_err(|_| invalid("invalid key byte array"))?
        } else {
            bs58::decode(text)
                .into_vec()
                .map_err(|_| invalid("invalid base58 trading key"))?
        });
        Self::from_bytes(owner, &bytes)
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

pub fn configure(params: &ConfigureParams, path: &Path) -> Result<Identity, CliError> {
    let key_file =
        fs::canonicalize(&params.key_file).map_err(|_| invalid("cannot open trading-key file"))?;
    if fs::canonicalize(path).ok().as_ref() == Some(&key_file) {
        return Err(invalid(
            "configuration and trading-key files must be different",
        ));
    }
    let credentials = Credentials::read_key(params.owner.clone(), &key_file)?;
    let config = Config {
        owner: params.owner.clone(),
        key_file,
    };
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(parent).map_err(|_| invalid("cannot create configuration directory"))?;
    }
    let mut options = fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options
        .open(path)
        .map_err(|_| invalid("cannot write configuration file"))?;
    let bytes = serde_json::to_vec_pretty(&config).expect("configuration JSON");
    file.write_all(&bytes)
        .map_err(|_| invalid("cannot write configuration file"))?;
    Ok(credentials.identity())
}

fn invalid(message: &str) -> CliError {
    CliError::new(Category::Validation, "CREDENTIALS", message)
}
