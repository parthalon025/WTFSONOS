use crate::{
    controller::SonosController,
    error::{Error, Result},
    store::LastSystem,
    types::System,
};

pub async fn get_cached_system(c: &SonosController) -> Result<Option<System>> {
    Ok(c.store.read::<LastSystem>()?.system.map(|system| System { stale: true, ..system }))
}

pub async fn get_system(_: &SonosController) -> Result<System> {
    Err(Error::NotImplemented("get_system"))
}

pub async fn discover(_: &SonosController) -> Result<System> {
    Err(Error::NotImplemented("discover"))
}

pub async fn add_speaker(_: &SonosController, _address: String) -> Result<System> {
    Err(Error::NotImplemented("add_speaker"))
}

pub async fn remove_speaker(_: &SonosController, _address: String) -> Result<()> {
    Err(Error::NotImplemented("remove_speaker"))
}
