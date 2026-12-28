use std::time::Duration;

use serde::{Deserialize, Serialize, Serializer};
use ts_rs::TS;

pub type Result<T, E = Error> = std::result::Result<T, E>;

/// Every failure a command can return. `Display` says what happened in plain words, and
/// [`Error::next_step`] says what to do. Neither contains an address or a speaker id.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum Error {
    #[error("\"{0}\" is not built yet.")]
    NotImplemented(&'static str),
    #[error("No Sonos speakers were found.")]
    NoSpeakers,
    #[error("That room is no longer in your Sonos system.")]
    RoomNotFound,
    #[error("That item no longer exists.")]
    ItemNotFound,
    #[error("The speaker did not answer.")]
    Unreachable,
    #[error("The speaker did not answer within {} seconds.", .0.as_secs_f32())]
    TimedOut(Duration),
    #[error("Your Sonos system is blocking control from this PC because UPnP is switched off.")]
    UpnpDisabled,
    #[error("The speaker cannot do that right now.")]
    TransitionUnavailable,
    #[error("That position is outside the track.")]
    InvalidSeek,
    #[error("This source does not support shuffle or repeat.")]
    PlayModeUnsupported,
    #[error("The speaker cannot play this kind of audio.")]
    UnsupportedFormat,
    #[error("The list changed while you were editing it.")]
    ListChanged,
    /// An edit of a list that stopped after its first step: what the list holds now, and why it
    /// stopped. Its next step never says to try again, which would add or remove twice.
    #[error("{left} {cause}")]
    Unfinished { left: &'static str, cause: Box<Error> },
    /// Another process, or an earlier press, still edits the same list.
    #[error("Another change to this list is still being made.")]
    Busy,
    #[error("The speakers do not show the change to your favorites yet.")]
    FavoritesNotUpdated,
    #[error("This speaker does not support {0}.")]
    NotSupported(String),
    #[error("{service} is not linked to your Sonos system.")]
    ServiceNotLinked { service: String },
    #[error("{0}")]
    InvalidInput(String),
    #[error("AI assistants are not allowed to {0}.")]
    AssistantNotAllowed(String),
    /// A UPnP error with no better meaning.
    #[error("The speaker refused the request ({action}, error {code}).")]
    Refused { action: String, code: u16 },
    #[error("The speaker sent an answer WTFSONOS does not understand ({0}).")]
    BadResponse(String),
    #[error("WTFSONOS could not read or save its data: {0}.")]
    Storage(String),
    /// A data file that cannot be read. `Store::reset` starts it again, after the user agrees.
    #[error("The saved WTFSONOS data is damaged ({0}).")]
    DamagedData(String),
    /// The data file was written by a newer version.
    #[error("Your WTFSONOS data was saved by a newer version of the app.")]
    NewerData,
    /// Another announcement or PC sound would lose what the room goes back to.
    #[error("The room is playing an announcement.")]
    Announcing,
    /// After an announcement or PC sound. The room's queue is loaded in its place, not playing.
    #[error(
        "The room could not go back to what it was doing before, so its queue is ready instead."
    )]
    CannotGoBack,
    #[error("Windows sound failed: {0}.")]
    PcAudio(String),
    /// Only another process, such as the MCP server, can see this.
    #[error("WTFSONOS is not running on this PC.")]
    AppNotRunning,
    #[error("Windows refused the request: {0}.")]
    System(String),
}

impl Error {
    pub fn kind(&self) -> ErrorKind {
        match self {
            Self::NotImplemented(_) => ErrorKind::NotImplemented,
            Self::NoSpeakers => ErrorKind::NoSpeakers,
            Self::RoomNotFound | Self::ItemNotFound => ErrorKind::NotFound,
            Self::Unreachable | Self::TimedOut(_) => ErrorKind::Unreachable,
            Self::UpnpDisabled => ErrorKind::UpnpDisabled,
            Self::TransitionUnavailable
            | Self::InvalidSeek
            | Self::PlayModeUnsupported
            | Self::UnsupportedFormat
            | Self::Announcing
            | Self::CannotGoBack
            | Self::NotSupported(_) => ErrorKind::NotSupported,
            Self::ListChanged | Self::Busy => ErrorKind::ListChanged,
            Self::Unfinished { cause, .. } => cause.kind(),
            Self::ServiceNotLinked { .. } => ErrorKind::ServiceNotLinked,
            Self::InvalidInput(_) => ErrorKind::InvalidInput,
            Self::AssistantNotAllowed(_) => ErrorKind::AssistantNotAllowed,
            Self::Refused { .. } | Self::BadResponse(_) | Self::FavoritesNotUpdated => {
                ErrorKind::SpeakerError
            }
            Self::Storage(_) | Self::DamagedData(_) | Self::NewerData => ErrorKind::Storage,
            Self::PcAudio(_) | Self::AppNotRunning => ErrorKind::PcAudio,
            Self::System(_) => ErrorKind::System,
        }
    }

    pub fn next_step(&self) -> &'static str {
        match self {
            Self::NotImplemented(_) => "Update WTFSONOS when a newer version is available.",
            Self::NoSpeakers => {
                "Check that this PC is on the same network as your speakers, or add a speaker by address."
            }
            Self::RoomNotFound | Self::ItemNotFound | Self::ListChanged => "Refresh and try again.",
            Self::Unfinished { .. } => "Look at the list before you go on.",
            Self::FavoritesNotUpdated => "Look at your favorites again in a moment.",
            Self::Unreachable | Self::TimedOut(_) => {
                "Check that the speaker has power and is on your network, then try again."
            }
            Self::UpnpDisabled => {
                "In the Sonos app, open Settings, Privacy & Security, Connection Security and turn on UPnP."
            }
            Self::TransitionUnavailable => "Choose something to play first.",
            Self::InvalidSeek => "Choose a position inside the track.",
            Self::PlayModeUnsupported => "Play from the queue to use shuffle and repeat.",
            Self::UnsupportedFormat => "Try a different link or file.",
            Self::NotSupported(_) => "Choose another room.",
            Self::ServiceNotLinked { .. } => "Add the service in the Sonos app, then try again.",
            Self::InvalidInput(_) => "Correct it and try again.",
            Self::AssistantNotAllowed(_) => "Change this in WTFSONOS, under Settings, Assistants.",
            Self::Refused { .. } | Self::BadResponse(_) => {
                "Try again. If it keeps happening, restart the speaker."
            }
            Self::Storage(_) => "Check that your disk is not full, then try again.",
            Self::DamagedData(_) => {
                "In WTFSONOS, open Settings, Diagnostics and choose Repair saved data."
            }
            Self::Announcing | Self::Busy => "Try again in a moment.",
            Self::CannotGoBack => {
                "Start the music again where it came from, such as AirPlay, or group the room again."
            }
            Self::NewerData => "Install the latest version of WTFSONOS.",
            Self::PcAudio(_) => "Choose another output, or reconnect this one.",
            Self::AppNotRunning => "Start WTFSONOS, then try again.",
            Self::System(_) => "Try again. If it keeps happening, restart WTFSONOS.",
        }
    }

    /// The speaker did not get the request or did not answer, or the room is not there or busy now.
    /// Nothing is wrong with the request itself, and trying again later can help.
    pub fn may_pass(&self) -> bool {
        matches!(self, Self::RoomNotFound | Self::Announcing | Self::Busy | Self::NoSpeakers)
            || matches!(self.kind(), ErrorKind::Unreachable | ErrorKind::UpnpDisabled)
    }

    /// The speaker may or may not have done what it was asked.
    pub(crate) fn unanswered(&self) -> bool {
        matches!(self, Self::Unreachable | Self::TimedOut(_) | Self::BadResponse(_))
    }

    pub fn report(&self) -> ErrorReport {
        ErrorReport {
            kind: self.kind(),
            message: self.to_string(),
            next_step: self.next_step().to_owned(),
        }
    }
}

/// Commands reject with an [`ErrorReport`].
impl Serialize for Error {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.report().serialize(serializer)
    }
}

/// An error as the interface and MCP clients see it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ErrorReport {
    pub kind: ErrorKind,
    /// What happened.
    pub message: String,
    /// What to do about it.
    pub next_step: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum ErrorKind {
    NotImplemented,
    NoSpeakers,
    NotFound,
    Unreachable,
    UpnpDisabled,
    NotSupported,
    ListChanged,
    ServiceNotLinked,
    InvalidInput,
    AssistantNotAllowed,
    SpeakerError,
    Storage,
    PcAudio,
    System,
}
