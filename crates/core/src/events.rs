//! Events the shell sends to every window. The names and payloads are exported to TypeScript.

macro_rules! events {
    ($($(#[$doc:meta])* $constant:ident = $name:literal: $payload:ty;)*) => {
        $($(#[$doc])* pub const $constant: &str = $name;)*

        /// Used by the TypeScript generator.
        #[macro_export]
        macro_rules! with_events {
            ($callback:path) => { $callback! { $($name: $payload;)* } };
        }
    };
}

events! {
    /// Rooms, volumes or playback changed. Sent by the poller only when something differs.
    SYSTEM_CHANGED = "system-changed": System;
    /// The speakers stopped answering, or answer again (null).
    CONNECTION_CHANGED = "connection-changed": Option<ErrorReport>;
    /// A list should be loaded again.
    CONTENT_CHANGED = "content-changed": ContentChange;
    SETTINGS_CHANGED = "settings-changed": Settings;
    PC_AUDIO_CHANGED = "pc-audio-changed": PcAudioStatus;
    /// A hotkey, a media key or the tray menu could not do what it was asked.
    ACTION_FAILED = "action-failed": ErrorReport;
    /// A new version was found, or something happened to it.
    UPDATE_CHANGED = "update-changed": UpdateStatus;
    /// The tray menu asked for a page.
    NAVIGATE = "navigate": AppPage;
}
