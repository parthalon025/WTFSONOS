use tauri::{AppHandle, Runtime};
use wtfsonos_core::{
    Error, Result,
    types::{McpClient, McpClientChange, McpClientId},
};

pub async fn list_mcp_clients<R: Runtime>(_: &AppHandle<R>) -> Result<Vec<McpClient>> {
    Err(Error::NotImplemented("list_mcp_clients"))
}

pub async fn preview_mcp_client_change<R: Runtime>(
    _: &AppHandle<R>,
    _client: McpClientId,
    _connect: bool,
) -> Result<McpClientChange> {
    Err(Error::NotImplemented("preview_mcp_client_change"))
}

pub async fn apply_mcp_client_change<R: Runtime>(
    _: &AppHandle<R>,
    _client: McpClientId,
    _connect: bool,
    _fingerprint: String,
) -> Result<McpClient> {
    Err(Error::NotImplemented("apply_mcp_client_change"))
}
