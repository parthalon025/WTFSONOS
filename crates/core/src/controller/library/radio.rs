use super::{items, playlists};
use crate::{
    controller::SonosController,
    didl::{self, DidlObject, Resource},
    error::{Error, Result},
    household::To,
    soap::Service,
    types::{Item, ItemId},
};

const LIST: &str = "R:0/0";

pub async fn list_radio_stations(c: &SonosController) -> Result<Vec<Item>> {
    let objects = items::browse_all(c, LIST).await?;
    Ok(objects.iter().map(|o| items::item(o, o.id.clone())).collect())
}

/// Speakers play an internet stream under their own scheme.
fn stream_address(url: &str) -> Result<String> {
    let url = url.trim();
    let rest = url.strip_prefix("http://").or_else(|| url.strip_prefix("https://"));
    let valid = rest.is_some_and(|rest| !rest.is_empty() && !rest.starts_with('/'))
        && url.len() <= 2000
        && !url.chars().any(|c| c.is_whitespace() || c.is_control());
    match rest {
        Some(rest) if valid => Ok(format!("x-rincon-mp3radio://{rest}")),
        _ => Err(Error::InvalidInput("Enter the http or https address of a stream.".into())),
    }
}

pub async fn add_radio_station(c: &SonosController, title: String, url: String) -> Result<()> {
    let elements = didl::write(&DidlObject {
        parent_id: LIST.to_owned(),
        title: items::name(&title)?.to_owned(),
        class: "object.item.audioItem.audioBroadcast".to_owned(),
        resource: Some(Resource {
            uri: stream_address(&url)?,
            protocol_info: "x-rincon-mp3radio:*:*:*".to_owned(),
            duration_seconds: None,
        }),
        ..DidlObject::default()
    });
    let args = [("ContainerID", LIST), ("Elements", elements.as_str())];
    c.household.call(To::Any, Service::ContentDirectory, "CreateObject", &args).await?;
    Ok(())
}

pub async fn remove_radio_station(c: &SonosController, item: ItemId) -> Result<()> {
    if !item.as_str().starts_with("R:0/0/") {
        return Err(Error::ItemNotFound);
    }
    playlists::destroy(c, item.as_str()).await
}
