//! Connecting AI clients to the MCP server and removing it again, on temporary folders.

#![allow(clippy::unwrap_used)]

use std::{
    fs,
    path::{Path, PathBuf},
};

use serde_json::{Value, json};
use wtfsonos_core::{
    APP_ID,
    types::{McpClientId, McpServer},
};
use wtfsonos_mcp::clients::{Clients, SONOS_URL, UserFolders};

/// A path of the system the tests run on: the app ships for Windows, and CI also tests on Linux.
const PROGRAM: &str = if cfg!(windows) {
    r"C:\Program Files\WTFSONOS\wtfsonos.exe"
} else {
    "/opt/WTFSONOS/wtfsonos.exe"
};

const LOCAL: McpServer = McpServer::Wtfsonos;
const SONOS: McpServer = McpServer::Sonos;

const CLAUDE_CODE: McpClientId = McpClientId::ClaudeCode;
const DESKTOP: McpClientId = McpClientId::ClaudeDesktop;
const CURSOR: McpClientId = McpClientId::Cursor;
const VS_CODE: McpClientId = McpClientId::VsCode;

struct Pc {
    folder: tempfile::TempDir,
    clients: Clients,
}

fn pc() -> Pc {
    let folder = tempfile::tempdir().unwrap();
    let of = |name: &str| folder.path().join(name);
    let folders = UserFolders { home: of("home"), roaming: of("roaming"), local: of("local") };
    let clients = Clients::new(folders, PathBuf::from(PROGRAM));
    Pc { folder, clients }
}

impl Pc {
    fn path(&self, relative: &str) -> PathBuf {
        relative.split('/').fold(self.folder.path().to_owned(), |path, part| path.join(part))
    }

    fn write(&self, relative: &str, text: &str) {
        let path = self.path(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn folder(&self, relative: &str) {
        fs::create_dir_all(self.path(relative)).unwrap();
    }

    fn read(&self, relative: &str) -> String {
        fs::read_to_string(self.path(relative)).unwrap()
    }

    fn json(&self, relative: &str) -> Value {
        serde_json::from_str(self.read(relative).trim_start_matches('\u{feff}')).unwrap()
    }

    fn connect(&self, client: McpClientId) {
        self.change(client, true);
    }

    fn change(&self, client: McpClientId, connect: bool) {
        let preview = self.clients.preview(client, LOCAL, connect).unwrap();
        let state = self.clients.apply(client, LOCAL, connect, &preview.fingerprint).unwrap();
        assert_eq!(state.connected, connect, "{client:?}");
    }

    fn connected(&self, client: McpClientId) -> bool {
        self.clients.list().unwrap().iter().any(|c| c.id == client && c.connected)
    }

    fn backups(&self) -> Vec<String> {
        let folder = self.path("roaming").join(APP_ID).join("backups");
        let mut copies: Vec<_> = fs::read_dir(folder)
            .into_iter()
            .flatten()
            .map(|file| file.unwrap().path())
            .filter(|path| path.extension().is_some_and(|e| e == "bak"))
            .collect();
        copies.sort();
        copies.into_iter().map(|path| fs::read_to_string(path).unwrap()).collect()
    }

    /// Every file under the folder, for "nothing else was written".
    fn files(&self) -> Vec<PathBuf> {
        fn walk(folder: &Path, found: &mut Vec<PathBuf>) {
            for entry in fs::read_dir(folder).into_iter().flatten() {
                let path = entry.unwrap().path();
                if path.is_dir() { walk(&path, found) } else { found.push(path) }
            }
        }
        let mut found = Vec::new();
        walk(self.folder.path(), &mut found);
        found.sort();
        found
    }
}

fn ours() -> Value {
    json!({"command": PROGRAM, "args": ["mcp"]})
}

fn ours_stdio() -> Value {
    json!({"type": "stdio", "command": PROGRAM, "args": ["mcp"]})
}

const CONFIGS: [(McpClientId, &str, &str, &str); 4] = [
    (CLAUDE_CODE, "home/.claude", "home/.claude.json", "mcpServers"),
    (DESKTOP, "roaming/Claude", "roaming/Claude/claude_desktop_config.json", "mcpServers"),
    (CURSOR, "home/.cursor", "home/.cursor/mcp.json", "mcpServers"),
    (VS_CODE, "roaming/Code/User", "roaming/Code/User/mcp.json", "servers"),
];

#[test]
fn nothing_installed_means_nothing_written() {
    let pc = pc();
    for client in pc.clients.list().unwrap() {
        assert!(!client.installed && !client.connected, "{client:?}");
        let error = pc.clients.preview(client.id, LOCAL, true).unwrap_err();
        assert!(error.to_string().contains("was not found"), "{error}");
        assert!(pc.clients.preview(client.id, LOCAL, false).unwrap().files.is_empty());
    }
    pc.clients.disconnect_all().unwrap();
    assert!(pc.files().is_empty());
}

#[test]
fn every_client_connects_after_a_preview_and_disconnects() {
    for (client, folder, file, servers) in CONFIGS {
        let pc = pc();
        pc.folder(folder);
        let listed = pc.clients.list().unwrap().into_iter().find(|c| c.id == client).unwrap();
        assert!(listed.installed && !listed.connected, "{client:?}");

        let preview = pc.clients.preview(client, LOCAL, true).unwrap();
        assert!(pc.files().is_empty(), "a preview writes nothing");
        assert_eq!(preview.files.len(), 1, "{client:?}");
        assert!(preview.files[0].new_file);
        let [entry] = &preview.files[0].entries[..] else { panic!("{preview:?}") };
        assert_eq!((entry.place.as_str(), entry.added), (servers, true));
        assert_eq!(Path::new(&preview.files[0].path), pc.path(file));

        pc.clients.apply(client, LOCAL, true, &preview.fingerprint).unwrap();
        assert!(pc.read(file).contains(&entry.text), "{}", entry.text);
        let expected = if matches!(client, CLAUDE_CODE | VS_CODE) { ours_stdio() } else { ours() };
        assert_eq!(pc.json(file), json!({servers: {"wtfsonos": expected}}), "{client:?}");
        assert!(pc.connected(client));
        assert!(
            pc.clients.preview(client, LOCAL, true).unwrap().files.is_empty(),
            "already connected"
        );

        pc.change(client, false);
        assert_eq!(pc.json(file), json!({}), "{client:?}");
        assert!(pc.files().iter().all(|f| !f.to_string_lossy().ends_with(".wtfsonos-new")));

        // Uninstall takes away the file that only we made.
        pc.clients.disconnect_all().unwrap();
        assert!(!pc.path(file).exists(), "{client:?}");
    }
}

#[test]
fn what_the_user_wrote_comes_back_byte_for_byte() {
    let jsonc = "// My servers\n{\n  \"servers\": {\n    // keep me\n    \"other\": {\n      \
                 \"command\": \"npx\",\n      \"args\": [\"-y\", \"thing\"]\n    },\n  },\n  \
                 \"inputs\": []\n}\n";
    let code = "{\n  \"numStartups\": 7,\n  \"mcpServers\": {\n    \"other\": {\n      \
                \"type\": \"http\",\n      \"url\": \"https://example.com\"\n    }\n  },\n  \
                \"zeta\": 1,\n  \"alpha\": 12345678901234567890\n}";
    let windows = "\u{feff}{\r\n  \"globalShortcut\": \"\",\r\n  \"mcpServers\": {\r\n    \
                   \"a\": {\r\n      \"command\": \"a\"\r\n    }\r\n  }\r\n}\r\n";
    let no_servers = "{\n  \"preferences\": {\n    \"theme\": \"dark\"\n  }\n}\n";
    for (client, _, file, _) in CONFIGS {
        let original = match client {
            VS_CODE => jsonc,
            CLAUDE_CODE => code,
            DESKTOP => windows,
            CURSOR => no_servers,
        };
        let pc = pc();
        pc.write(file, original);
        pc.connect(client);
        let connected = pc.read(file);
        assert!(connected.contains("wtfsonos.exe"), "{connected}");
        for line in original.lines().filter(|l| l.contains("keep me") || l.contains("command")) {
            assert!(connected.contains(line.trim()), "{connected}");
        }
        assert_eq!(connected.starts_with('\u{feff}'), original.starts_with('\u{feff}'));
        assert_eq!(pc.backups(), [original], "the file is copied before it is changed");

        pc.change(client, false);
        assert_eq!(pc.read(file), original, "{client:?}");
    }
}

#[test]
fn only_entries_that_run_our_program_are_removed() {
    let pc = pc();
    let elsewhere = r"D:\Tools\wtfsonos.exe";
    let shouting = PROGRAM.to_uppercase().replace('\\', "/");
    let others = json!({
        "wtfsonos": {"command": elsewhere, "args": ["mcp"]},
        "wrapped": {"command": "cmd", "args": ["/c", PROGRAM, "mcp"]},
        "web": {"url": "https://example.com"},
    });
    let mut servers = others.clone();
    servers["mine"] = ours();
    servers["also mine"] = json!({"command": shouting});
    let file = json!({
        "mcpServers": servers,
        "projects": {
            "C:/work": {"mcpServers": {"wtfsonos": ours(), "web": {"url": "https://example.com"}}},
            "C:/other": {"mcpServers": {}},
        },
    });
    pc.write("home/.claude.json", &serde_json::to_string_pretty(&file).unwrap());
    pc.clients.disconnect_all().unwrap();
    let after = pc.json("home/.claude.json");
    assert_eq!(after["mcpServers"], others);
    let projects = &after["projects"];
    assert_eq!(projects["C:/work"]["mcpServers"], json!({"web": {"url": "https://example.com"}}));
    assert_eq!(projects["C:/other"], json!({"mcpServers": {}}));
}

#[test]
fn a_taken_name_is_not_overwritten() {
    let pc = pc();
    let taken = r#"{"mcpServers":{"wtfsonos":{"command":"D:/Tools/wtfsonos.exe"}}}"#;
    pc.write("home/.cursor/mcp.json", taken);
    let error = pc.clients.preview(CURSOR, LOCAL, true).unwrap_err().to_string();
    assert!(error.contains("already has an entry called wtfsonos for something else"), "{error}");
    assert_eq!(pc.read("home/.cursor/mcp.json"), taken);
    assert!(!pc.connected(CURSOR));

    // Our own entry with other arguments is put right.
    let old = json!({"mcpServers": {"wtfsonos": {"command": PROGRAM}}});
    pc.write("home/.cursor/mcp.json", &old.to_string());
    assert!(!pc.connected(CURSOR));
    pc.connect(CURSOR);
    assert_eq!(pc.json("home/.cursor/mcp.json"), json!({"mcpServers": {"wtfsonos": ours()}}));
}

#[test]
fn a_file_that_changed_since_the_preview_is_left_alone() {
    let pc = pc();
    pc.write("home/.cursor/mcp.json", "{}");
    let preview = pc.clients.preview(CURSOR, LOCAL, true).unwrap();
    pc.write("home/.cursor/mcp.json", r#"{"added":"meanwhile"}"#);
    let error =
        pc.clients.apply(CURSOR, LOCAL, true, &preview.fingerprint).unwrap_err().to_string();
    assert!(error.contains("changed since the preview"), "{error}");
    assert_eq!(pc.read("home/.cursor/mcp.json"), r#"{"added":"meanwhile"}"#);
    assert!(pc.backups().is_empty());
    // Nor does a preview of one change allow the other.
    let connect = pc.clients.preview(CURSOR, LOCAL, true).unwrap();
    assert!(pc.clients.apply(CURSOR, LOCAL, false, &connect.fingerprint).is_err());
}

#[test]
fn a_damaged_file_is_never_written() {
    let pc = pc();
    let damaged = r#"{"mcpServers": {"#;
    pc.write("home/.cursor/mcp.json", damaged);
    assert!(pc.clients.preview(CURSOR, LOCAL, true).is_err());
    assert_eq!(pc.clients.list().unwrap().len(), 4);
    // It does not name our program, so uninstall has nothing to do there.
    pc.clients.disconnect_all().unwrap();

    let naming_us = r#"{"mcpServers": {"wtfsonos": {"command": "wtfsonos.exe""#;
    pc.write("home/.cursor/mcp.json", naming_us);
    pc.folder("roaming/Code/User");
    pc.connect(VS_CODE);
    assert!(pc.clients.disconnect_all().is_err(), "uninstall reports what it could not clean");
    assert_eq!(pc.read("home/.cursor/mcp.json"), naming_us);
    assert!(!pc.path("roaming/Code/User/mcp.json").exists(), "the others are still cleaned");

    for root in ["[]", r#"{"mcpServers": []}"#] {
        pc.write("home/.cursor/mcp.json", root);
        assert!(pc.clients.preview(CURSOR, LOCAL, true).is_err(), "{root}");
    }
}

#[test]
fn every_claude_desktop_settings_file_is_changed() {
    let classic = "roaming/Claude/claude_desktop_config.json";
    let store =
        "local/Packages/Claude_abc123/LocalCache/Roaming/Claude-3p/claude_desktop_config.json";
    let pc = pc();
    pc.write(classic, "{}");
    pc.write(store, "{}");
    pc.folder("roaming/Claude-3p");
    let preview = pc.clients.preview(DESKTOP, LOCAL, true).unwrap();
    assert_eq!(preview.files.len(), 2, "only the files that exist");
    pc.connect(DESKTOP);
    for file in [classic, store] {
        assert_eq!(pc.json(file)["mcpServers"]["wtfsonos"], ours());
    }
    pc.change(DESKTOP, false);
    pc.clients.disconnect_all().unwrap();
    assert_eq!((pc.read(classic), pc.read(store)), ("{}".to_owned(), "{}".to_owned()));
}

#[test]
fn a_claude_desktop_without_settings_gets_a_file_where_it_looks() {
    let store = "local/Packages/Claude_abc123/LocalCache/Roaming/Claude/claude_desktop_config.json";
    let packaged = pc();
    packaged.folder("local/Packages/Claude_abc123");
    packaged.folder("local/Packages/SomethingElse_abc");
    packaged.connect(DESKTOP);
    assert!(packaged.path(store).is_file());

    let installed = pc();
    installed.folder("local/AnthropicClaude");
    installed.connect(DESKTOP);
    assert!(installed.path("roaming/Claude/claude_desktop_config.json").is_file());
}

#[test]
fn vs_code_profiles_are_cleaned_but_not_added_to() {
    let pc = pc();
    let profile = "roaming/Code/User/profiles/one/mcp.json";
    let insiders = "roaming/Code - Insiders/User/mcp.json";
    pc.folder("roaming/Code/User");
    pc.folder("roaming/Code - Insiders/User");
    pc.write(profile, &json!({"servers": {"mine": ours(), "x": {"url": "y"}}}).to_string());
    assert!(pc.connected(VS_CODE));

    let preview = pc.clients.preview(VS_CODE, LOCAL, true).unwrap();
    assert_eq!(preview.files.len(), 2);
    pc.connect(VS_CODE);
    assert!(pc.path(insiders).is_file());
    pc.change(VS_CODE, false);
    assert_eq!(pc.json(profile), json!({"servers": {"x": {"url": "y"}}}));
}

#[test]
fn only_the_last_copies_are_kept() {
    let pc = pc();
    pc.write("home/.cursor/mcp.json", "{}");
    for _ in 0..4 {
        pc.connect(CURSOR);
        pc.change(CURSOR, false);
    }
    assert_eq!(pc.backups().len(), 5);
}

#[test]
fn a_preview_shows_no_key_of_another_server() {
    let pc = pc();
    let mut servers = json!({"other": {"command": "npx", "env": {"API_KEY": "hush"}}});
    pc.write("home/.claude.json", &json!({"mcpServers": servers, "token": "hush"}).to_string());
    let shown = format!("{:?}", pc.clients.preview(CLAUDE_CODE, LOCAL, true).unwrap());
    assert!(shown.contains("wtfsonos.exe") && !shown.contains("hush"), "{shown}");

    servers["wtfsonos"] = ours_stdio();
    let projects = json!({"C:/work": {"mcpServers": {"mine": ours_stdio()}, "token": "hush"}});
    let file = json!({"mcpServers": servers, "projects": projects, "token": "hush"});
    pc.write("home/.claude.json", &serde_json::to_string_pretty(&file).unwrap());
    let preview = pc.clients.preview(CLAUDE_CODE, LOCAL, false).unwrap();
    let entries = &preview.files[0].entries;
    let places: Vec<_> = entries.iter().map(|e| (e.place.as_str(), e.added)).collect();
    assert_eq!(places, [("mcpServers", false), ("projects, C:/work, mcpServers", false)]);
    assert!(!format!("{preview:?}").contains("hush"));
}

#[test]
fn uninstalling_deletes_the_copies_of_the_settings_files() {
    let pc = pc();
    pc.write("home/.cursor/mcp.json", r#"{"mcpServers":{"a":{"env":{"KEY":"hush"}}}}"#);
    pc.connect(CURSOR);
    assert_eq!(pc.backups().len(), 1);
    pc.clients.disconnect_all().unwrap();
    assert!(!pc.path("roaming").join(APP_ID).join("backups").exists());

    // Also when one file could not be read. What this app wrote is still known, for another try.
    let sonos = pc.clients.preview(CURSOR, SONOS, true).unwrap();
    pc.clients.apply(CURSOR, SONOS, true, &sonos.fingerprint).unwrap();
    pc.write("roaming/Code/User/mcp.json", r#"{"servers":{"b":{"env":{"KEY":"hush"}}}}"#);
    pc.connect(VS_CODE);
    pc.write("home/.claude.json", "{\"wtfsonos.exe\"");
    let folder = pc.path("roaming").join(APP_ID).join("backups");
    let copies = || {
        let files = std::fs::read_dir(&folder).unwrap().map(|file| file.unwrap().path());
        files.filter(|file| file.extension().is_some_and(|e| e == "bak")).count()
    };
    assert!(copies() >= 2);
    assert!(pc.clients.disconnect_all().is_err());
    assert_eq!(copies(), 0);
    assert_eq!(
        pc.json("home/.cursor/mcp.json"),
        json!({"mcpServers": {"a": {"env": {"KEY": "hush"}}}})
    );

    pc.write("home/.claude.json", "{}");
    pc.clients.disconnect_all().unwrap();
    assert!(!folder.exists());
}

#[test]
fn the_sonos_server_is_added_and_removed_on_its_own() {
    for (client, folder, file, servers) in CONFIGS.into_iter().filter(|c| c.0 != DESKTOP) {
        let pc = pc();
        pc.folder(folder);
        pc.connect(client);
        let change = |connect| {
            let preview = pc.clients.preview(client, SONOS, connect).unwrap();
            pc.clients.apply(client, SONOS, connect, &preview.fingerprint).unwrap()
        };
        let state = change(true);
        assert!(state.connected && state.sonos_connected && state.sonos_by_file);
        let entry = &pc.json(file)[servers]["sonos"];
        assert_eq!(entry["url"], SONOS_URL);
        assert_eq!(entry.get("type").is_some(), client != CURSOR, "{client:?}");

        // Either one goes alone.
        pc.change(client, false);
        assert!(pc.json(file)[servers].get("wtfsonos").is_none());
        assert_eq!(pc.json(file)[servers]["sonos"]["url"], SONOS_URL);
        assert!(!change(false).sonos_connected);
        assert_eq!(pc.json(file), json!({}));

        change(true);
        pc.clients.disconnect_all().unwrap();
        assert!(!pc.path(file).exists(), "{client:?}: this app added it");
    }
}

#[test]
fn a_sonos_server_the_user_added_survives_an_uninstall() {
    let pc = pc();
    let mine = json!({"mcpServers": {"speakers": {"url": format!("{SONOS_URL}/")}}});
    pc.write("home/.cursor/mcp.json", &mine.to_string());
    let listed = pc.clients.list().unwrap().into_iter().find(|c| c.id == CURSOR).unwrap();
    assert!(listed.sonos_connected && !listed.connected);
    assert!(pc.clients.preview(CURSOR, SONOS, true).unwrap().files.is_empty());
    pc.connect(CURSOR);
    pc.clients.disconnect_all().unwrap();
    assert_eq!(pc.json("home/.cursor/mcp.json"), mine);
}

#[test]
fn claude_desktop_adds_the_sonos_server_in_the_account() {
    let pc = pc();
    pc.folder("roaming/Claude");
    let listed = pc.clients.list().unwrap().into_iter().find(|c| c.id == DESKTOP).unwrap();
    assert!(listed.installed && !listed.sonos_by_file);
    assert!(pc.clients.preview(DESKTOP, SONOS, true).is_err());
    assert!(pc.files().is_empty());
}
