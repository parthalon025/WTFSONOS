//! Run by the uninstaller before it deletes files: undoes what WTFSONOS changed outside its own
//! folders. The uninstaller itself removes the program, the shortcuts and, when asked, the data
//! folders. Firewall rules need an administrator, so `installer/hooks.nsh` handles those.

use std::{
    io::Write as _,
    path::{Path, PathBuf},
    process::ExitCode,
    time::Duration,
};

use windows_registry::{CURRENT_USER, Key};
use wtfsonos_core::{
    APP_ID, Caller, Error, Result,
    store::{PcAudioRestore, Store},
    types::Settings,
};
use wtfsonos_mcp::clients::{Clients, UserFolders};

use crate::{block_on, log, state, updates::trial};

/// `productName` in `tauri.conf.json`: the autostart plugin names the startup entry after it.
const PRODUCT: &str = "WTFSONOS";
const SOUND: &str = "PC sound";
const ASSISTANTS: &str = "AI assistants";
const STARTUP: &str = "start at sign-in";
/// A speaker that is off must not hold up the uninstall.
const AUDIO_LIMIT: Duration = Duration::from_secs(45);

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
/// Where Task Manager remembers whether a startup entry is switched on.
const RUN_APPROVED: &str =
    r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
/// Each has one key per app that showed a notification, named after the app id.
const NOTIFICATION_KEYS: [&str; 3] = [
    r"Software\Classes\AppUserModelId",
    r"Software\Microsoft\Windows\CurrentVersion\Notifications\Settings",
    r"Software\Microsoft\Windows\CurrentVersion\PushNotifications\Backup",
];
/// Windows remembers every tray icon here.
const TRAY_ICONS: &str = r"Control Panel\NotifyIconSettings";
/// Windows remembers the display name of every program that ran here.
const PROGRAM_NAMES: &str =
    r"Software\Classes\Local Settings\Software\Microsoft\Windows\Shell\MuiCache";
/// Windows Search notes here which programs have a jump list, by app id.
const JUMP_LISTS: &str = r"Software\Microsoft\Windows\CurrentVersion\Search\JumplistData";
/// How `TRAY_ICONS` writes `%LOCALAPPDATA%`, where the app is installed.
const LOCAL_DATA_FOLDER_ID: &str = "{F1B32785-6FBA-4FCF-9D55-7B8E7F157091}";

/// This user's registry. Keys are paths under `HKEY_CURRENT_USER`. A missing key is empty, and
/// deleting what is not there succeeds.
trait Registry {
    /// Names of the keys inside `key`.
    fn subkeys(&self, key: &str) -> Result<Vec<String>>;
    /// Names and text of the values of `key`. A value that is not text reads as empty.
    fn values(&self, key: &str) -> Result<Vec<(String, String)>>;
    fn delete_value(&self, key: &str, name: &str) -> Result<()>;
    /// Deletes a key with everything in it.
    fn delete_key(&self, key: &str) -> Result<()>;
}

/// The files of other programs that WTFSONOS changed.
trait Files {
    fn remove_assistant_entries(&self) -> Result<()>;
}

/// The Windows outputs and the speaker that PC sound changed.
trait Audio {
    async fn restore(&self) -> Result<()>;
    /// What is still changed, and how a person can put it right.
    fn left_over(&self) -> Vec<String>;
}

/// A step that failed.
struct Failure {
    step: &'static str,
    error: Error,
    /// What a person can do about it. Empty when nothing visible is left.
    by_hand: Vec<String>,
}

/// The program being removed.
struct Installed {
    program: PathBuf,
    /// `%LOCALAPPDATA%`
    local_data: PathBuf,
}

impl Installed {
    fn named_in(&self, text: &str) -> bool {
        text.to_lowercase().contains(&lower(&self.program))
    }

    /// Whether a path from `TRAY_ICONS` is this program.
    fn is_tray_path(&self, path: &str) -> bool {
        let path = path.to_lowercase();
        let path = match path.strip_prefix(&LOCAL_DATA_FOLDER_ID.to_lowercase()) {
            Some(rest) => lower(&self.local_data) + rest,
            None => path,
        };
        path == lower(&self.program)
    }
}

fn lower(path: &Path) -> String {
    path.to_string_lossy().to_lowercase()
}

/// Prints what is left to do by hand, which the uninstaller shows. Fails when there is anything.
pub fn run() -> ExitCode {
    let failures = match clean_this_pc() {
        Ok(failures) => failures,
        Err(error) => {
            tell(&[&error.to_string()]);
            return ExitCode::FAILURE;
        }
    };
    for Failure { step, error, .. } in &failures {
        tracing::warn!("clean-up of {step} failed: {error}");
    }
    let by_hand: Vec<&str> =
        failures.iter().flat_map(|failure| &failure.by_hand).map(String::as_str).collect();
    tell(&by_hand);
    if by_hand.is_empty() { ExitCode::SUCCESS } else { ExitCode::FAILURE }
}

/// Nothing can be done when the uninstaller does not listen.
fn tell(lines: &[&str]) {
    let _ = std::io::stdout().write_all(&for_uninstaller(lines));
}

/// As UTF-16, which the uninstaller recognizes. It would take UTF-8 for the code page of this PC, and
/// the names of sound outputs would lose their accents.
fn for_uninstaller(lines: &[&str]) -> Vec<u8> {
    lines
        .iter()
        .flat_map(|line| line.encode_utf16().chain("\r\n".encode_utf16()))
        .flat_map(u16::to_le_bytes)
        .collect()
}

fn clean_this_pc() -> Result<Vec<Failure>> {
    let program = std::env::current_exe().map_err(|e| Error::System(e.to_string()))?;
    let folders = UserFolders::of_this_user()?;
    let installed = Installed { program: program.clone(), local_data: folders.local.clone() };
    let clients = Clients::new(folders, program);
    let store = Store::new(Store::default_folder()?);
    // Not to standard error: the uninstaller would show it to the person.
    log::to_file(store.folder());
    remember_leaving(&store);
    let sound = PcSound(store);
    let registry = WindowsRegistry(CURRENT_USER);

    block_on(async { Ok(clean(&registry, &clients, &sound, &installed, AUDIO_LIMIT).await) })
}

/// Notes in the settings that the app is being removed. The uninstaller deletes them next, unless
/// the person keeps them: then the next install says that everything is as it was.
fn remember_leaving(store: &Store) {
    // Nobody who never got past the first steps has anything to come back to.
    if !store.read::<Settings>().is_ok_and(|settings| settings.welcomed) {
        return;
    }
    let noted = store.update::<Settings>(|settings| {
        settings.came_back = true;
        Ok(())
    });
    if let Err(error) = noted {
        tracing::warn!("the uninstall was not noted: {error}");
    }
}

/// Runs every step, whatever the others do, and returns the ones that failed.
async fn clean(
    registry: &impl Registry,
    files: &impl Files,
    audio: &impl Audio,
    installed: &Installed,
    audio_limit: Duration,
) -> Vec<Failure> {
    // The guard of an update that is under way would bring the program back.
    let update = trial::abandon(&trial::folder(&installed.local_data));
    // Early, while the data it needs is certainly still there.
    let sound = tokio::time::timeout(audio_limit, audio.restore())
        .await
        .unwrap_or(Err(Error::TimedOut(audio_limit)));
    [
        (SOUND, sound),
        (ASSISTANTS, files.remove_assistant_entries()),
        (STARTUP, remove_startup_entry(registry, installed)),
        ("notifications", remove_notification_keys(registry)),
        ("the tray icon", remove_tray_icon(registry, installed)),
        ("the program name", remove_program_name(registry, installed)),
        ("the jump list", remove_jump_list(registry)),
        ("the last update", update),
    ]
    .into_iter()
    .filter_map(|(step, result)| {
        let error = result.err()?;
        let by_hand = match step {
            SOUND => audio.left_over(),
            ASSISTANTS => vec![format!(
                "An AI assistant may still list WTFSONOS. Remove the entry \"wtfsonos\" from its \
                 settings file. {error}"
            )],
            STARTUP => {
                vec!["WTFSONOS is still a startup app. Switch it off in Task Manager.".to_owned()]
            }
            _ => Vec::new(),
        };
        Some(Failure { step, error, by_hand })
    })
    .collect()
}

fn remove_startup_entry(registry: &impl Registry, installed: &Installed) -> Result<()> {
    let ours = |name: &str| name.eq_ignore_ascii_case(PRODUCT);
    let entries: Vec<String> = registry
        .values(RUN)?
        .into_iter()
        .filter(|(name, command)| ours(name) || installed.named_in(command))
        .map(|(name, _)| name)
        .collect();
    for name in &entries {
        registry.delete_value(RUN, name)?;
    }
    for (name, _) in registry.values(RUN_APPROVED)? {
        if ours(&name) || entries.contains(&name) {
            registry.delete_value(RUN_APPROVED, &name)?;
        }
    }
    Ok(())
}

fn remove_notification_keys(registry: &impl Registry) -> Result<()> {
    NOTIFICATION_KEYS.iter().try_for_each(|key| registry.delete_key(&format!(r"{key}\{APP_ID}")))
}

fn remove_tray_icon(registry: &impl Registry, installed: &Installed) -> Result<()> {
    for icon in registry.subkeys(TRAY_ICONS)? {
        let key = format!(r"{TRAY_ICONS}\{icon}");
        let values = registry.values(&key)?;
        if values.iter().any(|(n, v)| n == "ExecutablePath" && installed.is_tray_path(v)) {
            registry.delete_key(&key)?;
        }
    }
    Ok(())
}

fn remove_program_name(registry: &impl Registry, installed: &Installed) -> Result<()> {
    // Values are named `<program>.FriendlyAppName` and the like.
    let prefix = lower(&installed.program) + ".";
    for (name, text) in registry.values(PROGRAM_NAMES)? {
        let name_in_lower = name.to_lowercase();
        // The uninstaller runs from a temporary copy, which every NSIS program calls Un.exe.
        let uninstaller = text == PRODUCT && name_in_lower.ends_with(r"\un.exe.friendlyappname");
        if uninstaller || name_in_lower.starts_with(&prefix) {
            registry.delete_value(PROGRAM_NAMES, &name)?;
        }
    }
    Ok(())
}

fn remove_jump_list(registry: &impl Registry) -> Result<()> {
    registry.delete_value(JUMP_LISTS, APP_ID)
}

impl Files for Clients {
    fn remove_assistant_entries(&self) -> Result<()> {
        self.disconnect_all()
    }
}

/// PC sound of this user, undone without the app running.
struct PcSound(Store);

impl Audio for PcSound {
    async fn restore(&self) -> Result<()> {
        let controller = state::controller(Caller::Person, self.0.clone())?;
        wtfsonos_pc_audio::restore_everything(controller, self.0.clone()).await
    }

    fn left_over(&self) -> Vec<String> {
        // What is restored is no longer saved.
        let saved = match self.0.read::<PcAudioRestore>() {
            Ok(saved) => saved,
            Err(error) => {
                return vec![format!(
                    "Check the names of your sound outputs in Windows Settings, System, Sound. {error}"
                )];
            }
        };
        let mut lines = Vec::new();
        if let Some(renamed) = saved.renamed_output {
            lines.push(format!(
                "A sound output still has the name of a room. Its own name is \"{}\". Change it in \
                 Windows Settings, System, Sound.",
                renamed.original_name
            ));
        }
        if saved.previous_default_output.is_some() {
            lines.push(
                "Choose your usual sound output in Windows Settings, System, Sound.".to_owned(),
            );
        }
        if !saved.rooms.is_empty() {
            lines.push(
                "A speaker that played PC sound did not answer. If it stays silent, choose \
                 something to play on it in the Sonos app."
                    .to_owned(),
            );
        }
        lines
    }
}

struct WindowsRegistry<'a>(&'a Key);

impl WindowsRegistry<'_> {
    /// `None` when there is no such key.
    fn open(&self, key: &str, write: bool) -> Result<Option<Key>> {
        let mut options = self.0.options();
        options.read();
        if write {
            options.write();
        }
        present(options.open(key))
    }
}

impl Registry for WindowsRegistry<'_> {
    fn subkeys(&self, key: &str) -> Result<Vec<String>> {
        match self.open(key, false)? {
            Some(key) => Ok(key.keys().map_err(refused)?.collect()),
            None => Ok(Vec::new()),
        }
    }

    fn values(&self, key: &str) -> Result<Vec<(String, String)>> {
        let Some(key) = self.open(key, false)? else { return Ok(Vec::new()) };
        let values = key.values().map_err(refused)?;
        Ok(values
            .map(|(name, value)| (name, String::try_from(value).unwrap_or_default()))
            .collect())
    }

    fn delete_value(&self, key: &str, name: &str) -> Result<()> {
        if let Some(key) = self.open(key, true)? {
            present(key.remove_value(name))?;
        }
        Ok(())
    }

    fn delete_key(&self, key: &str) -> Result<()> {
        present(self.0.remove_tree(key)).map(drop)
    }
}

/// `None` instead of the error for something that does not exist.
fn present<T>(result: windows_registry::Result<T>) -> Result<Option<T>> {
    /// `HRESULT_FROM_WIN32(ERROR_FILE_NOT_FOUND)`
    const NOT_FOUND: i32 = 0x8007_0002_u32.cast_signed();
    match result {
        Ok(value) => Ok(Some(value)),
        Err(error) if error.code().0 == NOT_FOUND => Ok(None),
        Err(error) => Err(refused(error)),
    }
}

fn refused(error: impl std::fmt::Display) -> Error {
    Error::System(error.to_string())
}

#[cfg(test)]
mod tests {
    use std::{
        cell::{Cell, RefCell},
        collections::BTreeMap,
    };

    use wtfsonos_core::store::RenamedOutput;

    use super::*;

    const PROGRAM: &str = r"C:\Data\Local\WTFSONOS\wtfsonos.exe";

    fn installed() -> Installed {
        Installed { program: PROGRAM.into(), local_data: r"C:\Data\Local".into() }
    }

    /// Keys with their values.
    #[derive(Default)]
    struct FakeRegistry(RefCell<BTreeMap<String, BTreeMap<String, String>>>);

    impl FakeRegistry {
        fn set(&self, key: &str, name: &str, text: &str) {
            let mut keys = self.0.borrow_mut();
            keys.entry(key.to_owned()).or_default().insert(name.to_owned(), text.to_owned());
        }

        /// Every value as `key | name`.
        fn all(&self) -> Vec<String> {
            let keys = self.0.borrow();
            keys.iter()
                .flat_map(|(key, values)| values.keys().map(move |n| format!("{key} | {n}")))
                .collect()
        }
    }

    impl Registry for FakeRegistry {
        fn subkeys(&self, key: &str) -> Result<Vec<String>> {
            let prefix = format!(r"{key}\");
            let keys = self.0.borrow();
            let below = keys.keys().filter_map(|k| k.strip_prefix(&prefix));
            Ok(below.map(str::to_owned).collect())
        }
        fn values(&self, key: &str) -> Result<Vec<(String, String)>> {
            let keys = self.0.borrow();
            Ok(keys.get(key).cloned().unwrap_or_default().into_iter().collect())
        }
        fn delete_value(&self, key: &str, name: &str) -> Result<()> {
            if let Some(values) = self.0.borrow_mut().get_mut(key) {
                values.remove(name);
            }
            Ok(())
        }
        fn delete_key(&self, key: &str) -> Result<()> {
            let prefix = format!(r"{key}\");
            self.0.borrow_mut().retain(|k, _| k != key && !k.starts_with(&prefix));
            Ok(())
        }
    }

    #[derive(Default)]
    struct FakeFiles {
        removed: Cell<bool>,
        refuse: bool,
    }

    impl Files for FakeFiles {
        fn remove_assistant_entries(&self) -> Result<()> {
            self.removed.set(true);
            if self.refuse { Err(Error::Storage("a config is damaged".to_owned())) } else { Ok(()) }
        }
    }

    #[derive(Default)]
    struct FakeAudio {
        restored: Cell<bool>,
        hangs: bool,
    }

    impl Audio for FakeAudio {
        async fn restore(&self) -> Result<()> {
            if self.hangs {
                std::future::pending::<()>().await;
            }
            self.restored.set(true);
            Ok(())
        }
        fn left_over(&self) -> Vec<String> {
            vec!["the output".to_owned()]
        }
    }

    /// Everything Windows and the app leave behind, next to entries of other programs.
    fn used_registry() -> (FakeRegistry, Vec<String>) {
        let registry = FakeRegistry::default();
        let others = [
            (RUN.to_owned(), "Editor", r"C:\Data\Local\Editor\editor.exe"),
            (RUN_APPROVED.to_owned(), "Editor", ""),
            (format!(r"{}\other.app", NOTIFICATION_KEYS[1]), "Enabled", ""),
            (format!(r"{TRAY_ICONS}\111"), "ExecutablePath", r"C:\Data\Local\Editor\editor.exe"),
            (JUMP_LISTS.to_owned(), "other.app", ""),
            (PROGRAM_NAMES.to_owned(), r"C:\Temp\~nsu2.tmp\Un.exe.FriendlyAppName", "Editor"),
            (
                PROGRAM_NAMES.to_owned(),
                r"C:\Data\Local\Editor\editor.exe.FriendlyAppName",
                "Editor",
            ),
        ];
        for (key, name, text) in &others {
            registry.set(key, name, text);
        }
        let kept = registry.all();

        let command = format!("\"{}\" --minimized", PROGRAM.to_uppercase());
        registry.set(RUN, "WTFSONOS", &command);
        registry.set(RUN_APPROVED, "WTFSONOS", "");
        registry.set(RUN, "Sonos tray", &command);
        registry.set(RUN_APPROVED, "Sonos tray", "");
        for key in NOTIFICATION_KEYS {
            registry.set(&format!(r"{key}\{APP_ID}"), "Enabled", "1");
        }
        registry.set(&format!(r"{}\{APP_ID}\child", NOTIFICATION_KEYS[1]), "Enabled", "1");
        registry.set(&format!(r"{TRAY_ICONS}\222"), "ExecutablePath", PROGRAM);
        let short = format!(r"{LOCAL_DATA_FOLDER_ID}\WTFSONOS\wtfsonos.exe");
        registry.set(&format!(r"{TRAY_ICONS}\333"), "ExecutablePath", &short);
        registry.set(PROGRAM_NAMES, &format!("{PROGRAM}.FriendlyAppName"), "WTFSONOS");
        registry.set(PROGRAM_NAMES, r"C:\Temp\~nsu1.tmp\Un.exe.FriendlyAppName", "WTFSONOS");
        registry.set(JUMP_LISTS, APP_ID, "");
        (registry, kept)
    }

    #[tokio::test]
    async fn everything_of_ours_goes_and_everything_else_stays() {
        let (registry, kept) = used_registry();
        let (files, audio) = (FakeFiles::default(), FakeAudio::default());
        let failures = clean(&registry, &files, &audio, &installed(), AUDIO_LIMIT).await;
        assert!(failures.is_empty());
        assert_eq!(registry.all(), kept);
        assert!(files.removed.get() && audio.restored.get());
    }

    #[tokio::test]
    async fn a_second_run_and_an_unused_install_change_nothing() {
        let registry = FakeRegistry::default();
        let (files, audio) = (FakeFiles::default(), FakeAudio::default());
        assert!(clean(&registry, &files, &audio, &installed(), AUDIO_LIMIT).await.is_empty());
        assert_eq!(registry.all(), Vec::<String>::new());
    }

    #[tokio::test]
    async fn a_failed_or_stuck_step_does_not_stop_the_others() {
        let (registry, kept) = used_registry();
        let files = FakeFiles { refuse: true, ..FakeFiles::default() };
        let audio = FakeAudio { hangs: true, ..FakeAudio::default() };
        let limit = Duration::from_millis(20);
        let failures = clean(&registry, &files, &audio, &installed(), limit).await;
        let steps: Vec<&str> = failures.iter().map(|failure| failure.step).collect();
        assert_eq!(steps, ["PC sound", "AI assistants"]);
        assert_eq!(failures[0].error, Error::TimedOut(limit));
        assert_eq!(failures[0].by_hand, ["the output"]);
        assert!(failures[1].by_hand[0].contains("a config is damaged"));
        assert_eq!(registry.all(), kept);
    }

    #[test]
    fn only_settings_that_were_used_say_that_the_app_left() {
        let folder = tempfile::tempdir().unwrap();
        let store = Store::new(folder.path().join("data"));
        remember_leaving(&store);
        assert!(!store.folder().exists(), "nothing is made for an unused install");

        store
            .update::<Settings>(|settings| {
                (settings.welcomed, settings.volume_step) = (true, 5);
                Ok(())
            })
            .unwrap();
        remember_leaving(&store);
        let kept = store.read::<Settings>().unwrap();
        assert_eq!((kept.came_back, kept.volume_step), (true, 5));
    }

    #[test]
    fn what_pc_sound_left_is_said_with_the_way_to_put_it_right() {
        let folder = tempfile::tempdir().unwrap();
        let store = Store::new(folder.path());
        let sound = PcSound(store.clone());
        assert_eq!(sound.left_over(), Vec::<String>::new());
        store
            .update::<PcAudioRestore>(|saved| {
                saved.renamed_output = Some(RenamedOutput {
                    output: "one".into(),
                    original_name: "Digital Output".to_owned(),
                });
                saved.previous_default_output = Some("two".into());
                Ok(())
            })
            .unwrap();
        let lines = sound.left_over();
        assert_eq!(lines.len(), 2);
        assert!(lines[0].contains("Its own name is \"Digital Output\""), "{lines:?}");
    }

    #[test]
    fn the_uninstaller_is_told_in_utf_16() {
        assert_eq!(for_uninstaller(&["é", "a"]), b"\xe9\0\r\0\n\0a\0\r\0\n\0");
        assert!(for_uninstaller(&[]).is_empty());
    }

    #[test]
    fn the_names_match_the_bundle() {
        let config: serde_json::Value =
            serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        assert_eq!(config["productName"], PRODUCT);
        assert_eq!(config["identifier"], APP_ID);
    }

    /// A throwaway key, so that no real setting is read or changed.
    struct Scratch(String);

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = CURRENT_USER.remove_tree(&self.0);
        }
    }

    #[test]
    fn the_windows_registry_adapter_reads_and_deletes() {
        let scratch = Scratch(format!(r"Software\wtfsonos-test-{}", std::process::id()));
        let root = CURRENT_USER.create(&scratch.0).unwrap();
        root.create(r"a\one").unwrap().set_string("text", "hello").unwrap();
        root.create(r"a\one").unwrap().set_u32("number", 1).unwrap();
        root.create(r"a\two\deeper").unwrap();
        let registry = WindowsRegistry(&root);

        let mut keys = registry.subkeys("a").unwrap();
        keys.sort();
        assert_eq!(keys, ["one", "two"]);
        let mut values = registry.values(r"a\one").unwrap();
        values.sort();
        let text = |a: &str, b: &str| (a.to_owned(), b.to_owned());
        assert_eq!(values, [text("number", ""), text("text", "hello")]);

        registry.delete_value(r"a\one", "text").unwrap();
        assert_eq!(registry.values(r"a\one").unwrap(), [text("number", "")]);
        registry.delete_key(r"a\two").unwrap();
        assert_eq!(registry.subkeys("a").unwrap(), ["one"]);

        // What is not there reads as empty, and deleting it succeeds.
        assert_eq!(registry.subkeys("none").unwrap(), Vec::<String>::new());
        assert_eq!(registry.values("none").unwrap(), []);
        registry.delete_value("none", "text").unwrap();
        registry.delete_value(r"a\one", "text").unwrap();
        registry.delete_key(r"a\two").unwrap();
    }
}
