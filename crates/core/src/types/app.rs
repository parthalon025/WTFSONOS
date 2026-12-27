use super::{RoomId, contract};

contract! {
    #[derive(Eq)]
    pub struct AppInfo {
        pub version: String,
        pub data_folder: String,
    }

    #[derive(Copy, Eq)]
    pub enum AppWindow {
        Flyout,
        Main,
        Mini,
    }

    /// Pages WTFSONOS may open in the browser. No other address can be opened.
    #[derive(Copy, Eq)]
    pub enum ExternalPage {
        /// How to switch UPnP back on.
        ConnectionSecurityHelp,
        /// Where a library share is added.
        SonosWebApp,
        ProjectPage,
        ReportProblem,
    }

    /// Facts for troubleshooting. Stays on this PC.
    #[derive(Eq)]
    pub struct Diagnostics {
        pub checks: Vec<DiagnosticCheck>,
        /// The same facts as plain text, without addresses or ids, ready to copy.
        pub report: String,
    }

    #[derive(Eq)]
    pub struct DiagnosticCheck {
        pub name: String,
        pub passed: bool,
        pub detail: String,
    }

    /// An AI client that can use the WTFSONOS MCP server.
    #[derive(Eq)]
    pub struct McpClient {
        pub id: McpClientId,
        pub name: String,
        pub installed: bool,
        pub connected: bool,
    }

    #[derive(Copy, Eq, Hash)]
    pub enum McpClientId {
        ClaudeCode,
        ClaudeDesktop,
        Cursor,
        VsCode,
    }

    /// Exactly what connecting or disconnecting a client would change.
    #[derive(Eq)]
    pub struct McpClientChange {
        pub client: McpClientId,
        pub connect: bool,
        pub files: Vec<FileChange>,
        /// Pass it to `apply_mcp_client_change`, which refuses if a file changed since the preview.
        pub fingerprint: String,
    }

    #[derive(Eq)]
    pub struct FileChange {
        pub path: String,
        /// Null when the file does not exist yet.
        pub before: Option<String>,
        pub after: String,
    }

    /// Payload of the `content-changed` event: a list to load again.
    #[derive(Eq)]
    pub struct ContentChange {
        pub area: ContentArea,
        /// Set for `queue`: any room of the group.
        pub room: Option<RoomId>,
    }

    #[derive(Copy, Eq)]
    pub enum ContentArea {
        Queue,
        Playlists,
        Favorites,
        Radio,
        Library,
        Alarms,
        Presets,
        History,
    }

    /// Payload of the `navigate` event: a page the tray menu asked for.
    #[derive(Copy, Eq)]
    pub enum AppPage {
        Rooms,
        Music,
        Alarms,
        Settings,
    }
}
