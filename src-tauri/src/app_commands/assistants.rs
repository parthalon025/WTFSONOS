use tauri::{AppHandle, Manager, Runtime, async_runtime};
use wtfsonos_core::{
    Error, Result,
    types::{McpClient, McpClientChange, McpClientId, McpServer},
};
use wtfsonos_mcp::clients::Clients;

use crate::AppState;

pub async fn list_mcp_clients<R: Runtime>(app: &AppHandle<R>) -> Result<Vec<McpClient>> {
    with_clients(app, |clients| clients.list()).await
}

pub async fn preview_mcp_client_change<R: Runtime>(
    app: &AppHandle<R>,
    client: McpClientId,
    server: McpServer,
    connect: bool,
) -> Result<McpClientChange> {
    with_clients(app, move |clients| clients.preview(client, server, connect)).await
}

pub async fn apply_mcp_client_change<R: Runtime>(
    app: &AppHandle<R>,
    client: McpClientId,
    server: McpServer,
    connect: bool,
    fingerprint: String,
) -> Result<McpClient> {
    with_clients(app, move |clients| clients.apply(client, server, connect, &fingerprint)).await
}

/// Reads and writes files, so it runs where waiting is allowed.
async fn with_clients<R: Runtime, T: Send + 'static>(
    app: &AppHandle<R>,
    work: impl FnOnce(&Clients) -> Result<T> + Send + 'static,
) -> Result<T> {
    let clients = app.state::<AppState>().clients.clone();
    let done = async_runtime::spawn_blocking(move || work(&clients)).await;
    done.map_err(|e| Error::System(e.to_string()))?
}
