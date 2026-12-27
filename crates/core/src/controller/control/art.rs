use crate::{
    controller::{Art, SonosController},
    error::{Error, Result},
    types::ArtId,
};

pub async fn load_art(_: &SonosController, _art: ArtId) -> Result<Art> {
    Err(Error::NotImplemented("load_art"))
}
