//! Stdio adapter using the same catalog, parameter decoding, and operations as the CLI.

use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use rmcp::model::{
    CallToolRequestParams, CallToolResponse, CallToolResult, Implementation, ListToolsResult,
    PaginatedRequestParams, ServerCapabilities, ServerConfig, Tool, ToolAnnotations,
};
use rmcp::service::RequestContext;
use rmcp::{ErrorData, RoleServer, ServerHandler, ServiceExt};
use serde_json::{Map, Value, json};

use crate::api::{Client, READ_URL};
use crate::cli::Command;
use crate::commands::{self, schema};
use crate::credentials::Credentials;
use crate::error::{Category, CliError};
use crate::params::SchemaParams;
use crate::params::orders::UsdAmount;
use crate::response::Failure;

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
                        "description":"Set true to acknowledge submitting this order operation."});
                    input
                        .as_object_mut()
                        .expect("input schema")
                        .entry("required")
                        .or_insert_with(|| json!([]))
                        .as_array_mut()
                        .expect("required order inputs")
                        .push(json!("acknowledged"));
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
    pub async fn call(
        &self,
        name: &str,
        mut arguments: Map<String, Value>,
    ) -> Result<CallToolResult, ErrorData> {
        let (_, command) = self
            .tools
            .iter()
            .find(|(t, _)| t.name == name)
            .ok_or_else(|| ErrorData::invalid_params(format!("Unknown tool: {name}"), None))?;
        let result = if is_order_write(command)
            && arguments.remove("acknowledged") != Some(Value::Bool(true))
        {
            Err(CliError::usage("Order tools require acknowledged: true"))
        } else {
            let input = command
                .split(' ')
                .rev()
                .fold(Value::Object(arguments), |args, key| json!({(key): args}));
            match serde_json::from_value::<Command>(input) {
                Ok(mut command) => {
                    let credentials = self.credentials.as_ref();
                    let ready = commands::resolve_defaults(
                        &mut command,
                        credentials,
                        self.config.as_deref(),
                    )
                    .and_then(|()| {
                        commands::check_max_order(&command, self.max_order_usd.as_ref())
                    });
                    match ready {
                        Ok(()) => commands::execute(&self.client, &mut command, credentials).await,
                        Err(error) => Err(error),
                    }
                }
                Err(error) => Err(CliError::usage(error.to_string())),
            }
        };
        match result {
            Ok(result) => serde_json::to_value(result).map(CallToolResult::structured),
            Err(error) => {
                serde_json::to_value(Failure::new(&error)).map(CallToolResult::structured_error)
            }
        }
        .map_err(|e| ErrorData::internal_error(e.to_string(), None))
    }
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
        let instructions = match &self.credentials {
            Some(credentials) => format!("Order tools are enabled for owner {} by this server's operator.{limit} Omitted owners default to that account; an explicit order owner must match it. Include acknowledged: true on every order call. Writes are never retried. WRITE_OUTCOME_UNKNOWN means a write may have applied; before another write, call pascal_order_status (or pascal_order_list after cancel-all) with the arguments in error.details.check_command. A not_found status does not prove rejection. Results match CLI JSON. Paginated reads return one page; pass data.next_cursor unchanged as before_cursor.", credentials.owner),
            None => "Public Pascal reads only. Omitted owners default to the configured account. Results match CLI JSON, including freshness metadata. Paginated reads return one page; pass data.next_cursor unchanged as before_cursor. Snapshots may be cached. Trading tools are disabled.".into(),
        };
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new("pascal", env!("CARGO_PKG_VERSION")))
            .with_instructions(instructions)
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
