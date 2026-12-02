//! Stdio adapter using the same catalog, parameter decoding, and operations as the CLI.

use std::{
    io::{self, IsTerminal, Write},
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use rmcp::model::{
    CallToolRequestParams, CallToolResponse, CallToolResult, Implementation, ListResourcesResult,
    ListToolsResult, PaginatedRequestParams, ReadResourceRequestParams, ReadResourceResponse,
    ReadResourceResult, Resource, ResourceContents, ServerCapabilities, ServerConfig, Tool,
    ToolAnnotations,
};
use rmcp::service::RequestContext;
use rmcp::{ErrorData, RoleServer, ServerHandler, ServiceExt};
use serde_json::{Map, Value, json};

use crate::agent;
use crate::api::{Client, READ_URL};
use crate::cli::Command;
use crate::commands::{self, CommandResult, doctor, schema};
use crate::credentials::Credentials;
use crate::error::{Category, CliError};
use crate::params::SchemaParams;
use crate::params::orders::UsdAmount;
use crate::response::Failure;

/// A successful result larger than this, in bytes of JSON, becomes RESULT_TOO_LARGE so
/// one call cannot flood the agent's context. It is about 25,000 tokens.
const MAX_RESULT_BYTES: usize = 100_000;
/// Inputs that shrink a result, suggested when one is too large.
const NARROWING: [&str; 6] = [
    "limit",
    "symbol",
    "symbols",
    "timeframe",
    "start_time_ms",
    "exclude_orders",
];

pub struct Server {
    client: Client,
    tools: Vec<(Tool, String)>,
    credentials: Option<Credentials>,
    config: Option<PathBuf>,
    max_order_usd: Option<UsdAmount>,
}

impl Server {
    pub fn new(client: Client) -> Self {
        Self::build(client, None)
    }

    /// Enable the three order tools; each call still requires acknowledgement.
    pub fn with_trading(client: Client, credentials: Credentials) -> Self {
        Self::build(client, Some(credentials))
    }

    pub fn with_config(mut self, config: Option<&Path>) -> Self {
        self.config = config.map(Path::to_path_buf);
        self
    }

    /// Set by the operator at startup; tool calls cannot raise it.
    pub fn with_max_order_usd(mut self, limit: Option<UsdAmount>) -> Self {
        self.max_order_usd = limit;
        self
    }

    fn build(client: Client, credentials: Option<Credentials>) -> Self {
        let catalog = schema::run(&SchemaParams { command: vec![] }).expect("operation catalog");
        let tools = catalog
            .data
            .commands
            .into_iter()
            .filter(|c| {
                c.network_required
                    && !c.streaming
                    && (c.read_only && !c.auth_required
                        || credentials.is_some() && is_order_write(&c.command))
            })
            .map(|c| {
                let name = format!("pascal_{}", c.command.replace([' ', '-'], "_"));
                let mut input = c.input;
                if is_order_write(&c.command) {
                    input["properties"]["acknowledged"] = json!({"type":"boolean", "const":true,
                        "description":"Set true to submit this order operation; not needed with dry_run."});
                    input["properties"]["dry_run"] = json!({"type":"boolean",
                        "description":"Preview the operation, including the bid or ask a buy or sell becomes, without signing or submitting it."});
                    // Submitting needs acknowledged; a preview needs only dry_run.
                    input["anyOf"] = json!([{"required":["acknowledged"]},
                        {"required":["dry_run"],"properties":{"dry_run":{"const":true}}}]);
                }
                let tool = Tool::new(
                    name,
                    c.description,
                    Arc::new(input.as_object().expect("input schema").clone()),
                )
                .with_annotations(
                    ToolAnnotations::new()
                        .read_only(c.read_only)
                        .destructive(!c.read_only),
                );
                (tool, c.command)
            })
            .collect();
        Self {
            client,
            tools,
            credentials,
            config: None,
            max_order_usd: None,
        }
    }

    /// Unknown tools are protocol errors; parameter and API failures are tool results.
    /// Every call to a known tool writes one audit line.
    pub async fn call(
        &self,
        name: &str,
        arguments: Map<String, Value>,
    ) -> Result<CallToolResult, ErrorData> {
        let (tool, command) = self
            .tools
            .iter()
            .find(|(t, _)| t.name == name)
            .ok_or_else(|| ErrorData::invalid_params(format!("Unknown tool: {name}"), None))?;
        let started = Instant::now();
        let logged = Value::Object(arguments.clone());
        let error = match self.run(command, arguments).await.map(serde_json::to_value) {
            Ok(Ok(value)) => {
                let bytes = value.to_string().len();
                if bytes <= MAX_RESULT_BYTES {
                    audit(name, logged, "ok", started);
                    return Ok(CallToolResult::structured(value));
                }
                too_large(tool, bytes)
            }
            Ok(Err(error)) => return Err(ErrorData::internal_error(error.to_string(), None)),
            Err(error) => error,
        };
        audit(name, logged, &error.code, started);
        serde_json::to_value(Failure::new(&error))
            .map(CallToolResult::structured_error)
            .map_err(|e| ErrorData::internal_error(e.to_string(), None))
    }

    /// Decode the arguments into the CLI's command, then fill in defaults, check the
    /// order limit, and run it exactly as the CLI does.
    async fn run(
        &self,
        command: &str,
        mut arguments: Map<String, Value>,
    ) -> Result<CommandResult, CliError> {
        let mut dry_run = false;
        if is_order_write(command) {
            dry_run = match arguments.remove("dry_run") {
                None | Some(Value::Bool(false)) => false,
                Some(Value::Bool(true)) => true,
                Some(_) => return Err(CliError::usage("dry_run must be true or false")),
            };
            let acknowledged = arguments.remove("acknowledged") == Some(Value::Bool(true));
            if !dry_run && !acknowledged {
                return Err(CliError::usage(
                    "Order tools require acknowledged: true, or dry_run: true for a preview",
                ));
            }
        }
        let input = command
            .split(' ')
            .rev()
            .fold(Value::Object(arguments), |args, key| json!({(key): args}));
        let mut command = serde_json::from_value::<Command>(input)
            .map_err(|error| CliError::usage(error.to_string()))?;
        if dry_run
            && let Command::Order(order) = &mut command
            && let Some(write) = order.write_options_mut()
        {
            write.dry_run = true;
        }
        let credentials = self.credentials.as_ref();
        // Doctor checks this server: its credentials exist only with --enable-trading,
        // and it reports the server's order limit.
        if let Command::Doctor(_) = command {
            let credentials = credentials.ok_or_else(|| {
                let mut error = CliError::usage("trading is not enabled on this MCP server");
                error.hint = Some("Start the server with `pascal mcp --enable-trading`.".into());
                error
            });
            return doctor::run(&self.client, credentials, Ok(self.max_order_usd.clone()))
                .await
                .map(|r| CommandResult::Doctor(Box::new(r)));
        }
        commands::resolve_defaults(&mut command, credentials, self.config.as_deref())?;
        commands::check_max_order(&command, self.max_order_usd.as_ref())?;
        commands::execute(&self.client, &mut command, credentials).await
    }
}

/// One JSON line per tool call on stderr, so the operator can see every attempt,
/// including rejected orders and dry runs. Tool arguments never hold secrets.
fn audit(tool: &str, arguments: Value, outcome: &str, started: Instant) {
    let time_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_millis());
    let line = json!({"mcp_audit": {"time_ms": time_ms, "tool": tool, "arguments": arguments,
        "outcome": outcome, "duration_ms": started.elapsed().as_millis()}});
    let _ = writeln!(io::stderr().lock(), "{line}");
}

fn too_large(tool: &Tool, bytes: usize) -> CliError {
    // Suggest only the optional inputs this tool takes.
    let properties = tool.input_schema.get("properties");
    let required = tool.input_schema.get("required");
    let narrowing: Vec<_> = NARROWING
        .into_iter()
        .filter(|name| properties.and_then(|p| p.get(*name)).is_some())
        .filter(|name| {
            !required.is_some_and(|r| r.as_array().is_some_and(|r| r.contains(&json!(name))))
        })
        .collect();
    let mut error = CliError::new(
        Category::Validation,
        "RESULT_TOO_LARGE",
        format!(
            "The result is {} KB, more than the {} KB one tool result may be",
            bytes / 1000,
            MAX_RESULT_BYTES / 1000
        ),
    );
    error.hint = Some(if narrowing.is_empty() {
        "Run the same command with the pascal CLI and -o json for the full result.".into()
    } else {
        format!("Call it again with a narrower {}.", narrowing.join(" or "))
    });
    error
}

/// Documents for agents: the guide, each skill, and the full catalog.
fn resources() -> Vec<Resource> {
    let mut resources = vec![
        Resource::new("pascal://context", "context")
            .with_description("The guide for AI agents: units, Yes and No orders, the safe trading loop, and recovery. Read it before trading.")
            .with_mime_type("text/markdown"),
    ];
    resources.extend(agent::SKILLS.iter().map(|(name, _)| {
        Resource::new(format!("pascal://skills/{name}"), format!("{name} skill"))
            .with_description(format!(
                "The {name} skill, as installed by pascal agent install."
            ))
            .with_mime_type("text/markdown")
    }));
    resources.push(
        Resource::new("pascal://schema", "schema")
            .with_description("Every operation's input and output JSON Schemas; tool definitions omit output schemas.")
            .with_mime_type("application/json"),
    );
    resources
}

fn read(uri: &str) -> Option<(String, &'static str)> {
    if uri == "pascal://context" {
        return Some((agent::CONTEXT.into(), "text/markdown"));
    }
    if uri == "pascal://schema" {
        let catalog = schema::run(&SchemaParams { command: vec![] }).ok()?.data;
        return Some((serde_json::to_string(&catalog).ok()?, "application/json"));
    }
    let name = uri.strip_prefix("pascal://skills/")?;
    agent::SKILLS
        .iter()
        .find(|(skill, _)| *skill == name)
        .map(|(_, text)| ((*text).into(), "text/markdown"))
}

fn is_order_write(command: &str) -> bool {
    matches!(
        command,
        "order buy"
            | "order sell"
            | "order place"
            | "order cancel"
            | "order cancel-all"
            | "order batch"
    )
}

impl ServerHandler for Server {
    fn get_info(&self) -> ServerConfig {
        let limit = match &self.max_order_usd {
            Some(limit) => format!(
                " Orders that could lock more than {limit} USD of collateral are rejected before signing; reduce-only orders and cancels are not limited."
            ),
            None => String::new(),
        };
        let common = "Prices are USD per contract from 0 to 1, as decimal strings; sizes are whole contracts. Results match the CLI's JSON, including freshness metadata, and snapshots may be cached. Paginated reads return one page; pass data.next_cursor unchanged as before_cursor. A result too large for one call fails with RESULT_TOO_LARGE, and its hint names the inputs that narrow it. Output schemas are in the pascal://schema resource.";
        let instructions = match &self.credentials {
            Some(credentials) => format!(
                "Pascal prediction market tools. Read the pascal://context resource before trading, and call pascal_doctor first. Order tools trade for owner {}, enabled by this server's operator; omitted owners default to it, and an explicit order owner must match it.{limit} Use pascal_order_buy and pascal_order_sell for Yes and No, with the price of the outcome itself. Preview an order with dry_run: true, which signs and sends nothing and needs no acknowledged. Submitting needs acknowledged: true; confirm each order with the human unless the operator allowed you to trade on your own. Each call is logged to the server's stderr. Writes are never retried: after WRITE_OUTCOME_UNKNOWN, call pascal_order_status, or pascal_order_list after a cancel-all, with the arguments in error.details.check_command before any other write; a not_found status does not prove a rejection. {common}",
                credentials.owner
            ),
            None => format!(
                "Pascal prediction market reads. Read the pascal://context resource for units and conventions. Omitted owners default to the configured account. Trading tools are off; the operator turns them on by starting the server with pascal mcp --enable-trading. {common}"
            ),
        };
        ServerConfig::new(
            ServerCapabilities::builder()
                .enable_tools()
                .enable_resources()
                .build(),
        )
        .with_server_info(Implementation::new("pascal", env!("CARGO_PKG_VERSION")))
        .with_instructions(instructions)
    }

    async fn list_resources(
        &self,
        _: Option<PaginatedRequestParams>,
        _: RequestContext<RoleServer>,
    ) -> Result<ListResourcesResult, ErrorData> {
        Ok(ListResourcesResult::with_all_items(resources()))
    }

    async fn read_resource(
        &self,
        request: ReadResourceRequestParams,
        _: RequestContext<RoleServer>,
    ) -> Result<ReadResourceResponse, ErrorData> {
        let (text, mime) = read(&request.uri).ok_or_else(|| {
            ErrorData::resource_not_found(format!("Unknown resource: {}", request.uri), None)
        })?;
        let contents = ResourceContents::text(text, request.uri).with_mime_type(mime);
        Ok(ReadResourceResult::new(vec![contents]).into())
    }

    fn get_tool(&self, name: &str) -> Option<Tool> {
        self.tools
            .iter()
            .find(|(t, _)| t.name == name)
            .map(|(t, _)| t.clone())
    }

    async fn list_tools(
        &self,
        request: Option<PaginatedRequestParams>,
        _: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, ErrorData> {
        if request.is_some_and(|r| r.cursor.is_some()) {
            return Err(ErrorData::invalid_params(
                "The tool list has no next page",
                None,
            ));
        }
        Ok(ListToolsResult::with_all_items(
            self.tools.iter().map(|(t, _)| t.clone()).collect(),
        ))
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        _: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        self.call(&request.name, request.arguments.unwrap_or_default())
            .await
            .map(Into::into)
    }
}

/// Shown on stderr when a person starts the server in a terminal; MCP clients use
/// pipes, so they never see it.
const TERMINAL_NOTE: &str = r#"pascal mcp is an MCP server for AI clients and talks JSON-RPC on stdin and stdout.
Add it to your client's MCP config:
  {"mcpServers":{"pascal":{"command":"pascal","args":["mcp"]}}}
To allow trading, add "--enable-trading", "--max-order-usd", "50" to args.
Details: https://github.com/Pascal-Research-Inc/pascal-cli/blob/main/docs/agents.md
Press Ctrl-C to quit."#;

pub async fn run(
    timeout: Duration,
    enable_trading: bool,
    max_order_usd: Option<UsdAmount>,
    config: Option<&std::path::Path>,
) -> Result<(), CliError> {
    let client = Client::new(READ_URL, timeout)?;
    let server = if enable_trading {
        Server::with_trading(client, Credentials::load(config)?)
    } else {
        Server::new(client)
    }
    .with_config(config)
    .with_max_order_usd(max_order_usd);
    if io::stdin().is_terminal() {
        eprintln!("{TERMINAL_NOTE}");
    }
    let service = server
        .serve(rmcp::transport::stdio())
        .await
        .map_err(|e| CliError::new(Category::Io, "MCP", e.to_string()))?;
    service
        .waiting()
        .await
        .map_err(|e| CliError::new(Category::Io, "MCP", e.to_string()))?;
    Ok(())
}
