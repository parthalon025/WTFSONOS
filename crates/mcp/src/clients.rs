//! Adds WTFSONOS to the configuration of AI clients, and removes it. Only entries that start our own
//! program are ever changed.
//!
//! The files are edited in place, so their comments, order and layout stay. Before a file is
//! changed, a copy goes to the app's data folder, which uninstall removes.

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
    types::{FileChange, McpClient, McpClientChange, McpClientId},
};

/// What our entry is called.
const ENTRY: &str = "wtfsonos";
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

    /// Every file that would change, with its contents before and after. Writes nothing.
    pub fn preview(&self, client: McpClientId, connect: bool) -> Result<McpClientChange> {
        let found = self.find(client);
        if connect && !found.installed {
            let message = format!("{} was not found on this PC.", name(client));
            return Err(Error::InvalidInput(message));
        }
        let mut files = Vec::new();
        for target in &found.targets {
            files.extend(self.plan(client, target, connect)?);
        }
        let fingerprint = fingerprint_of(client, connect, &files);
        Ok(McpClientChange { client, connect, files, fingerprint })
    }

    /// Makes the previewed change. Refuses when a file changed since `fingerprint` was made.
    pub fn apply(
        &self,
        client: McpClientId,
        connect: bool,
        fingerprint: &str,
    ) -> Result<McpClient> {
        let change = self.preview(client, connect)?;
        if change.fingerprint != fingerprint {
            let message = "The settings file changed since the preview. Preview it again.";
            return Err(Error::InvalidInput(message.to_owned()));
        }
        for file in &change.files {
            self.write(client, file)?;
        }
        Ok(self.state(client))
    }

    /// Removes WTFSONOS from every client, for uninstall. A file that fails does not stop the rest.
    pub fn disconnect_all(&self) -> Result<()> {
        let mut outcome = Ok(());
        for client in ALL {
            for target in self.find(client).targets {
                let removed = match self.plan(client, &target, false) {
                    Ok(Some(file)) => self.write(client, &file),
                    Ok(None) => Ok(()),
                    Err(error) => Err(error),
                };
                outcome = outcome.and(removed).and(self.delete_if_ours(&target.path));
            }
        }
        outcome
    }

    fn state(&self, client: McpClientId) -> McpClient {
        let found = self.find(client);
        // A file that cannot be read says nothing, and must not hide the other clients.
        let connected = found.targets.iter().any(|target| {
            read(&target.path).ok().flatten().is_some_and(|text| self.is_connected(client, &text))
        });
        McpClient {
            id: client,
            name: name(client).to_owned(),
            installed: found.installed || connected,
            connected,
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
        target: &Target,
        connect: bool,
    ) -> Result<Option<FileChange>> {
        if connect && !target.add {
            return Ok(None);
        }
        let before = read(&target.path)?;
        let after = match (&before, connect) {
            (text, true) => {
                self.added(client, &target.path, text.as_deref().unwrap_or_default())?
            }
            (Some(text), false) => self.removed(client, &target.path, text)?,
            (None, false) => return Ok(None),
        };
        Ok((before.as_deref() != Some(after.as_str())).then(|| FileChange {
            path: target.path.display().to_string(),
            before,
            after,
        }))
    }

    /// `text` with our entry in it.
    fn added(&self, client: McpClientId, path: &Path, text: &str) -> Result<String> {
        if self.is_connected(client, text) {
            return Ok(text.to_owned());
        }
        let (mark, document) = parse(path, text)?;
        let unexpected = || unreadable(path);
        let root = document.object_value_or_create().ok_or_else(unexpected)?;
        let servers = root.object_value_or_create(key(client)).ok_or_else(unexpected)?;
        if let Some(entry) = servers.get(ENTRY) {
            if !self.is_ours(&entry) {
                return Err(Error::InvalidInput(format!(
                    "{} already has an entry called {ENTRY} that starts another program. Remove or \
                     rename it first.",
                    path.display()
                )));
            }
            entry.remove();
        }
        servers.append(ENTRY, self.entry(client));
        Ok(format!("{mark}{document}"))
    }

    /// `text` without any entry that starts our program.
    fn removed(&self, client: McpClientId, path: &Path, text: &str) -> Result<String> {
        // A file that never names our program is left alone, even a damaged one.
        let file = self.program.file_name().and_then(|n| n.to_str()).unwrap_or_default();
        if !text.to_lowercase().contains(&file.to_lowercase()) {
            return Ok(text.to_owned());
        }
        let (mark, document) = parse(path, text)?;
        let Some(root) = document.object_value() else { return Ok(text.to_owned()) };
        let mut removed = false;
        if let Some(servers) = root.object_value(key(client))
            && self.remove_ours(&servers)
        {
            removed = true;
            if servers.properties().is_empty()
                && let Some(property) = root.get(key(client))
            {
                property.remove();
            }
        }
        // Claude Code also keeps servers that belong to one project.
        if client == McpClientId::ClaudeCode
            && let Some(projects) = root.object_value("projects")
        {
            for project in projects.properties() {
                let servers = object_of(&project).and_then(|p| p.object_value(key(client)));
                if let Some(servers) = servers {
                    removed |= self.remove_ours(&servers);
                }
            }
        }
        Ok(if removed { format!("{mark}{document}") } else { text.to_owned() })
    }

    fn remove_ours(&self, servers: &CstObject) -> bool {
        let ours: Vec<_> =
            servers.properties().into_iter().filter(|entry| self.is_ours(entry)).collect();
        let any = !ours.is_empty();
        ours.into_iter().for_each(CstObjectProp::remove);
        any
    }

    fn is_ours(&self, entry: &CstObjectProp) -> bool {
        let command = object_of(entry).and_then(|entry| text_of(&entry.get("command")?));
        let program = comparable(&self.program.to_string_lossy());
        command.is_some_and(|command| comparable(&command) == program)
    }

    /// True when some entry starts our program as an MCP server.
    fn is_connected(&self, client: McpClientId, text: &str) -> bool {
        let serves = |entry: &CstObjectProp| {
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
                servers.properties().iter().any(|e| self.is_ours(e) && serves(e))
            })
    }

    fn entry(&self, client: McpClientId) -> CstInputValue {
        use CstInputValue as V;
        let program = V::String(self.program.to_string_lossy().into_owned());
        let mut fields = vec![
            ("command".to_owned(), program),
            ("args".to_owned(), V::Array(vec![V::String("mcp".to_owned())])),
        ];
        if matches!(client, McpClientId::ClaudeCode | McpClientId::VsCode) {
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
        let path = comparable(&path.to_string_lossy());
        self.backups().join(format!("{:016x}.created", hash([path.as_bytes()])))
    }

    fn write(&self, client: McpClientId, change: &FileChange) -> Result<()> {
        let path = Path::new(&change.path);
        match &change.before {
            Some(before) => self.back_up(client, path, before)?,
            None => {
                fs::create_dir_all(self.backups()).map_err(|e| failed(path, &e))?;
                fs::write(self.created_mark(path), &change.path).map_err(|e| failed(path, &e))?;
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

fn fingerprint_of(client: McpClientId, connect: bool, files: &[FileChange]) -> String {
    let head = format!("{client:?} {connect}");
    let pieces = files.iter().flat_map(|file| {
        let before = file.before.as_deref();
        let existed: &[u8] = if before.is_some() { b"1" } else { b"0" };
        [
            file.path.as_bytes(),
            existed,
            before.unwrap_or_default().as_bytes(),
            file.after.as_bytes(),
        ]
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
