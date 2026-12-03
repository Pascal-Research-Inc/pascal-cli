//! The local trading identity: an owner and trading key from one private
//! configuration file or from environment variables. Secret material is never printed.

use std::{
    fs,
    io::{IsTerminal, Read, Write},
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

/// Owner variable, named as in the public Python quickstart.
pub const OWNER_ENV: &str = "PASCAL_OWNER_PUBLIC_KEY";
/// Trading private key variable, named as in the public Python quickstart.
pub const KEY_ENV: &str = "PASCAL_TRADING_PRIVATE_KEY";

#[derive(Debug, Args, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ConfigureParams {
    /// Account owner's public key shown in the Pascal web app.
    #[arg(long)]
    pub owner: Owner,
}

/// The private configuration file, readable only by its owner (mode 600).
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Config {
    owner: Owner,
    /// Base58 seed or keypair.
    trading_private_key: Zeroizing<String>,
}

impl Config {
    fn load(path: &Path) -> Result<Self, CliError> {
        let mut file = fs::File::open(path)
            .map_err(|_| invalid("cannot read configuration; run `pascal auth configure`"))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let metadata = file
                .metadata()
                .map_err(|_| invalid("cannot read configuration"))?;
            if metadata.permissions().mode() & 0o077 != 0 {
                return Err(invalid(
                    "configuration file must be private; run chmod 600 on it",
                ));
            }
        }
        let mut bytes = Zeroizing::new(Vec::new());
        file.read_to_end(&mut bytes)
            .map_err(|_| invalid("cannot read configuration"))?;
        serde_json::from_slice(&bytes)
            .map_err(|_| invalid("invalid configuration file; run `pascal auth configure` again"))
    }
}

/// Both credential variables, considered only when no configuration file was named.
/// One without the other is an error, so a key is never paired with another owner.
fn environment(config: Option<&Path>) -> Result<Option<(Owner, Zeroizing<String>)>, CliError> {
    if config.is_some() {
        return Ok(None);
    }
    let var = |name| std::env::var_os(name).filter(|value| !value.is_empty());
    match (var(OWNER_ENV), var(KEY_ENV)) {
        (None, None) => Ok(None),
        (Some(owner), Some(key)) => {
            let owner = owner
                .to_str()
                .and_then(|owner| owner.parse().ok())
                .ok_or_else(|| invalid("PASCAL_OWNER_PUBLIC_KEY must be a base58 public key"))?;
            let key = key
                .into_string()
                .map_err(|_| invalid("invalid PASCAL_TRADING_PRIVATE_KEY"))?;
            Ok(Some((owner, Zeroizing::new(key))))
        }
        _ => Err(invalid(
            "set both PASCAL_OWNER_PUBLIC_KEY and PASCAL_TRADING_PRIVATE_KEY, or neither",
        )),
    }
}

/// The default public account, resolved like `Credentials::load` without parsing the key.
pub fn configured_owner(config: Option<&Path>) -> Result<Owner, CliError> {
    match environment(config)? {
        Some((owner, _)) => Ok(owner),
        None => Ok(Config::load(&config_path(config)?)?.owner),
    }
}

/// Where the active credentials were loaded from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    /// PASCAL_OWNER_PUBLIC_KEY and PASCAL_TRADING_PRIVATE_KEY.
    Environment,
    /// The configuration file.
    ConfigFile,
}

/// Public identity derived from the configured key; contains no private key bytes.
#[derive(Serialize, JsonSchema)]
pub struct Identity {
    /// Configured account owner's public key.
    pub owner: Owner,
    /// Trading key's derived public key.
    pub signer: String,
    /// Where the credentials were loaded from.
    pub source: Source,
}

pub struct Credentials {
    pub owner: Owner,
    pub source: Source,
    key: Ed25519KeyPair,
}

impl Credentials {
    pub fn from_bytes(owner: Owner, bytes: &[u8], source: Source) -> Result<Self, CliError> {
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
        let credentials = Self { owner, source, key };
        if credentials.identity().signer == credentials.owner.as_str() {
            return Err(invalid(
                "use a separate authorized trading key, not the owner's wallet key",
            ));
        }
        Ok(credentials)
    }

    /// Credentials from the named configuration file; otherwise from both environment
    /// variables when set; otherwise from the default configuration file.
    pub fn load(config: Option<&Path>) -> Result<Self, CliError> {
        if let Some((owner, key)) = environment(config)? {
            let bytes = parse_key(&key).map_err(|_| {
                invalid("PASCAL_TRADING_PRIVATE_KEY must be base58, hex, or a JSON byte array")
            })?;
            return Self::from_bytes(owner, &bytes, Source::Environment);
        }
        let stored = Config::load(&config_path(config)?)?;
        Self::from_bytes(
            stored.owner,
            &parse_key(&stored.trading_private_key)?,
            Source::ConfigFile,
        )
    }

    pub fn identity(&self) -> Identity {
        Identity {
            owner: self.owner.clone(),
            signer: bs58::encode(self.key.public_key().as_ref()).into_string(),
            source: self.source,
        }
    }

    pub fn sign(&self, message: &[u8]) -> String {
        bs58::encode(self.key.sign(message).as_ref()).into_string()
    }

    pub fn public_key(&self) -> &[u8] {
        self.key.public_key().as_ref()
    }
}

fn config_path(path: Option<&Path>) -> Result<PathBuf, CliError> {
    if let Some(path) = path {
        return Ok(path.into());
    }
    let root = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))
        .ok_or_else(|| invalid("set --config when HOME and XDG_CONFIG_HOME are unavailable"))?;
    Ok(root.join("pascal/config.json"))
}

const LOGO: &str = "
  ██████╗  █████╗ ███████╗ ██████╗ █████╗ ██╗
  ██╔══██╗██╔══██╗██╔════╝██╔════╝██╔══██╗██║
  ██████╔╝███████║███████╗██║     ███████║██║
  ██╔═══╝ ██╔══██║╚════██║██║     ██╔══██║██║
  ██║     ██║  ██║███████║╚██████╗██║  ██║███████╗
  ╚═╝     ╚═╝  ╚═╝╚══════╝ ╚═════╝╚═╝  ╚═╝╚══════╝";

/// Shown on stderr before the hidden prompt, so only a person at a terminal sees
/// it. The logo is Pascal orange (#D35340) unless NO_COLOR is set, approximated
/// by the nearest 256-color shade where the terminal lacks 24-bit color.
fn banner() -> String {
    let plain = std::env::var_os("NO_COLOR").is_some_and(|value| !value.is_empty());
    let truecolor = matches!(
        std::env::var("COLORTERM").as_deref(),
        Ok("truecolor" | "24bit")
    );
    let logo = match (plain, truecolor) {
        (true, _) => LOGO.to_owned(),
        (false, true) => format!("\x1b[1;38;2;211;83;64m{LOGO}\x1b[0m"),
        (false, false) => format!("\x1b[1;38;5;167m{LOGO}\x1b[0m"),
    };
    format!("{logo}\n\n  Trade on Pascal from your terminal, or let your agent do it.\n")
}

/// Reads the trading-key secret from a hidden prompt or piped stdin, never from argv.
pub fn configure(params: &ConfigureParams, config: Option<&Path>) -> Result<Identity, CliError> {
    let secret = Zeroizing::new(if std::io::stdin().is_terminal() {
        if std::io::stderr().is_terminal() {
            eprintln!("{}", banner());
        }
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
    let credentials = Credentials::from_bytes(params.owner.clone(), &bytes, Source::ConfigFile)?;
    let config_file = Config {
        owner: params.owner.clone(),
        trading_private_key: Zeroizing::new(bs58::encode(&*bytes).into_string()),
    };
    let json = Zeroizing::new(serde_json::to_vec_pretty(&config_file).expect("configuration JSON"));
    write_private(&config_path(config)?, &json)?;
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

/// Write a complete private file (mode 600 on Unix) beside the destination, then
/// rename it into place, so readers see the old or new file and never a partial one.
fn write_private(path: &Path, bytes: &[u8]) -> Result<(), CliError> {
    let error = || invalid("cannot write configuration file");
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    fs::create_dir_all(parent).map_err(|_| invalid("cannot create configuration directory"))?;
    let mut prefix = path
        .file_name()
        .ok_or_else(|| invalid("invalid configuration path"))?
        .to_os_string();
    prefix.push(".tmp-");
    let mut file = tempfile::Builder::new()
        .prefix(&prefix)
        .tempfile_in(parent)
        .map_err(|_| error())?;
    file.write_all(bytes).map_err(|_| error())?;
    file.as_file().sync_all().map_err(|_| error())?;
    file.persist(path)
        .map_err(|_| invalid("cannot replace configuration file"))?;
    Ok(())
}

fn invalid(message: &str) -> CliError {
    CliError::new(Category::Validation, "CREDENTIALS", message)
}
