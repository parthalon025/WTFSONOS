//! Files in the app's data folder. The window and any number of MCP processes share them, so every
//! change is made under a lock, on the latest contents, and written in one step.

use std::{
    collections::BTreeMap,
    fs::{self, File, TryLockError},
    io::{self, Write},
    net::SocketAddr,
    path::{Path, PathBuf},
    thread,
    time::{Duration, Instant},
};

use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Map, Value};

use crate::{
    error::{Error, Result},
    types::{
        HistoryEntry, ItemId, OutputId, PlaybackSnapshot, Preset, QueuePlace, RoomId, Settings,
        System,
    },
};

const LOCK_TIMEOUT: Duration = Duration::from_secs(5);

/// One JSON file.
///
/// Rules that keep user data safe across updates:
/// - Adding a top-level field needs no new version. Give it a serde default. Older versions of the
///   app keep fields they do not know.
/// - Any other change needs `VERSION + 1` and a step in `migrate`. Older versions then refuse to
///   write the file instead of damaging it.
pub trait Document: Serialize + DeserializeOwned + Default {
    const FILE: &'static str;
    const VERSION: u32;

    /// Turns the fields of an older version into those of `VERSION`.
    fn migrate(_from: u32, fields: Map<String, Value>) -> Result<Map<String, Value>> {
        Ok(fields)
    }
}

impl Document for Settings {
    const FILE: &'static str = "settings.json";
    const VERSION: u32 = 1;
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Presets {
    pub presets: Vec<Preset>,
}

impl Document for Presets {
    const FILE: &'static str = "presets.json";
    const VERSION: u32 = 1;
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct History {
    /// Newest first.
    pub played: Vec<HistoryEntry>,
    /// Newest first.
    pub searches: Vec<String>,
    /// How to play each entry of `played` again.
    pub sources: BTreeMap<ItemId, PlayedSource>,
    /// What each coordinator was last heard playing, so that one play is recorded once.
    pub now_playing: BTreeMap<RoomId, String>,
    /// The song each coordinator's queue was at, to return to after TV or radio.
    pub queue_songs: BTreeMap<RoomId, QueuePlace>,
    /// Favorites added or removed a moment ago, which the speakers may not list that way yet. Kept
    /// here so that the window and the assistants both see them, and neither adds one twice.
    pub favorite_changes: Vec<FavoriteChange>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FavoriteChange {
    /// `FV:2/<n>`, or `?` and the song when the speaker's answer to adding it was lost.
    pub id: String,
    /// What was sent to add it. None for one that was removed.
    pub elements: Option<String>,
    /// Seconds since 1970, UTC.
    pub at: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayedSource {
    pub uri: String,
    pub metadata: String,
}

impl Document for History {
    const FILE: &'static str = "history.json";
    const VERSION: u32 = 1;
}

/// Shown at once on opening, before any speaker has answered.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct LastSystem {
    pub system: Option<System>,
    /// Where those rooms answered, so that discovery can ask them again.
    pub addresses: Vec<SocketAddr>,
}

impl Document for LastSystem {
    const FILE: &'static str = "last-system.json";
    const VERSION: u32 = 1;
}

/// What to put back when PC sound stops, or at uninstall. Each value is written here before the
/// app changes the real one, so a crash cannot lose it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct PcAudioRestore {
    pub renamed_output: Option<RenamedOutput>,
    pub previous_default_output: Option<OutputId>,
    /// One for each room that still has to get its music back.
    pub rooms: Vec<TakenRoom>,
}

/// A room that PC sound took, and what it did before.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TakenRoom {
    /// Of the room that was told to play.
    pub before: PlaybackSnapshot,
    /// Every room that played along. Any of them may lead the group by now.
    pub heard_in: Vec<RoomId>,
    /// It is too late to start music there again. Only the source is put back.
    pub quietly: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RenamedOutput {
    pub output: OutputId,
    pub original_name: String,
}

impl Document for PcAudioRestore {
    const FILE: &'static str = "pc-audio-restore.json";
    const VERSION: u32 = 2;

    /// Version 1 kept one room, as `playback`.
    fn migrate(_from: u32, mut fields: Map<String, Value>) -> Result<Map<String, Value>> {
        let rooms: Vec<Value> = fields
            .remove("playback")
            .filter(Value::is_object)
            .map(|before| serde_json::json!({ "before": before, "heardIn": [], "quietly": true }))
            .into_iter()
            .collect();
        fields.insert("rooms".to_owned(), rooms.into());
        Ok(fields)
    }
}

/// Opens the documents in one folder. Cheap to clone. Calls block for a few milliseconds.
#[derive(Debug, Clone)]
pub struct Store {
    folder: PathBuf,
}

impl Store {
    pub fn new(folder: impl Into<PathBuf>) -> Self {
        Self { folder: folder.into() }
    }

    /// `%APPDATA%\<app id>`, which is the folder Tauri uses and the uninstaller removes.
    pub fn default_folder() -> Result<PathBuf> {
        std::env::var_os("APPDATA")
            .map(|roaming| Path::new(&roaming).join(crate::APP_ID))
            .ok_or_else(|| Error::Storage("the APPDATA folder is not set".to_owned()))
    }

    pub fn folder(&self) -> &Path {
        &self.folder
    }

    /// The saved document, or its default when nothing was saved.
    pub fn read<T: Document>(&self) -> Result<T> {
        Ok(self.load::<T>()?.0)
    }

    /// Changes a document and returns the new one. If `change` fails, nothing is written.
    pub fn update<T: Document>(&self, change: impl FnOnce(&mut T) -> Result<()>) -> Result<T> {
        let _lock = self.lock(T::FILE)?;
        let (mut document, mut fields) = self.load::<T>()?;
        change(&mut document)?;

        let Value::Object(changed) = serde_json::to_value(&document).map_err(storage)? else {
            return Err(Error::Storage(format!("{} is not an object", T::FILE)));
        };
        // Extending what was read keeps fields that a newer version added.
        fields.extend(changed);
        fields.insert("version".to_owned(), T::VERSION.into());
        self.replace(T::FILE, &serde_json::to_vec_pretty(&fields).map_err(storage)?)?;
        Ok(document)
    }

    fn load<T: Document>(&self) -> Result<(T, Map<String, Value>)> {
        let path = self.folder.join(T::FILE);
        let bytes = match fs::read(&path) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Default::default()),
            Err(e) => return Err(storage(e)),
        };
        let unreadable = |reason: String| Error::DamagedData(format!("{}: {reason}", T::FILE));
        let mut fields: Map<String, Value> =
            serde_json::from_slice(&bytes).map_err(|e| unreadable(e.to_string()))?;
        let version = fields
            .get("version")
            .and_then(Value::as_u64)
            .and_then(|v| u32::try_from(v).ok())
            .ok_or_else(|| unreadable("it has no version".to_owned()))?;
        if version > T::VERSION {
            return Err(Error::NewerData);
        }
        if version < T::VERSION {
            fields = T::migrate(version, fields)?;
        }
        let document = serde_json::from_value(Value::Object(fields.clone()))
            .map_err(|e| unreadable(e.to_string()))?;
        Ok((document, fields))
    }

    /// Resets a document only when it is damaged. One from a newer version stays.
    pub fn repair<T: Document>(&self) -> Result<()> {
        match self.read::<T>() {
            Err(Error::DamagedData(_)) => self.reset::<T>().map(drop),
            other => other.map(drop),
        }
    }

    /// Sets a damaged document aside as `<file>.damaged` and starts it again from its default.
    /// Only after the user agrees.
    pub fn reset<T: Document>(&self) -> Result<T> {
        let path = self.folder.join(T::FILE);
        if path.exists() {
            let _lock = self.lock(T::FILE)?;
            fs::rename(&path, self.folder.join(format!("{}.damaged", T::FILE))).map_err(storage)?;
        }
        self.update::<T>(|_| Ok(()))
    }

    fn lock(&self, file: &str) -> Result<File> {
        let started = Instant::now();
        loop {
            match self.try_lock(file)? {
                Some(lock) => return Ok(lock),
                None if started.elapsed() < LOCK_TIMEOUT => {
                    thread::sleep(Duration::from_millis(10));
                }
                None => return Err(Error::Storage(format!("{file} is in use"))),
            }
        }
    }

    /// A lock that every process with this folder sees, until it is dropped or the process ends.
    /// None while somebody else has it, in this process or another.
    pub(crate) fn try_lock(&self, name: &str) -> Result<Option<File>> {
        fs::create_dir_all(&self.folder).map_err(storage)?;
        let lock = File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(self.folder.join(format!("{name}.lock")))
            .map_err(storage)?;
        match lock.try_lock() {
            Ok(()) => Ok(Some(lock)),
            Err(TryLockError::WouldBlock) => Ok(None),
            Err(TryLockError::Error(e)) => Err(storage(e)),
        }
    }

    /// Writes a new file next to the old one, then swaps them. The lock is held.
    fn replace(&self, file: &str, contents: &[u8]) -> Result<()> {
        let temporary = self.folder.join(format!("{file}.new"));
        let mut new = File::create(&temporary).map_err(storage)?;
        new.write_all(contents).and_then(|()| new.sync_all()).map_err(storage)?;
        drop(new);
        let target = self.folder.join(file);
        let mut attempts = 0;
        loop {
            match fs::rename(&temporary, &target) {
                Ok(()) => return Ok(()),
                // On Windows a virus scanner can hold the old file open for a moment.
                Err(e) if e.kind() == io::ErrorKind::PermissionDenied && attempts < 20 => {
                    attempts += 1;
                    thread::sleep(Duration::from_millis(25));
                }
                Err(e) => return Err(storage(e)),
            }
        }
    }
}

fn storage(error: impl std::fmt::Display) -> Error {
    Error::Storage(error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::Theme;

    fn store() -> (tempfile::TempDir, Store) {
        let folder = tempfile::tempdir().unwrap();
        let store = Store::new(folder.path().join("data"));
        (folder, store)
    }

    #[test]
    fn a_missing_file_reads_as_the_default() {
        let (_folder, store) = store();
        assert_eq!(store.read::<Settings>().unwrap(), Settings::default());
        assert!(!store.folder().exists(), "reading must not create anything");
    }

    #[test]
    fn a_change_is_saved_and_leaves_no_temporary_file() {
        let (_folder, store) = store();
        store
            .update::<Settings>(|s| {
                s.theme = Theme::Dark;
                Ok(())
            })
            .unwrap();
        assert_eq!(store.read::<Settings>().unwrap().theme, Theme::Dark);
        assert!(!store.folder().join("settings.json.new").exists());
    }

    #[test]
    fn a_failed_change_writes_nothing() {
        let (_folder, store) = store();
        let result = store.update::<Settings>(|s| {
            s.volume_step = 9;
            Err(Error::InvalidInput("no".into()))
        });
        assert!(result.is_err());
        assert_eq!(store.read::<Settings>().unwrap(), Settings::default());
    }

    #[test]
    fn fields_from_a_newer_version_survive_a_write() {
        let (_folder, store) = store();
        fs::create_dir_all(store.folder()).unwrap();
        let path = store.folder().join("settings.json");
        fs::write(&path, r#"{"version":1,"volumeStep":5,"fromTheFuture":{"a":1}}"#).unwrap();
        store
            .update::<Settings>(|s| {
                s.theme = Theme::Light;
                Ok(())
            })
            .unwrap();
        let saved: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        assert_eq!(saved["fromTheFuture"]["a"], 1);
        assert_eq!(saved["volumeStep"], 5);
        assert_eq!(saved["theme"], "light");
    }

    #[test]
    fn newer_and_damaged_files_are_never_overwritten() {
        let (_folder, store) = store();
        fs::create_dir_all(store.folder()).unwrap();
        let path = store.folder().join("settings.json");
        for (contents, newer) in [(r#"{"version":99}"#, true), ("{\"version\":1,\"the", false)] {
            fs::write(&path, contents).unwrap();
            let error = store.update::<Settings>(|_| Ok(())).unwrap_err();
            assert_eq!(error == Error::NewerData, newer);
            assert_eq!(fs::read_to_string(&path).unwrap(), contents);
            assert_eq!(store.repair::<Settings>().is_err(), newer);
        }
        assert!(store.folder().join("settings.json.damaged").exists());
        assert_eq!(store.read::<Settings>().unwrap(), Settings::default());
    }

    #[test]
    fn writers_at_the_same_time_lose_nothing() {
        let (_folder, store) = store();
        thread::scope(|scope| {
            for writer in 0..4 {
                let store = store.clone();
                scope.spawn(move || {
                    for i in 0..10 {
                        store
                            .update::<History>(|h| {
                                h.searches.push(format!("{writer}-{i}"));
                                Ok(())
                            })
                            .unwrap();
                    }
                });
            }
        });
        assert_eq!(store.read::<History>().unwrap().searches.len(), 40);
    }

    #[derive(Default, Serialize, Deserialize)]
    struct Renamed {
        new_name: u8,
    }
    impl Document for Renamed {
        const FILE: &'static str = "renamed.json";
        const VERSION: u32 = 2;
        fn migrate(_: u32, mut fields: Map<String, Value>) -> Result<Map<String, Value>> {
            if let Some(value) = fields.remove("old_name") {
                fields.insert("new_name".to_owned(), value);
            }
            Ok(fields)
        }
    }

    #[test]
    fn the_room_that_version_1_kept_is_still_given_back() {
        let (_folder, store) = store();
        fs::create_dir_all(store.folder()).unwrap();
        let path = store.folder().join(PcAudioRestore::FILE);
        let playback = r#"{"room":"a","coordinator":"a","state":"playing","uri":"x-rincon-queue:a#0",
            "uriMetadata":"","track":2,"positionSeconds":null,"volume":9,"muted":false}"#;
        fs::write(&path, format!(r#"{{"version":1,"playback":{playback}}}"#)).unwrap();
        let saved = store.read::<PcAudioRestore>().unwrap();
        assert_eq!((saved.rooms.len(), saved.rooms[0].quietly), (1, true));
        assert_eq!(saved.rooms[0].before.track, Some(2));
        fs::write(&path, r#"{"version":1,"playback":null}"#).unwrap();
        assert_eq!(store.read::<PcAudioRestore>().unwrap(), PcAudioRestore::default());
    }

    #[test]
    fn an_older_file_is_migrated() {
        let (_folder, store) = store();
        fs::create_dir_all(store.folder()).unwrap();
        fs::write(store.folder().join("renamed.json"), r#"{"version":1,"old_name":7}"#).unwrap();
        assert_eq!(store.read::<Renamed>().unwrap().new_name, 7);
    }
}
