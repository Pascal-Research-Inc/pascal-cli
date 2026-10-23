//! Offline operation catalog. Parameter and result schemas use the actual Rust types.

use clap::{Command, CommandFactory};
use schemars::JsonSchema;
use schemars::generate::SchemaSettings;
use serde::Serialize;
use serde_json::Value;

use super::{VersionResult, markets};
use crate::cli::{Cli, GlobalArgs};
use crate::error::{Category, CliError};
use crate::params::{MarketGetParams, MarketListParams, SchemaParams};
use crate::response::{Failure, SCHEMA_VERSION, Success};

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
    /// JSON Schema of every JSON failure response, including usage errors.
    pub failure: Value,
    pub commands: Vec<CommandSchema>,
}

#[derive(Serialize, JsonSchema)]
pub struct CommandSchema {
    pub command: String,
    pub description: String,
    pub args: Vec<Argument>,
    /// JSON Schema for shared operation parameters, including typed defaults.
    pub input: Value,
    /// JSON Schema of the response data alone.
    pub output: Value,
    /// JSON Schema of the complete successful response, including metadata.
    pub response: Value,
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
    response: fn() -> Value,
    network: bool,
}

impl Definition {
    fn new<P: JsonSchema, R: JsonSchema>(path: &'static [&'static str], network: bool) -> Self {
        Self {
            path,
            input: schema::<P>,
            response: schema::<R>,
            network,
        }
    }
}

// Result aliases are shared with the dispatcher. Coverage tests compare this list
// against clap leaves, so a new public command cannot silently lack a contract.
fn definitions() -> [Definition; 4] {
    [
        Definition::new::<MarketListParams, markets::ListResult>(&["market", "list"], true),
        Definition::new::<MarketGetParams, markets::GetResult>(&["market", "get"], true),
        Definition::new::<EmptyParams, VersionResult>(&["version"], false),
        Definition::new::<SchemaParams, Success<Catalog>>(&["schema"], false),
    ]
}

#[derive(JsonSchema)]
#[schemars(deny_unknown_fields)]
struct EmptyParams {}

pub fn run(params: &SchemaParams) -> Result<Success<Catalog>, CliError> {
    let mut root = Cli::command();
    root.build();
    let prefix: Vec<_> = params.command.iter().map(String::as_str).collect();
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
        let response = (def.response)();
        let mut output = response["properties"]["data"].clone();
        // An extracted data schema must retain the definitions its references use.
        if let Some(defs) = response.get("$defs") {
            output["$defs"] = defs.clone();
        }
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
            description: command
                .get_about()
                .map(ToString::to_string)
                .unwrap_or_default(),
            args: describe_args(command, false),
            input: (def.input)(),
            output,
            response,
            read_only: true,
            auth_required: false,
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
        usage: "JSON responses use stdout, including failures. Exit status is 0 on success, 1 for runtime failures, and 2 for invalid arguments. Help and --version are text. Explicit -o overrides PASCAL_CLI_OUTPUT; otherwise terminals use table output and pipes use JSON.".into(),
        model_policy: "Market schemas describe known fields and allow additional API fields. Nested display metadata marked as objects has an intentionally unspecified shape. x-pascal-schema-coverage=partial identifies these views. Raw JSON preserves unknown fields, missing fields, and nulls; this is not a complete API specification.".into(),
        global_args: describe_args(&root, true),
        global_input: schema::<GlobalArgs>(),
        failure: schema::<Failure<'static>>(),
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
