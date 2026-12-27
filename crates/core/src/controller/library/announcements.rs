use crate::{
    controller::SonosController,
    error::{Error, Result},
    types::{Announcement, RoomId},
};

pub async fn announce(
    _: &SonosController,
    _rooms: Vec<RoomId>,
    _announcement: Announcement,
    _volume: Option<u8>,
) -> Result<()> {
    Err(Error::NotImplemented("announce"))
}
