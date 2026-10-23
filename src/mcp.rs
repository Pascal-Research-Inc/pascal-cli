//! Read-only stdio adapter using the same catalog, parameter decoding, and operations as the CLI.

use std::{sync::Arc, time::Duration};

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
use crate::error::{Category, CliError};
use crate::params::SchemaParams;
use crate::response::Failure;

pub struct Server {
    client: Client,
    tools: Vec<(Tool, String)>,
}

impl Server {
    pub fn new(client: Client) -> Self {
        let catalog = schema::run(&SchemaParams { command: vec![] }).expect("operation catalog");
        let tools = catalog
            .data
            .commands
            .into_iter()
            .filter(|c| c.read_only && c.network_required)
            .map(|c| {
                let name = format!("pascal_{}", c.command.replace(' ', "_"));
                let tool = Tool::new(
                    name,
                    c.description,
                    Arc::new(c.input.as_object().expect("input schema").clone()),
                )
                .with_annotations(ToolAnnotations::new().read_only(true).destructive(false));
                (tool, c.command)
            })
            .collect();
        Self { client, tools }
    }

    /// Unknown tools are protocol errors; parameter and API failures are tool results.
    pub async fn call(
        &self,
        name: &str,
        arguments: Map<String, Value>,
    ) -> Result<CallToolResult, ErrorData> {
        let (_, command) = self
            .tools
            .iter()
            .find(|(t, _)| t.name == name)
            .ok_or_else(|| ErrorData::invalid_params(format!("Unknown tool: {name}"), None))?;
        let input = command
            .split(' ')
            .rev()
            .fold(Value::Object(arguments), |args, key| json!({(key): args}));
        let result = match serde_json::from_value::<Command>(input) {
            Ok(command) => commands::execute(&self.client, &command).await,
            Err(error) => Err(CliError::usage(error.to_string())),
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

impl ServerHandler for Server {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new("pascal", env!("CARGO_PKG_VERSION")))
            .with_instructions("Public Pascal reads only. Results match CLI JSON, including freshness metadata. Historical calls return one page; pass data.next_cursor as before_cursor to continue. Snapshots may be cached. No credentials or signing tools are available.")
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

pub async fn run(timeout: Duration) -> Result<(), CliError> {
    let server = Server::new(Client::new(READ_URL, timeout)?);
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
