//! Offline operation catalog. Parameter and result schemas use the actual Rust types.

use clap::{Command, CommandFactory};
use schemars::JsonSchema;
use schemars::generate::SchemaSettings;
use serde::Serialize;
use serde_json::Value;

use super::{IdentityResult, VersionResult, accounts, auth, doctor, markets, orders};
use crate::cli::{Cli, GlobalArgs};
use crate::credentials::ConfigureParams;
use crate::error::{Category, CliError};
use crate::models::{Book, Candle, MarkPriceCandle, Trade};
use crate::params::history::{
    BatchCandlesParams, BatchTradesParams, PnlMoversParams, PnlParams, PositionHistoryParams,
    ResolutionsParams, ResolvedMarketsParams,
};
use crate::params::orders::{
    BatchParams, CancelAllParams, CancelParams, OrderListParams, OrderStatusParams, OutcomeParams,
    PlaceParams,
};
use crate::params::{
    AccountParams, CandleParams, DoctorParams, FillsParams, MarketEventParams, MarketGetParams,
    MarketListParams, MarketSearchParams, SchemaParams, TradesParams, TransfersParams,
};
use crate::response::{Failure, SCHEMA_VERSION, Success};
use crate::watch::{models as ws, params as watch};

#[derive(Serialize, JsonSchema)]
pub struct Catalog {
    pub name: String,
    pub version: String,
    pub schema_version: u8,
    pub usage: String,
    pub model_policy: String,
    pub global_args: Vec<Argument>,
    /// JSON Schema of global options; these are not operation inputs.
    pub global_input: Value,
    /// Shared success envelope. Validate data against the command's output schema.
    pub success: Value,
    /// JSON Schema of every JSON failure response, including usage errors.
    pub failure: Value,
    /// Shared data schema for order --dry-run results, with one preview per item for
    /// order batch; no credentials or network are used.
    pub preview: Value,
    /// Shared watch envelope. Each message payload uses the command's output schema.
    pub stream: Value,
    pub commands: Vec<CommandSchema>,
}

#[derive(Serialize, JsonSchema)]
pub struct CommandSchema {
    pub command: String,
    pub description: String,
    pub args: Vec<Argument>,
    /// JSON Schema for shared operation parameters, including typed defaults.
    pub input: Value,
    /// JSON Schema of data for finite commands, or data.message.data for watch commands.
    pub output: Value,
    /// Emits JSON Lines using the catalog's shared stream envelope; not an MCP tool.
    pub streaming: bool,
    pub read_only: bool,
    pub auth_required: bool,
    pub network_required: bool,
    pub examples: Vec<String>,
}

#[derive(Serialize, JsonSchema)]
pub struct Argument {
    /// Rust parameter name, also used as the input schema property name.
    pub id: String,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub short: Option<String>,
    pub required: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub env: Option<String>,
}

struct Definition {
    path: &'static [&'static str],
    input: fn() -> Value,
    output: fn() -> Value,
    network: bool,
    read_only: bool,
    auth: bool,
    streaming: bool,
}

impl Definition {
    fn new<P: JsonSchema, R: ResponseData>(path: &'static [&'static str], network: bool) -> Self {
        Self {
            path,
            input: schema::<P>,
            output: schema::<R::Data>,
            network,
            read_only: true,
            auth: false,
            streaming: false,
        }
    }

    fn mutating(mut self) -> Self {
        self.read_only = false;
        self
    }
    fn authenticated(mut self) -> Self {
        self.auth = true;
        self
    }
    fn streaming(mut self) -> Self {
        self.streaming = true;
        self
    }
}

// Keep discovery tied to the handlers' result aliases without repeating envelopes.
trait ResponseData {
    type Data: JsonSchema;
}

impl<T: JsonSchema> ResponseData for Success<T> {
    type Data = T;
}

// Result aliases are shared with the dispatcher. Coverage tests compare this list
// against clap leaves, so a new public command cannot silently lack a contract.
fn definitions() -> [Definition; 41] {
    [
        Definition::new::<MarketListParams, markets::ListResult>(&["market", "list"], true),
        Definition::new::<MarketGetParams, markets::GetResult>(&["market", "get"], true),
        Definition::new::<MarketEventParams, markets::ListResult>(&["market", "event"], true),
        Definition::new::<MarketSearchParams, markets::ListResult>(&["market", "search"], true),
        Definition::new::<MarketGetParams, markets::BookResult>(&["market", "book"], true),
        Definition::new::<TradesParams, markets::TradesResult>(&["market", "trades"], true),
        Definition::new::<CandleParams, markets::CandlesResult>(&["market", "candles"], true),
        Definition::new::<CandleParams, markets::MarkPriceCandlesResult>(
            &["market", "mark-price-candles"],
            true,
        ),
        Definition::new::<BatchCandlesParams, markets::BatchCandlesResult>(
            &["market", "mark-price-candles-batch"],
            true,
        ),
        Definition::new::<BatchTradesParams, markets::BatchTradesResult>(
            &["market", "trades-batch"],
            true,
        ),
        Definition::new::<ResolvedMarketsParams, markets::ListResult>(
            &["market", "resolved"],
            true,
        ),
        Definition::new::<AccountParams, accounts::GetResult>(&["account", "get"], true),
        Definition::new::<FillsParams, accounts::FillsResult>(&["account", "fills"], true),
        Definition::new::<TransfersParams, accounts::TransfersResult>(
            &["account", "transfers"],
            true,
        ),
        Definition::new::<PositionHistoryParams, accounts::PositionHistoryResult>(
            &["account", "position-history"],
            true,
        ),
        Definition::new::<ResolutionsParams, accounts::ResolutionsResult>(
            &["account", "resolutions"],
            true,
        ),
        Definition::new::<PnlParams, accounts::PnlResult>(&["account", "pnl"], true),
        Definition::new::<PnlMoversParams, accounts::PnlMoversResult>(
            &["account", "pnl-movers"],
            true,
        ),
        Definition::new::<DoctorParams, doctor::DoctorResult>(&["doctor"], true),
        Definition::new::<crate::agent::InstallParams, crate::agent::InstallResult>(
            &["agent", "install"],
            false,
        )
        .mutating(),
        Definition::new::<EmptyParams, VersionResult>(&["version"], false),
        Definition::new::<ConfigureParams, IdentityResult>(&["auth", "configure"], false)
            .mutating(),
        Definition::new::<EmptyParams, IdentityResult>(&["auth", "status"], false).authenticated(),
        Definition::new::<EmptyParams, auth::CheckResult>(&["auth", "check"], true).authenticated(),
        Definition::new::<OutcomeParams, orders::PlaceResult>(&["order", "buy"], true)
            .mutating()
            .authenticated(),
        Definition::new::<OutcomeParams, orders::PlaceResult>(&["order", "sell"], true)
            .mutating()
            .authenticated(),
        Definition::new::<PlaceParams, orders::PlaceResult>(&["order", "place"], true)
            .mutating()
            .authenticated(),
        Definition::new::<CancelParams, orders::CancelResult>(&["order", "cancel"], true)
            .mutating()
            .authenticated(),
        Definition::new::<CancelAllParams, orders::CancelAllResult>(&["order", "cancel-all"], true)
            .mutating()
            .authenticated(),
        Definition::new::<BatchParams, orders::BatchResult>(&["order", "batch"], true)
            .mutating()
            .authenticated(),
        Definition::new::<OrderListParams, orders::ListResult>(&["order", "list"], true),
        Definition::new::<OrderStatusParams, orders::StatusResult>(&["order", "status"], true),
        Definition::new::<SchemaParams, Success<Catalog>>(&["schema"], false),
        Definition::new::<watch::MarketParams, Success<Book>>(&["watch", "book"], true).streaming(),
        Definition::new::<watch::MarketParams, Success<Vec<Trade>>>(&["watch", "trades"], true)
            .streaming(),
        Definition::new::<watch::StreamOptions, Success<Vec<Trade>>>(
            &["watch", "all-trades"],
            true,
        )
        .streaming(),
        Definition::new::<watch::StreamOptions, Success<Vec<Trade>>>(
            &["watch", "filtered-trades"],
            true,
        )
        .streaming(),
        Definition::new::<watch::CandleParams, Success<Vec<Candle>>>(&["watch", "candles"], true)
            .streaming(),
        Definition::new::<watch::CandleParams, Success<Vec<MarkPriceCandle>>>(
            &["watch", "mark-price-candles"],
            true,
        )
        .streaming(),
        Definition::new::<watch::AccountParams, Success<ws::AccountUpdate>>(
            &["watch", "account"],
            true,
        )
        .streaming(),
        Definition::new::<watch::StreamOptions, Success<Vec<ws::MarketUpdate>>>(
            &["watch", "markets"],
            true,
        )
        .streaming(),
    ]
}

#[derive(JsonSchema)]
#[schemars(deny_unknown_fields)]
struct EmptyParams {}

pub fn run(params: &SchemaParams) -> Result<Success<Catalog>, CliError> {
    let mut root = Cli::command();
    root.build();
    let mut parent = &root;
    let prefix: Vec<_> = params
        .command
        .iter()
        .map(|name| match parent.find_subcommand(name) {
            Some(command) => {
                parent = command;
                command.get_name()
            }
            None => name.as_str(),
        })
        .collect();
    let mut commands = Vec::new();
    for def in definitions() {
        if !def.path.starts_with(&prefix) {
            continue;
        }
        let command = def.path.iter().fold(&root, |parent, name| {
            parent
                .find_subcommand(name)
                .expect("registered command exists")
        });
        let examples = command
            .get_after_help()
            .map(ToString::to_string)
            .unwrap_or_default()
            .lines()
            .map(str::trim)
            .filter(|line| line.starts_with("pascal "))
            .map(str::to_owned)
            .collect();
        commands.push(CommandSchema {
            command: def.path.join(" "),
            // The full help text, which explains the commands agents most often misuse.
            description: command
                .get_long_about()
                .or(command.get_about())
                .map(ToString::to_string)
                .unwrap_or_default(),
            args: describe_args(command, false),
            input: (def.input)(),
            output: (def.output)(),
            streaming: def.streaming,
            read_only: def.read_only,
            auth_required: def.auth,
            network_required: def.network,
            examples,
        });
    }
    if commands.is_empty() {
        return Err(CliError::new(
            Category::NotFound,
            "UNKNOWN_COMMAND",
            format!("No command matches {:?}.", params.command.join(" ")),
        ));
    }
    Ok(Success::new(Catalog {
        name: root.get_name().into(),
        version: env!("CARGO_PKG_VERSION").into(),
        schema_version: SCHEMA_VERSION,
        usage: "JSON responses use stdout, including failures. Watch emits JSON Lines using stream; validate data.message.data against the command's output schema. Reconnecting means continuity was lost: discard prior local state and wait for a fresh snapshot. Exit status is 0 on success, 1 for runtime failures, 2 for invalid arguments, and 5 when a write may have applied (WRITE_OUTCOME_UNKNOWN). order batch and order cancel-all --all-markets return ok: true with each item's own response and exit 1 if any item failed, or 5 if any item's outcome is unknown. Help, --version, and pascal agent context (the guide for AI agents) are text. Explicit -o overrides PASCAL_CLI_OUTPUT; otherwise terminals use table output and pipes use JSON.".into(),
        model_policy: "Response models are maintained from https://docs.pascal.trade/llms/api.txt; JSON Schemas are derived from these local types. Output enum values remain open strings. Raw JSON preserves unknown additive fields, missing fields, and nulls. The mcp service runs a separate protocol, and agent context prints text, so neither is listed in this catalog.".into(),
        global_args: describe_args(&root, true),
        global_input: schema::<GlobalArgs>(),
        success: schema::<Success<Value>>(),
        failure: schema::<Failure<'static>>(),
        preview: schema::<orders::PreviewData>(),
        stream: schema::<Success<ws::StreamEvent>>(),
        commands,
    }))
}

fn describe_args(command: &Command, global: bool) -> Vec<Argument> {
    command
        .get_arguments()
        .filter(|arg| !matches!(arg.get_id().as_str(), "help" | "version"))
        .filter(|arg| arg.is_global_set() == global)
        .map(|arg| Argument {
            id: arg.get_id().to_string(),
            name: arg.get_long().map_or_else(
                || format!("<{}>", arg.get_id().as_str().to_uppercase()),
                |long| format!("--{long}"),
            ),
            short: arg.get_short().map(|short| format!("-{short}")),
            required: arg.is_required_set(),
            description: arg.get_help().map(ToString::to_string),
            env: arg.get_env().map(|env| env.to_string_lossy().into_owned()),
        })
        .collect()
}

pub fn schema<T: JsonSchema>() -> Value {
    SchemaSettings::draft2020_12()
        .into_generator()
        .into_root_schema_for::<T>()
        .to_value()
}
