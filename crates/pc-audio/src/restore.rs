//! Changes to Windows that can be undone. What was there before is saved first, always.

use wtfsonos_core::{
    Error, Result,
    store::{PcAudioRestore, RenamedOutput, Store, TakenRoom},
    types::{OutputId, RoomId},
};

use crate::{devices::Devices, speaker::Speaker};

/// Windows shows longer names cut off.
const LONGEST_NAME: usize = 60;

/// Gives an output another name.
pub(crate) fn rename_output(
    devices: &dyn Devices,
    store: &Store,
    output: &OutputId,
    name: &str,
) -> Result<()> {
    let renamed = store.read::<PcAudioRestore>()?.renamed_output;
    let again = renamed.as_ref().is_some_and(|renamed| renamed.output == *output);
    if renamed.is_some() && !again {
        restore_name(devices, store)?;
    }
    let current = devices.name(output)?;
    store.update::<PcAudioRestore>(|saved| {
        // Already renamed: the first name is the one to go back to.
        saved.renamed_output.get_or_insert_with(|| RenamedOutput {
            output: output.clone(),
            original_name: current.clone(),
        });
        Ok(())
    })?;
    // Room names come from the network.
    let name: String = name.chars().filter(|c| !c.is_control()).take(LONGEST_NAME).collect();
    let name = name.trim();
    if name.is_empty() || name == current {
        return Ok(());
    }
    devices.set_name(output, name).inspect_err(|_| {
        // Windows may have changed the name and still failed. If this fails too, the old name
        // stays saved for the next try.
        if !again {
            let _ = restore_name(devices, store);
        }
    })
}

/// Gives the renamed output its own name back, if there is one.
pub(crate) fn restore_name(devices: &dyn Devices, store: &Store) -> Result<()> {
    if let Some(renamed) = store.read::<PcAudioRestore>()?.renamed_output {
        unless_removed(devices.set_name(&renamed.output, &renamed.original_name))?;
        forget(store, |saved| saved.renamed_output = None)?;
    }
    Ok(())
}

/// Makes the earlier default output the default again, if it was changed.
pub(crate) fn restore_default_output(devices: &dyn Devices, store: &Store) -> Result<()> {
    if let Some(output) = store.read::<PcAudioRestore>()?.previous_default_output {
        unless_removed(devices.set_default_output(&output))?;
        forget(store, |saved| saved.previous_default_output = None)?;
    }
    Ok(())
}

/// An output that was removed from the PC took its changes with it.
fn unless_removed(result: Result<()>) -> Result<()> {
    match result {
        Err(Error::ItemNotFound) => Ok(()),
        other => other,
    }
}

/// Undoes everything that is still saved. One failure does not stop the rest; the first is returned.
pub(crate) async fn everything(
    devices: &dyn Devices,
    speaker: &Speaker,
    store: &Store,
) -> Result<()> {
    let name = restore_name(devices, store);
    let default_output = restore_default_output(devices, store);
    let rooms = async {
        let mut outcome = Ok(());
        for taken in store.read::<PcAudioRestore>()?.rooms {
            let taken = TakenRoom { quietly: true, ..taken };
            let given = speaker.give_back(&taken).await;
            outcome = outcome.and(given.and_then(|()| forget_room(store, &taken.before.room)));
        }
        outcome
    };
    name.and(default_output).and(rooms.await)
}

pub(crate) fn forget_room(store: &Store, room: &RoomId) -> Result<()> {
    forget(store, |saved| saved.rooms.retain(|taken| taken.before.room != *room))
}

pub(crate) fn forget(store: &Store, change: impl FnOnce(&mut PcAudioRestore)) -> Result<()> {
    store.update::<PcAudioRestore>(|saved| {
        change(saved);
        Ok(())
    })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{
        FakeDevices, FakeRoom, MUSIC, OUR_OLD_STREAM, SPARE, SPEAKERS, store, taken,
    };

    #[test]
    fn the_first_name_is_restored_after_several_renames() {
        let (_folder, store) = store();
        let devices = FakeDevices::default();
        rename_output(&devices, &store, &SPARE.into(), "Boathouse").unwrap();
        rename_output(&devices, &store, &SPARE.into(), "Light\u{7}house").unwrap();
        assert_eq!(devices.name_of(SPARE), "Lighthouse");
        restore_name(&devices, &store).unwrap();
        assert_eq!(devices.name_of(SPARE), "Digital Output");
        assert_eq!(store.read::<PcAudioRestore>().unwrap(), PcAudioRestore::default());
    }

    #[test]
    fn renaming_another_output_restores_the_one_before() {
        let (_folder, store) = store();
        let devices = FakeDevices::default();
        rename_output(&devices, &store, &SPARE.into(), "Boathouse").unwrap();
        rename_output(&devices, &store, &SPEAKERS.into(), "Boathouse").unwrap();
        assert_eq!(devices.name_of(SPARE), "Digital Output");
        assert_eq!(devices.name_of(SPEAKERS), "Boathouse");
    }

    #[test]
    fn an_output_that_was_removed_does_not_block_the_next_one() {
        let (_folder, store) = store();
        let devices = FakeDevices::default();
        rename_output(&devices, &store, &SPARE.into(), "Boathouse").unwrap();
        devices.change(|d| d.outputs.retain(|o| o.id != SPARE.into()));
        rename_output(&devices, &store, &SPEAKERS.into(), "Boathouse").unwrap();
        assert_eq!(devices.name_of(SPEAKERS), "Boathouse");
        restore_name(&devices, &store).unwrap();
        assert_eq!(devices.name_of(SPEAKERS), "Speakers");
    }

    #[test]
    fn the_old_name_is_saved_before_windows_is_changed() {
        let (_folder, store) = store();
        let devices = FakeDevices::default();
        devices.change(|d| d.refuse_changes = true);
        assert!(rename_output(&devices, &store, &SPARE.into(), "Boathouse").is_err());
        let saved = store.read::<PcAudioRestore>().unwrap().renamed_output.unwrap();
        assert_eq!(saved.original_name, "Digital Output");
        // A restore that fails keeps the name for the next try.
        assert!(restore_name(&devices, &store).is_err());
        assert!(store.read::<PcAudioRestore>().unwrap().renamed_output.is_some());
    }

    #[test]
    fn the_earlier_default_output_comes_back() {
        let (_folder, store) = store();
        let devices = FakeDevices::default();
        devices.change(|d| d.default = Some(SPARE.into()));
        forget(&store, |saved| saved.previous_default_output = Some(SPEAKERS.into())).unwrap();
        restore_default_output(&devices, &store).unwrap();
        assert_eq!(devices.default_output().unwrap(), Some(SPEAKERS.into()));
        assert_eq!(store.read::<PcAudioRestore>().unwrap(), PcAudioRestore::default());
    }

    #[tokio::test]
    async fn uninstalling_restores_everything_and_starts_no_music() {
        let (_folder, store) = store();
        let devices = FakeDevices::default();
        let room = FakeRoom::playing(MUSIC);
        let speaker = Speaker(room.commands());
        let before = speaker.now(&room.id()).await.unwrap();
        rename_output(&devices, &store, &SPARE.into(), "Boathouse").unwrap();
        forget(&store, |saved| {
            saved.previous_default_output = Some(SPARE.into());
            saved.rooms = vec![taken(before)];
        })
        .unwrap();
        room.change(|r| r.uri = OUR_OLD_STREAM.to_owned());

        everything(&devices, &speaker, &store).await.unwrap();
        assert_eq!(devices.name_of(SPARE), "Digital Output");
        assert_eq!(devices.default_output().unwrap(), Some(SPARE.into()));
        assert_eq!(room.uri(), MUSIC);
        assert_eq!(room.state(), wtfsonos_core::types::PlaybackState::Paused);
        assert_eq!(store.read::<PcAudioRestore>().unwrap(), PcAudioRestore::default());
    }

    #[tokio::test]
    async fn uninstalling_without_changes_touches_nothing() {
        let (_folder, store) = store();
        let devices = FakeDevices::default();
        devices.change(|d| d.refuse_changes = true);
        let room = FakeRoom::playing(MUSIC);
        room.change(|r| r.offline = true);
        everything(&devices, &Speaker(room.commands()), &store).await.unwrap();
        assert_eq!(std::fs::read_dir(store.folder()).map_or(0, Iterator::count), 0);
    }

    #[tokio::test]
    async fn a_speaker_that_is_off_does_not_keep_windows_from_being_restored() {
        let (_folder, store) = store();
        let devices = FakeDevices::default();
        let room = FakeRoom::playing(MUSIC);
        let speaker = Speaker(room.commands());
        let before = speaker.now(&room.id()).await.unwrap();
        forget(&store, |saved| saved.rooms = vec![taken(before)]).unwrap();
        rename_output(&devices, &store, &SPARE.into(), "Boathouse").unwrap();
        room.change(|r| r.offline = true);
        assert!(everything(&devices, &speaker, &store).await.is_err());
        assert_eq!(devices.name_of(SPARE), "Digital Output");
        assert_eq!(store.read::<PcAudioRestore>().unwrap().rooms.len(), 1);
    }
}
