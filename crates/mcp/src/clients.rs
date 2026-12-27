//! Adds WTFSONOS to the configuration of AI clients, and removes it. Only entries that start our own
//! program are ever changed.

use std::path::PathBuf;

use wtfsonos_core::{
    Error, Result,
    types::{McpClient, McpClientChange, McpClientId},
};

/// Where clients keep their configuration. Tests point this at temporary folders.
#[derive(Debug, Clone)]
pub struct UserFolders {
    /// `%USERPROFILE%`
    pub home: PathBuf,
    /// `%APPDATA%`
    pub roaming: PathBuf,
    /// `%LOCALAPPDATA%`
    pub local: PathBuf,
}

impl UserFolders {
    pub fn of_this_user() -> Result<Self> {
        let folder = |name: &str| {
            std::env::var_os(name)
                .map(PathBuf::from)
                .ok_or_else(|| Error::System(format!("{name} is not set")))
        };
        Ok(Self {
            home: folder("USERPROFILE")?,
            roaming: folder("APPDATA")?,
            local: folder("LOCALAPPDATA")?,
        })
    }
}

#[derive(Debug, Clone)]
pub struct Clients {
    #[expect(dead_code, reason = "used once lane mcp writes this module")]
    folders: UserFolders,
    /// The program an entry starts, with the argument `mcp`.
    #[expect(dead_code, reason = "used once lane mcp writes this module")]
    program: PathBuf,
}

impl Clients {
    pub fn new(folders: UserFolders, program: PathBuf) -> Self {
        Self { folders, program }
    }

    pub fn list(&self) -> Result<Vec<McpClient>> {
        Err(Error::NotImplemented("list_mcp_clients"))
    }

    /// Every file that would change, with its contents before and after. Writes nothing.
    pub fn preview(&self, _client: McpClientId, _connect: bool) -> Result<McpClientChange> {
        Err(Error::NotImplemented("preview_mcp_client_change"))
    }

    /// Makes the previewed change. Refuses when a file changed since `fingerprint` was made.
    pub fn apply(
        &self,
        _client: McpClientId,
        _connect: bool,
        _fingerprint: &str,
    ) -> Result<McpClient> {
        Err(Error::NotImplemented("apply_mcp_client_change"))
    }

    /// Removes WTFSONOS from every client, for uninstall.
    pub fn disconnect_all(&self) -> Result<()> {
        Err(Error::NotImplemented("disconnect_all"))
    }
}
