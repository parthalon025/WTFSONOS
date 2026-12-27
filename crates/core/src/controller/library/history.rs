use crate::{
    controller::SonosController,
    error::{Error, Result},
    types::{HistoryEntry, System},
};

pub async fn list_recently_played(_: &SonosController) -> Result<Vec<HistoryEntry>> {
    Err(Error::NotImplemented("list_recently_played"))
}

pub async fn list_recent_searches(_: &SonosController) -> Result<Vec<String>> {
    Err(Error::NotImplemented("list_recent_searches"))
}

pub async fn clear_history(_: &SonosController) -> Result<()> {
    Err(Error::NotImplemented("clear_history"))
}

/// Adds what `system` shows as newly playing to the history.
pub async fn record_played(_: &SonosController, _system: &System) -> Result<()> {
    Err(Error::NotImplemented("record_played"))
}
