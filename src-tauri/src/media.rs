//! The Windows media panel, which also brings the media keys. Windows sends the keys to the app
//! that is first in that panel.

use windows::{
    Foundation::TypedEventHandler,
    Media::{
        MediaPlaybackStatus, MediaPlaybackType, SystemMediaTransportControls,
        SystemMediaTransportControlsButton as Button,
        SystemMediaTransportControlsButtonPressedEventArgs,
    },
    Storage::Streams::{DataWriter, InMemoryRandomAccessStream, RandomAccessStreamReference},
    Win32::{Foundation::HWND, System::WinRT::ISystemMediaTransportControlsInterop},
    core::{HSTRING, Ref, Result, factory},
};
use wtfsonos_core::types::{HotkeyAction, PlaybackState};

use crate::playing::NowPlaying;

/// In the panel until dropped.
pub struct MediaPanel(SystemMediaTransportControls);

impl MediaPanel {
    /// `window` only has to exist as long as the panel. Windows calls `pressed` on its own thread.
    pub fn new(window: HWND, pressed: impl Fn(HotkeyAction) + Send + 'static) -> Result<Self> {
        let interop =
            factory::<SystemMediaTransportControls, ISystemMediaTransportControlsInterop>()?;
        // SAFETY: a window handle is only looked up, and a wrong one gives an error.
        let controls: SystemMediaTransportControls = unsafe { interop.GetForWindow(window)? };
        let panel = Self(controls);
        panel.0.ButtonPressed(&TypedEventHandler::new(
            move |_, event: Ref<SystemMediaTransportControlsButtonPressedEventArgs>| {
                match event.ok()?.Button()? {
                    // One key sends either, depending on the state the panel last saw.
                    Button::Play | Button::Pause | Button::Stop => pressed(HotkeyAction::PlayPause),
                    Button::Next => pressed(HotkeyAction::Next),
                    Button::Previous => pressed(HotkeyAction::Previous),
                    _ => {}
                }
                Ok(())
            },
        ))?;
        Ok(panel)
    }

    /// Shows a track without its art, or leaves the panel when there is none.
    pub fn show(&self, playing: Option<&NowPlaying>) -> Result<()> {
        let updater = self.0.DisplayUpdater()?;
        let Some(playing) = playing.filter(|p| !p.title.is_empty()) else {
            updater.ClearAll()?;
            updater.Update()?;
            return self.0.SetIsEnabled(false);
        };
        let (actions, running) = (&playing.actions, playing.state != PlaybackState::Stopped);
        self.0.SetIsEnabled(true)?;
        self.0.SetIsPlayEnabled(actions.play || actions.pause)?;
        self.0.SetIsPauseEnabled(actions.pause || (actions.stop && running))?;
        self.0.SetIsNextEnabled(actions.next)?;
        self.0.SetIsPreviousEnabled(actions.previous)?;
        self.0.SetPlaybackStatus(match playing.state {
            PlaybackState::Playing => MediaPlaybackStatus::Playing,
            PlaybackState::Paused => MediaPlaybackStatus::Paused,
            PlaybackState::Stopped => MediaPlaybackStatus::Stopped,
            PlaybackState::Transitioning => MediaPlaybackStatus::Changing,
        })?;
        updater.SetType(MediaPlaybackType::Music)?;
        let text = |value: &Option<String>| HSTRING::from(value.as_deref().unwrap_or_default());
        let music = updater.MusicProperties()?;
        music.SetTitle(&HSTRING::from(&playing.title))?;
        music.SetArtist(&text(&playing.artist))?;
        music.SetAlbumTitle(&text(&playing.album))?;
        updater.Update()
    }

    pub fn show_art(&self, picture: Option<&RandomAccessStreamReference>) -> Result<()> {
        let updater = self.0.DisplayUpdater()?;
        updater.SetThumbnail(picture)?;
        updater.Update()
    }
}

/// Copies a picture into a form Windows can show. It waits for Windows, so not on the main thread.
pub fn picture(bytes: &[u8]) -> Result<RandomAccessStreamReference> {
    let stream = InMemoryRandomAccessStream::new()?;
    let writer = DataWriter::CreateDataWriter(&stream)?;
    writer.WriteBytes(bytes)?;
    writer.StoreAsync()?.join()?;
    writer.DetachStream()?;
    stream.Seek(0)?;
    RandomAccessStreamReference::CreateFromStream(&stream)
}

impl Drop for MediaPanel {
    fn drop(&mut self) {
        let _ = self.show(None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_can_read_a_picture_back_from_its_start() {
        let stream = picture(b"not empty").unwrap().OpenReadAsync().unwrap().join().unwrap();
        assert_eq!((stream.Size().unwrap(), stream.Position().unwrap()), (9, 0));
    }
}
