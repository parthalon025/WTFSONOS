use super::{RoomId, contract};

contract! {
    #[derive(Eq)]
    pub struct AppInfo {
        pub version: String,
        pub data_folder: String,
    }

    /// Payload of the `update-changed` event.
    #[derive(Eq, Default)]
    pub struct UpdateStatus {
        pub state: UpdateState,
        /// What went wrong with the last check or update, in plain words.
        pub problem: Option<String>,
    }

    #[derive(Eq, Default)]
    #[serde(tag = "kind")]
    pub enum UpdateState {
        /// Automatic updates are switched off.
        Off,
        /// No check has been answered yet.
        #[default]
        Unknown,
        /// There is no newer version.
        Current,
        /// It installs itself when the app is idle.
        Waiting { version: String },
        Installing { version: String },
        /// It is not installed by itself: this copy was not made by the installer, or the version
        /// already failed here.
        Available { version: String },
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
        /// Where a person gets the newest version by hand.
        NewestRelease,
        /// Where Claude adds servers that belong to an account.
        ClaudeConnectors,
    }

    /// Facts for troubleshooting. Stays on this PC.
    #[derive(Eq)]
    pub struct Diagnostics {
        pub checks: Vec<DiagnosticCheck>,
        /// The same facts as plain text, without addresses or ids, ready to copy.
        pub report: String,
        /// The newest lines of the log, oldest first. They can name rooms, so they are not in the
        /// report.
        pub log: Vec<String>,
        /// A saved file is damaged, and `repair_saved_data` can start it again.
        pub repairable: bool,
    }

    #[derive(Eq)]
    pub struct DiagnosticCheck {
        pub name: String,
        pub passed: bool,
        pub detail: String,
    }

    /// An AI client that can use MCP servers.
    #[derive(Eq)]
    pub struct McpClient {
        pub id: McpClientId,
        pub name: String,
        pub installed: bool,
        /// It uses the WTFSONOS server on this PC.
        pub connected: bool,
        /// It uses Sonos 27mcp, through its settings file.
        pub sonos_connected: bool,
        /// False when servers on the web are added in the client's own account instead of a file.
        pub sonos_by_file: bool,
    }

    /// A server that an AI client can be connected to.
    #[derive(Copy, Eq, Hash)]
    pub enum McpServer {
        /// This app, on this PC.
        Wtfsonos,
        /// The official Sonos server. It needs a Sonos sign-in, which the client keeps.
        Sonos,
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
        pub server: McpServer,
        pub connect: bool,
        pub files: Vec<FileChange>,
        /// Pass it to `apply_mcp_client_change`, which refuses if a file changed since the preview.
        pub fingerprint: String,
    }

    #[derive(Eq)]
    pub struct FileChange {
        pub path: String,
        /// True when the file does not exist yet.
        pub new_file: bool,
        /// Only what changes. The rest of the file can hold keys of other servers.
        pub entries: Vec<EntryChange>,
    }

    #[derive(Eq)]
    pub struct EntryChange {
        /// The list in the file, such as "mcpServers".
        pub place: String,
        /// False when it is removed.
        pub added: bool,
        /// The whole entry, as it is written in the file.
        pub text: String,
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
