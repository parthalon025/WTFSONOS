//! DIDL-Lite, the XML that describes tracks, stations and folders.

use crate::{
    error::{Error, Result},
    soap::escape,
    types::ArtId,
};

/// The value of the `desc` element for items that need no music service account.
pub const NO_ACCOUNT: &str = "RINCON_AssociatedZPUDN";

/// The class of an entry in the household's favorites.
pub const FAVORITE_CLASS: &str = "object.itemobject.item.sonos-favorite";

/// The service type of TuneIn, whose account element has no token.
const TUNEIN: u32 = 65031;

/// The `desc` value for an item of the music service with this type.
pub fn service_account(service_type: u32) -> String {
    if service_type == TUNEIN {
        format!("SA_RINCON{service_type}_")
    } else {
        format!("SA_RINCON{service_type}_X_#Svc{service_type}-0-Token")
    }
}

/// The account a music service address needs, read from its `sid`. Queue entries often arrive
/// without one. None for addresses that belong to no service.
pub fn account_for(uri: &str) -> Option<String> {
    let query = uri.split_once('?')?.1;
    let sid = query.split('&').find_map(|pair| pair.strip_prefix("sid="))?;
    let sid: u32 = sid.parse().ok()?;
    Some(service_account(sid.checked_mul(256)?.checked_add(7)?))
}

/// The id of the art an `albumArtURI` names, for `load_art`. It is the address as the speaker sent
/// it: a path on any speaker, or a full address.
pub fn art_id(art_uri: Option<&str>) -> Option<ArtId> {
    art_uri.map(str::trim).filter(|uri| !uri.is_empty()).map(ArtId::from)
}

/// One `item` or `container`, as the speaker sent it. All text is unescaped and untrusted.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct DidlObject {
    pub id: String,
    pub parent_id: String,
    pub container: bool,
    pub title: String,
    /// `upnp:class`, for example `object.item.audioItem.musicTrack`.
    pub class: String,
    pub creator: Option<String>,
    pub album: Option<String>,
    /// `upnp:albumArtURI`: a path on the speaker or a full address.
    pub art_uri: Option<String>,
    pub resource: Option<Resource>,
    /// What a radio station says is on now.
    pub stream_content: Option<String>,
    /// For a favorite: the metadata to send when playing it.
    pub resource_metadata: Option<String>,
    pub description: Option<String>,
    /// The account that plays it.
    pub account: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Resource {
    pub uri: String,
    pub protocol_info: String,
    pub duration_seconds: Option<u32>,
}

/// Reads a DIDL-Lite document. Empty text and `NOT_IMPLEMENTED`, which speakers send for "nothing",
/// give an empty list.
pub fn parse(xml: &str) -> Result<Vec<DidlObject>> {
    if xml.trim().is_empty() || xml == "NOT_IMPLEMENTED" {
        return Ok(Vec::new());
    }
    let document = roxmltree::Document::parse(xml)
        .map_err(|e| Error::BadResponse(format!("DIDL-Lite, {e}")))?;
    Ok(document
        .root_element()
        .children()
        .filter(|n| matches!(n.tag_name().name(), "item" | "container"))
        .map(object)
        .collect())
}

fn object(node: roxmltree::Node<'_, '_>) -> DidlObject {
    let child = |name: &str| node.children().find(|n| n.tag_name().name() == name);
    let text = |name: &str| {
        child(name).and_then(|n| n.text()).filter(|t| !t.trim().is_empty()).map(str::to_owned)
    };
    DidlObject {
        id: node.attribute("id").unwrap_or_default().to_owned(),
        parent_id: node.attribute("parentID").unwrap_or_default().to_owned(),
        container: node.tag_name().name() == "container",
        title: text("title").unwrap_or_default(),
        class: text("class").unwrap_or_default(),
        creator: text("creator"),
        album: text("album"),
        art_uri: text("albumArtURI"),
        resource: child("res").map(|res| Resource {
            uri: res.text().unwrap_or_default().to_owned(),
            protocol_info: res.attribute("protocolInfo").unwrap_or_default().to_owned(),
            duration_seconds: res.attribute("duration").and_then(parse_time),
        }),
        stream_content: text("streamContent"),
        resource_metadata: text("resMD"),
        description: text("description"),
        account: text("desc"),
    }
}

/// Writes one object, for `CurrentURIMetaData`, `EnqueuedURIMetaData` and `CreateObject`.
pub fn write(object: &DidlObject) -> String {
    let element = |name: &str, value: &Option<String>| {
        value.as_ref().map_or_else(String::new, |v| format!("<{name}>{}</{name}>", escape(v)))
    };
    let tag = if object.container { "container" } else { "item" };
    let resource = object.resource.as_ref().map_or_else(String::new, |r| {
        let (info, uri) = (escape(&r.protocol_info), escape(&r.uri));
        format!("<res protocolInfo=\"{info}\">{uri}</res>")
    });
    let account = object.account.as_ref().map_or_else(String::new, |account| {
        format!(
            "<desc id=\"cdudn\" nameSpace=\"urn:schemas-rinconnetworks-com:metadata-1-0/\">{}</desc>",
            escape(account)
        )
    });
    // Speakers only list a favorite that says how it is to be opened.
    let favorite = if object.class == FAVORITE_CLASS {
        "<r:type>instantPlay</r:type><r:ordinal>0</r:ordinal>"
    } else {
        ""
    };
    [
        concat!(
            r#"<DIDL-Lite xmlns:dc="http://purl.org/dc/elements/1.1/" "#,
            r#"xmlns:upnp="urn:schemas-upnp-org:metadata-1-0/upnp/" "#,
            r#"xmlns:r="urn:schemas-rinconnetworks-com:metadata-1-0/" "#,
            r#"xmlns="urn:schemas-upnp-org:metadata-1-0/DIDL-Lite/">"#
        )
        .to_owned(),
        format!(
            "<{tag} id=\"{}\" parentID=\"{}\" restricted=\"true\">",
            escape(&object.id),
            escape(&object.parent_id)
        ),
        format!("<dc:title>{}</dc:title>", escape(&object.title)),
        element("dc:creator", &object.creator),
        element("upnp:album", &object.album),
        format!("<upnp:class>{}</upnp:class>", escape(&object.class)),
        element("upnp:albumArtURI", &object.art_uri),
        resource,
        element("r:description", &object.description),
        element("r:resMD", &object.resource_metadata),
        favorite.to_owned(),
        account,
        format!("</{tag}></DIDL-Lite>"),
    ]
    .concat()
}

/// `H:MM:SS`, with optional fractions, to seconds. `NOT_IMPLEMENTED` gives `None`.
pub fn parse_time(text: &str) -> Option<u32> {
    let mut parts = text.trim().split(':');
    let hours: u32 = parts.next()?.parse().ok()?;
    let minutes: u32 = parts.next()?.parse().ok()?;
    let seconds: u32 = parts.next()?.split('.').next()?.parse().ok()?;
    if parts.next().is_some() || minutes > 59 || seconds > 59 {
        return None;
    }
    hours.checked_mul(3600)?.checked_add(minutes * 60 + seconds)
}

/// Seconds to `HH:MM:SS`.
pub fn format_time(seconds: u32) -> String {
    format!("{:02}:{:02}:{:02}", seconds / 3600, seconds / 60 % 60, seconds % 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_written_reads_back_the_same() {
        let favorite = DidlObject {
            id: "FV:2/1".into(),
            parent_id: "FV:2".into(),
            title: "Rock & <Roll> \"Mix\"".into(),
            class: "object.itemobject.item.sonos-favorite".into(),
            creator: Some("Someone".into()),
            album: Some("A \u{2014} B".into()),
            art_uri: Some("/getaa?s=1&u=x%26y".into()),
            resource: Some(Resource {
                uri: "x-file-cifs://nas/a&b.flac".into(),
                protocol_info: "x-file-cifs:*:audio/flac:*".into(),
                duration_seconds: None,
            }),
            resource_metadata: Some(write(&DidlObject {
                title: "inner".into(),
                ..Default::default()
            })),
            description: Some("Playlist".into()),
            account: Some(NO_ACCOUNT.into()),
            ..Default::default()
        };
        assert_eq!(parse(&write(&favorite)).unwrap(), [favorite]);
    }

    #[test]
    fn nothing_is_an_empty_list_and_garbage_is_an_error() {
        assert_eq!(parse("").unwrap(), []);
        assert_eq!(parse("NOT_IMPLEMENTED").unwrap(), []);
        assert!(parse("<DIDL-Lite").is_err());
    }

    #[test]
    fn a_service_address_names_its_account() {
        let spotify = account_for("x-sonos-spotify:track?sid=9&flags=8224&sn=1");
        assert_eq!(spotify.as_deref(), Some("SA_RINCON2311_X_#Svc2311-0-Token"));
        let tunein = account_for("x-sonosapi-stream:s1?sid=254");
        assert_eq!(tunein.as_deref(), Some("SA_RINCON65031_"));
        assert_eq!(account_for("x-file-cifs://nas/a.flac"), None);
        assert_eq!(account_for("x-sonos-spotify:track?sid=4294967295"), None);
    }

    #[test]
    fn empty_art_is_no_art() {
        assert_eq!(art_id(Some(" ")), None);
        assert_eq!(art_id(Some("/getaa?s=1")), Some(ArtId::from("/getaa?s=1")));
    }

    #[test]
    fn times_convert_both_ways() {
        assert_eq!(parse_time("0:03:25"), Some(205));
        assert_eq!(parse_time("1:00:00.500"), Some(3600));
        assert_eq!(parse_time("NOT_IMPLEMENTED"), None);
        assert_eq!(parse_time("0:99:00"), None);
        assert_eq!(format_time(3725), "01:02:05");
    }
}
