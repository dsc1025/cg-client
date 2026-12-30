use crate::clients;
use rmcp::{
    ErrorData, ServerHandler, schemars, tool, tool_handler, tool_router,
    handler::server::{router::tool::ToolRouter, wrapper::Parameters},
    model::{CallToolResult, ContentBlock, Implementation, ServerCapabilities, ServerConfig},
};
use std::sync::Arc;
use tokio::sync::Mutex;

#[derive(serde::Deserialize, schemars::JsonSchema)]
struct Target {
    instance_id: String,
}

#[derive(serde::Deserialize, schemars::JsonSchema)]
struct Query {
    instance_id: Option<String>,
}

#[derive(Clone)]
pub struct Server {
    tool_router: ToolRouter<Self>,
    selected: Arc<Mutex<Option<String>>>,
}

fn success(value: impl serde::Serialize) -> CallToolResult {
    CallToolResult::success(vec![ContentBlock::text(serde_json::json!(value).to_string())])
}

fn failure(error: impl std::fmt::Display) -> CallToolResult {
    CallToolResult::error(vec![ContentBlock::text(error.to_string())])
}

#[tool_router]
impl Server {
    pub fn new() -> Self {
        Self { tool_router: Self::tool_router(), selected: Arc::default() }
    }

    #[tool(description = "List local CG test clients with instance IDs, frame snapshots and per-PID errors.")]
    async fn client_list(&self) -> Result<CallToolResult, ErrorData> {
        Ok(match clients::list().await {
            Ok(list) => success(list),
            Err(error) => failure(error),
        })
    }

    #[tool(description = "Verify and select a CG instance as the default for this MCP process.")]
    async fn client_select(&self, Parameters(target): Parameters<Target>) -> Result<CallToolResult, ErrorData> {
        Ok(match clients::status(&target.instance_id).await {
            Ok(status) => {
                *self.selected.lock().await = Some(target.instance_id);
                success(status)
            }
            Err(error) => failure(error),
        })
    }

    #[tool(description = "Read a CG frame snapshot by instance_id, or use the selected instance if omitted.")]
    async fn client_status(&self, Parameters(query): Parameters<Query>) -> Result<CallToolResult, ErrorData> {
        let id = match query.instance_id {
            Some(id) => id,
            None => match self.selected.lock().await.clone() {
                Some(id) => id,
                None => return Ok(failure("pass instance_id or call client_select first")),
            },
        };
        Ok(match clients::status(&id).await {
            Ok(status) => success(status),
            Err(error) => failure(error),
        })
    }
}

#[tool_handler]
impl ServerHandler for Server {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::from_build_env())
    }
}
