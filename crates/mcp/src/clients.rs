//! Adds WTFSONOS or Sonos 27mcp to the configuration of AI clients, and removes them. Only entries
//! that start our own program, or that name the Sonos server, are ever changed.
//!
//! The files are edited in place, so their comments, order and layout stay. Before a file is
//! changed, a copy goes to the app's data folder. The copies can hold keys of other servers, so
//! uninstall deletes them whatever the user keeps.

use std::{
    fs, io,
    io::Write,
    path::{Path, PathBuf},
    thread,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use jsonc_parser::{
    ParseOptions,
    cst::{CstInputValue, CstObject, CstObjectProp, CstRootNode},
};
use wtfsonos_core::{
    APP_ID, Error, Result,
    types::{EntryChange, FileChange, McpClient, McpClientChange, McpClientId, McpServer},
};

/// The official Sonos server. This app only writes it down: it never calls it.
pub const SONOS_URL: &str = "https://mcp.ws.sonos.com/mcp";
/// Copies kept of each file.
const BACKUPS: usize = 5;

const ALL: [McpClientId; 4] =
    [McpClientId::ClaudeCode, McpClientId::ClaudeDesktop, McpClientId::Cursor, McpClientId::VsCode];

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
    folders: UserFolders,
    /// The program an entry starts, with the argument `mcp`.
    program: PathBuf,
}

/// A configuration file of a client.
struct Target {
    path: PathBuf,
    /// False for files that are only cleaned up, never connected.
    add: bool,
}

/// The change to one file. The whole text stays in here: it can hold keys of other servers.
struct Plan {
    path: PathBuf,
    before: Option<String>,
    after: String,
    entries: Vec<EntryChange>,
}

struct Found {
    installed: bool,
    targets: Vec<Target>,
}

impl Clients {
    pub fn new(folders: UserFolders, program: PathBuf) -> Self {
        Self { folders, program }
    }

    pub fn list(&self) -> Result<Vec<McpClient>> {
        Ok(ALL.iter().map(|&client| self.state(client)).collect())
    }

    /// Every file that would change, and the entries it gets or loses. Writes nothing.
    pub fn preview(
        &self,
        client: McpClientId,
        server: McpServer,
        connect: bool,
    ) -> Result<McpClientChange> {
        let plans = self.plans(client, server, connect)?;
        let fingerprint = fingerprint_of(client, server, connect, &plans);
        let files = plans
            .into_iter()
            .map(|plan| FileChange {
                path: plan.path.display().to_string(),
                new_file: plan.before.is_none(),
                entries: plan.entries,
            })
            .collect();
        Ok(McpClientChange { client, server, connect, files, fingerprint })
    }

    fn plans(&self, client: McpClientId, server: McpServer, connect: bool) -> Result<Vec<Plan>> {
        if server == McpServer::Sonos && !by_file(client) {
            let message = format!("{} adds this server in your account.", name(client));
            return Err(Error::InvalidInput(message));
        }
        let found = self.find(client);
        if connect && !found.installed {
            let message = format!("{} was not found on this PC.", name(client));
            return Err(Error::InvalidInput(message));
        }
        let mut plans = Vec::new();
        for target in &found.targets {
            plans.extend(self.plan(client, server, target, connect)?);
        }
        Ok(plans)
    }

    /// Makes the previewed change. Refuses when a file changed since `fingerprint` was made.
    pub fn apply(
        &self,
        client: McpClientId,
        server: McpServer,
        connect: bool,
        fingerprint: &str,
    ) -> Result<McpClient> {
        let plans = self.plans(client, server, connect)?;
        if fingerprint_of(client, server, connect, &plans) != fingerprint {
            let message = "The settings file changed since the preview. Preview it again.";
            return Err(Error::InvalidInput(message.to_owned()));
        }
        for plan in &plans {
            self.write(client, plan)?;
            if server == McpServer::Sonos {
                self.remember_sonos(&plan.path, connect).map_err(|e| failed(&plan.path, &e))?;
            }
        }
        Ok(self.state(client))
    }

    /// Removes what WTFSONOS added to every client, for uninstall: its own server, and Sonos 27mcp
    /// where this app wrote it. A file that fails does not stop the rest. The copies of the files go
    /// in any case: a file is replaced whole or not at all, so nobody needs them, and they can hold
    /// keys. Our marks stay until all is undone, for another try.
    pub fn disconnect_all(&self) -> Result<()> {
        let mut outcome = Ok(());
        for client in ALL {
            for target in self.find(client).targets {
                for server in [McpServer::Wtfsonos, McpServer::Sonos] {
                    if server == McpServer::Sonos && !self.sonos_mark(&target.path).is_file() {
                        continue;
                    }
                    let removed = match self.plan(client, server, &target, false) {
                        Ok(Some(plan)) => self.write(client, &plan),
                        Ok(None) => Ok(()),
                        Err(error) => Err(error),
                    };
                    outcome = outcome.and(removed);
                }
                outcome = outcome.and(self.delete_if_ours(&target.path));
            }
        }
        let copies = self.delete_copies(outcome.is_ok());
        outcome.and(copies.map_err(|e| failed(&self.backups(), &e)))
    }

    /// Deletes the copies of the settings files, and with `marks` everything else in their folder.
    fn delete_copies(&self, marks: bool) -> io::Result<()> {
        let folder = self.backups();
        let there = |result: io::Result<()>| match result {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        };
        if marks {
            return there(fs::remove_dir_all(folder));
        }
        let files = match fs::read_dir(folder) {
            Ok(files) => files,
            Err(e) => return there(Err(e)),
        };
        let mut outcome = Ok(());
        for file in files {
            let file = file?.path();
            if file.extension().is_some_and(|extension| extension == "bak") {
                outcome = outcome.and(there(fs::remove_file(file)));
            }
        }
        outcome
    }

    fn state(&self, client: McpClientId) -> McpClient {
        let found = self.find(client);
        // A file that cannot be read says nothing, and must not hide the other clients.
        let texts: Vec<_> =
            found.targets.iter().filter_map(|target| read(&target.path).ok().flatten()).collect();
        let uses = |server| texts.iter().any(|text| self.is_connected(client, server, text));
        let connected = uses(McpServer::Wtfsonos);
        McpClient {
            id: client,
            name: name(client).to_owned(),
            installed: found.installed || connected,
            connected,
            sonos_connected: uses(McpServer::Sonos),
            sonos_by_file: by_file(client),
        }
    }

    fn find(&self, client: McpClientId) -> Found {
        let UserFolders { home, roaming, local } = &self.folders;
        let add = |path: PathBuf| Target { path, add: true };
        match client {
            McpClientId::ClaudeCode => {
                let file = home.join(".claude.json");
                let installed = file.is_file() || home.join(".claude").is_dir();
                Found { installed, targets: vec![add(file)] }
            }
            McpClientId::ClaudeDesktop => self.claude_desktop(),
            McpClientId::Cursor => {
                let folder = home.join(".cursor");
                let installed = folder.is_dir() || roaming.join("Cursor").is_dir();
                let installed = installed || local.join("Programs").join("cursor").is_dir();
                Found { installed, targets: vec![add(folder.join("mcp.json"))] }
            }
            McpClientId::VsCode => {
                let mut targets = Vec::new();
                let mut installed = false;
                for edition in ["Code", "Code - Insiders"] {
                    let user = roaming.join(edition).join("User");
                    if !user.is_dir() {
                        continue;
                    }
                    installed = true;
                    targets.push(add(user.join("mcp.json")));
                    // A user may have added us to a profile by hand.
                    for profile in folders_in(&user.join("profiles")) {
                        targets.push(Target { path: profile.join("mcp.json"), add: false });
                    }
                }
                Found { installed, targets }
            }
        }
    }

    /// The installer and the Store package of Claude Desktop keep their files in different places,
    /// and one PC can have both. Every file that exists is changed.
    fn claude_desktop(&self) -> Found {
        const FILE: &str = "claude_desktop_config.json";
        const APPS: [&str; 2] = ["Claude", "Claude-3p"];
        let UserFolders { roaming, local, .. } = &self.folders;
        let packages: Vec<PathBuf> = folders_in(&local.join("Packages"))
            .into_iter()
            .filter(|folder| {
                folder.file_name().and_then(|n| n.to_str()).is_some_and(|n| {
                    n.starts_with("Claude_") || n.starts_with("AnthropicPBC.Claude")
                })
            })
            .map(|package| package.join("LocalCache").join("Roaming"))
            .collect();
        // Where the app keeps its settings, so where a first file belongs.
        let homes: Vec<PathBuf> = std::iter::once(roaming)
            .chain(&packages)
            .flat_map(|base| APPS.map(|app| base.join(app)))
            .collect();
        let existing: Vec<PathBuf> = homes
            .iter()
            .cloned()
            .chain(APPS.map(|app| local.join(app)))
            .map(|folder| folder.join(FILE))
            .filter(|file| file.is_file())
            .collect();

        let installed_without_settings = || {
            let started: Vec<_> = homes.iter().filter(|h| h.is_dir()).cloned().collect();
            if !started.is_empty() {
                started
            } else if let Some(package) = packages.first() {
                vec![package.join("Claude")]
            } else if local.join("AnthropicClaude").is_dir() {
                vec![roaming.join("Claude")]
            } else {
                Vec::new()
            }
        };
        let files = if existing.is_empty() {
            installed_without_settings().into_iter().map(|folder| folder.join(FILE)).collect()
        } else {
            existing
        };
        let targets: Vec<_> = files.into_iter().map(|path| Target { path, add: true }).collect();
        Found { installed: !targets.is_empty(), targets }
    }

    /// The change to one file, or `None` when it needs none.
    fn plan(
        &self,
        client: McpClientId,
        server: McpServer,
        target: &Target,
        connect: bool,
    ) -> Result<Option<Plan>> {
        if connect && !target.add {
            return Ok(None);
        }
        let before = read(&target.path)?;
        let mut entries = Vec::new();
        let after = match (&before, connect) {
            (text, true) => {
                let text = text.as_deref().unwrap_or_default();
                self.added(client, server, &target.path, text, &mut entries)?
            }
            (Some(text), false) => {
                self.removed(client, server, &target.path, text, &mut entries)?
            }
            (None, false) => return Ok(None),
        };
        let changes = before.as_deref() != Some(after.as_str());
        Ok(changes.then(|| Plan { path: target.path.clone(), before, after, entries }))
    }

    /// `text` with the server's entry in it.
    fn added(
        &self,
        client: McpClientId,
        server: McpServer,
        path: &Path,
        text: &str,
        entries: &mut Vec<EntryChange>,
    ) -> Result<String> {
        if self.is_connected(client, server, text) {
            return Ok(text.to_owned());
        }
        let (mark, document) = parse(path, text)?;
        let unexpected = || unreadable(path);
        let root = document.object_value_or_create().ok_or_else(unexpected)?;
        let servers = root.object_value_or_create(key(client)).ok_or_else(unexpected)?;
        let called = entry_name(server);
        if let Some(entry) = servers.get(called) {
            if !self.is_for(server, &entry) {
                return Err(Error::InvalidInput(format!(
                    "{} already has an entry called {called} for something else. Remove or rename \
                     it first.",
                    path.display()
                )));
            }
            entries.push(changed(key(client), false, &entry));
            entry.remove();
        }
        let entry = servers.append(called, self.entry(client, server));
        entries.push(changed(key(client), true, &entry));
        Ok(format!("{mark}{document}"))
    }

    /// `text` without any entry for the server.
    fn removed(
        &self,
        client: McpClientId,
        server: McpServer,
        path: &Path,
        text: &str,
        entries: &mut Vec<EntryChange>,
    ) -> Result<String> {
        // A file that never names the server is left alone, even a damaged one.
        let named = match server {
            McpServer::Wtfsonos => {
                self.program.file_name().and_then(|n| n.to_str()).unwrap_or_default()
            }
            McpServer::Sonos => SONOS_URL.trim_start_matches("https://"),
        };
        if !text.to_lowercase().contains(&named.to_lowercase()) {
            return Ok(text.to_owned());
        }
        let (mark, document) = parse(path, text)?;
        let Some(root) = document.object_value() else { return Ok(text.to_owned()) };
        if let Some(servers) = root.object_value(key(client))
            && self.remove_entries(server, &servers, key(client), entries)
            && servers.properties().is_empty()
            && let Some(property) = root.get(key(client))
        {
            property.remove();
        }
        // Claude Code also keeps servers that belong to one project.
        if client == McpClientId::ClaudeCode
            && server == McpServer::Wtfsonos
            && let Some(projects) = root.object_value("projects")
        {
            for project in projects.properties() {
                let servers = object_of(&project).and_then(|p| p.object_value(key(client)));
                if let Some(servers) = servers {
                    let whose = property_name(&project);
                    let place = format!("projects, {whose}, {}", key(client));
                    self.remove_entries(server, &servers, &place, entries);
                }
            }
        }
        Ok(if entries.is_empty() { text.to_owned() } else { format!("{mark}{document}") })
    }

    /// Returns whether there was one.
    fn remove_entries(
        &self,
        server: McpServer,
        servers: &CstObject,
        place: &str,
        entries: &mut Vec<EntryChange>,
    ) -> bool {
        let known = entries.len();
        for entry in servers.properties().into_iter().filter(|e| self.is_for(server, e)) {
            entries.push(changed(place, false, &entry));
            entry.remove();
        }
        entries.len() > known
    }

    fn is_for(&self, server: McpServer, entry: &CstObjectProp) -> bool {
        match server {
            McpServer::Wtfsonos => self.is_ours(entry),
            McpServer::Sonos => {
                let url = object_of(entry).and_then(|entry| text_of(&entry.get("url")?));
                url.is_some_and(|url| url.trim_end_matches('/').eq_ignore_ascii_case(SONOS_URL))
            }
        }
    }

    fn is_ours(&self, entry: &CstObjectProp) -> bool {
        let command = object_of(entry).and_then(|entry| text_of(&entry.get("command")?));
        let program = comparable(&self.program.to_string_lossy());
        command.is_some_and(|command| comparable(&command) == program)
    }

    /// True when some entry makes the client use the server.
    fn is_connected(&self, client: McpClientId, server: McpServer, text: &str) -> bool {
        let serves = |entry: &CstObjectProp| {
            if server == McpServer::Sonos {
                return true;
            }
            let args = object_of(entry).and_then(|e| e.array_value("args"));
            args.is_some_and(|args| {
                let args = args.elements();
                args.len() == 1
                    && args[0].as_string_lit().and_then(|a| a.decoded_value().ok()).as_deref()
                        == Some("mcp")
            })
        };
        CstRootNode::parse(without_mark(text).1, &ParseOptions::default())
            .ok()
            .and_then(|document| document.object_value()?.object_value(key(client)))
            .is_some_and(|servers| {
                servers.properties().iter().any(|e| self.is_for(server, e) && serves(e))
            })
    }

    fn entry(&self, client: McpClientId, server: McpServer) -> CstInputValue {
        use CstInputValue as V;
        let typed = matches!(client, McpClientId::ClaudeCode | McpClientId::VsCode);
        if server == McpServer::Sonos {
            let mut fields = vec![("url".to_owned(), V::String(SONOS_URL.to_owned()))];
            if typed {
                fields.insert(0, ("type".to_owned(), V::String("http".to_owned())));
            }
            return V::Object(fields);
        }
        let program = V::String(self.program.to_string_lossy().into_owned());
        let mut fields = vec![
            ("command".to_owned(), program),
            ("args".to_owned(), V::Array(vec![V::String("mcp".to_owned())])),
        ];
        if typed {
            fields.insert(0, ("type".to_owned(), V::String("stdio".to_owned())));
        }
        V::Object(fields)
    }

    /// Where copies are kept.
    fn backups(&self) -> PathBuf {
        self.folders.roaming.join(APP_ID).join("backups")
    }

    /// Marks a file that did not exist before we wrote it.
    fn created_mark(&self, path: &Path) -> PathBuf {
        self.mark(path, "created")
    }

    /// Marks a file to which this app added Sonos 27mcp. Uninstall leaves everybody else's entry.
    fn sonos_mark(&self, path: &Path) -> PathBuf {
        self.mark(path, "sonos")
    }

    fn mark(&self, path: &Path, what: &str) -> PathBuf {
        let path = comparable(&path.to_string_lossy());
        self.backups().join(format!("{:016x}.{what}", hash([path.as_bytes()])))
    }

    fn remember_sonos(&self, path: &Path, added: bool) -> io::Result<()> {
        let mark = self.sonos_mark(path);
        if added {
            fs::create_dir_all(self.backups())?;
            return fs::write(mark, path.to_string_lossy().as_bytes());
        }
        match fs::remove_file(mark) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
    }

    fn write(&self, client: McpClientId, change: &Plan) -> Result<()> {
        let path = change.path.as_path();
        match &change.before {
            Some(before) => self.back_up(client, path, before)?,
            None => {
                fs::create_dir_all(self.backups()).map_err(|e| failed(path, &e))?;
                fs::write(self.created_mark(path), path.to_string_lossy().as_bytes())
                    .map_err(|e| failed(path, &e))?;
            }
        }
        replace(path, &change.after).map_err(|e| failed(path, &e))
    }

    fn back_up(&self, client: McpClientId, path: &Path, contents: &str) -> Result<()> {
        let folder = self.backups();
        let whose = comparable(&path.to_string_lossy());
        let prefix = format!("{client:?}-{:016x}-", hash([whose.as_bytes()]));
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos();
        fs::create_dir_all(&folder)
            .and_then(|()| fs::write(folder.join(format!("{prefix}{now:020}.bak")), contents))
            .map_err(|e| failed(path, &e))?;
        let mut copies: Vec<_> = fs::read_dir(&folder)
            .map_err(|e| failed(path, &e))?
            .filter_map(|file| Some(file.ok()?.path()))
            .filter(|file| {
                file.file_name().is_some_and(|n| n.to_string_lossy().starts_with(&prefix))
            })
            .collect();
        copies.sort_unstable();
        for old in copies.iter().rev().skip(BACKUPS) {
            // Keeping one copy too many harms nothing.
            let _ = fs::remove_file(old);
        }
        Ok(())
    }

    /// A file we made that holds nothing any more goes with the program.
    fn delete_if_ours(&self, path: &Path) -> Result<()> {
        let mark = self.created_mark(path);
        if !mark.is_file() {
            return Ok(());
        }
        let empty = read(path)?.is_some_and(|text| {
            serde_json::from_str::<serde_json::Map<_, serde_json::Value>>(without_mark(&text).1)
                .is_ok_and(|object| object.is_empty())
        });
        if empty {
            fs::remove_file(path)
                .and_then(|()| fs::remove_file(mark))
                .map_err(|e| failed(path, &e))?;
        }
        Ok(())
    }
}

fn name(client: McpClientId) -> &'static str {
    match client {
        McpClientId::ClaudeCode => "Claude Code",
        McpClientId::ClaudeDesktop => "Claude Desktop",
        McpClientId::Cursor => "Cursor",
        McpClientId::VsCode => "VS Code",
    }
}

/// Whether the client reads servers on the web from its settings file.
fn by_file(client: McpClientId) -> bool {
    client != McpClientId::ClaudeDesktop
}

/// What our entry for a server is called.
fn entry_name(server: McpServer) -> &'static str {
    match server {
        McpServer::Wtfsonos => "wtfsonos",
        McpServer::Sonos => "sonos",
    }
}

fn changed(place: &str, added: bool, entry: &CstObjectProp) -> EntryChange {
    EntryChange { place: place.to_owned(), added, text: entry.to_string() }
}

fn property_name(property: &CstObjectProp) -> String {
    property.name().and_then(|name| name.decoded_value().ok()).unwrap_or_default()
}

/// The property that lists the servers.
fn key(client: McpClientId) -> &'static str {
    match client {
        McpClientId::VsCode => "servers",
        _ => "mcpServers",
    }
}

/// Windows reads both slashes and ignores case.
fn comparable(path: &str) -> String {
    path.trim_start_matches(r"\\?\").replace('/', r"\").to_lowercase()
}

fn folders_in(folder: &Path) -> Vec<PathBuf> {
    let entries = fs::read_dir(folder).into_iter().flatten();
    let mut found: Vec<_> =
        entries.filter_map(|e| Some(e.ok()?.path())).filter(|p| p.is_dir()).collect();
    found.sort_unstable();
    found
}

fn object_of(property: &CstObjectProp) -> Option<CstObject> {
    property.value()?.as_object()
}

fn text_of(property: &CstObjectProp) -> Option<String> {
    property.value()?.as_string_lit()?.decoded_value().ok()
}

/// Splits off the byte order mark that some Windows editors write.
fn without_mark(text: &str) -> (&str, &str) {
    text.split_at(if text.starts_with('\u{feff}') { '\u{feff}'.len_utf8() } else { 0 })
}

/// The document, and the mark to write before it.
fn parse<'a>(path: &Path, text: &'a str) -> Result<(&'a str, CstRootNode)> {
    let (mark, json) = without_mark(text);
    let document =
        CstRootNode::parse(json, &ParseOptions::default()).map_err(|_| unreadable(path))?;
    Ok((mark, document))
}

fn read(path: &Path) -> Result<Option<String>> {
    match fs::read_to_string(path) {
        Ok(text) => Ok(Some(text)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(failed(path, &e)),
    }
}

/// Writes a new file next to the old one, then swaps them, so the client never sees half a file.
fn replace(path: &Path, contents: &str) -> io::Result<()> {
    // A linked settings file stays linked: the file it points at is the one replaced.
    let target = fs::canonicalize(path).unwrap_or_else(|_| path.to_owned());
    if let Some(folder) = target.parent() {
        fs::create_dir_all(folder)?;
    }
    let mut temporary = target.clone().into_os_string();
    temporary.push(".wtfsonos-new");
    let swapped = fs::File::create(&temporary)
        .and_then(|mut file| file.write_all(contents.as_bytes()).and_then(|()| file.sync_all()))
        .and_then(|()| {
            let mut attempts = 0;
            loop {
                match fs::rename(&temporary, &target) {
                    // On Windows a virus scanner can hold the old file open for a moment.
                    Err(e) if e.kind() == io::ErrorKind::PermissionDenied && attempts < 20 => {
                        attempts += 1;
                        thread::sleep(Duration::from_millis(25));
                    }
                    result => return result,
                }
            }
        });
    if swapped.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    swapped
}

/// FNV-1a over several pieces, each ended so that they cannot run into each other.
fn hash<'a>(pieces: impl IntoIterator<Item = &'a [u8]>) -> u64 {
    pieces.into_iter().fold(0xcbf2_9ce4_8422_2325, |hash, piece| {
        piece
            .iter()
            .chain(&[0xff])
            .fold(hash, |hash, &byte| (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3))
    })
}

fn fingerprint_of(client: McpClientId, server: McpServer, connect: bool, plans: &[Plan]) -> String {
    let head = format!("{client:?} {server:?} {connect}");
    let paths: Vec<_> = plans.iter().map(|plan| plan.path.to_string_lossy()).collect();
    let pieces = plans.iter().zip(&paths).flat_map(|(plan, path)| {
        let before = plan.before.as_deref();
        let existed: &[u8] = if before.is_some() { b"1" } else { b"0" };
        [path.as_bytes(), existed, before.unwrap_or_default().as_bytes(), plan.after.as_bytes()]
    });
    format!("{:016x}", hash(std::iter::once(head.as_bytes()).chain(pieces)))
}

fn unreadable(path: &Path) -> Error {
    Error::InvalidInput(format!(
        "{} is not written in a way WTFSONOS understands, so it was left alone.",
        path.display()
    ))
}

fn failed(path: &Path, error: &io::Error) -> Error {
    Error::System(format!("{}: {error}", path.display()).trim_end_matches('.').to_owned())
}
