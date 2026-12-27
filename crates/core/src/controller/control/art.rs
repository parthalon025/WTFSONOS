//! Album art. Ids come from text a speaker sent, so only images from known speakers are fetched.

use crate::{
    controller::{Art, SonosController},
    error::{Error, Result},
    topology::address_in_url,
    types::{ArtId, PlayerId},
};

/// The only places speakers keep pictures. Nothing else is ever requested for an art id.
const ART_PATHS: [&str; 2] = ["/getaa?", "/img/"];

/// The art of something a speaker described. `art_uri` is its `albumArtURI`. A picture that is not
/// on a speaker cannot be loaded, so the speaker is asked for the art of `track_uri` instead.
pub(crate) fn art_id(art_uri: Option<&str>, track_uri: &str) -> Option<ArtId> {
    let uri = art_uri.map(str::trim).filter(|uri| !uri.is_empty())?;
    if uri.starts_with('/') || address_in_url(uri).is_some() {
        return Some(ArtId(uri.to_owned()));
    }
    if track_uri.is_empty() {
        return None;
    }
    let mut id = "/getaa?s=1&u=".to_owned();
    for byte in track_uri.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
            id.push(char::from(byte));
        } else {
            id.push_str(&format!("%{byte:02x}"));
        }
    }
    Some(ArtId(id))
}

pub async fn load_art(c: &SonosController, art: ArtId) -> Result<Art> {
    let topology = c.household.topology().await?;
    let (players, path): (Vec<PlayerId>, &str) = if art.as_str().starts_with('/') {
        // Any speaker can produce it.
        (topology.rooms().map(|r| r.primary().id.clone()).collect(), art.as_str())
    } else {
        let address = address_in_url(art.as_str()).ok_or(Error::ItemNotFound)?;
        let speaker = topology.players().find(|p| p.address == address);
        let path = art.as_str().trim_start_matches("http://");
        let path = path.find('/').map_or("", |start| &path[start..]);
        (vec![speaker.ok_or(Error::ItemNotFound)?.id.clone()], path)
    };
    let odd = |c: char| c.is_control() || c.is_whitespace();
    if !ART_PATHS.iter().any(|p| path.starts_with(p)) || path.contains(odd) {
        return Err(Error::ItemNotFound);
    }

    let mut failure = Error::ItemNotFound;
    for player in players {
        match c.household.get(&player, path).await {
            Ok((content_type, bytes)) => {
                let kind = content_type.split(';').next().unwrap_or_default().trim().to_lowercase();
                // SVG can carry scripts.
                if !kind.starts_with("image/") || kind.contains("svg") {
                    return Err(Error::ItemNotFound);
                }
                return Ok(Art { content_type: kind, bytes });
            }
            Err(error @ (Error::Unreachable | Error::TimedOut(_))) => failure = error,
            Err(error) => return Err(error),
        }
    }
    Err(failure)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn art_elsewhere_is_asked_from_the_speaker() {
        let id = |uri: &str, track: &str| art_id(Some(uri), track).map(|a| a.0);
        assert_eq!(id("/getaa?s=1&u=a", "t").as_deref(), Some("/getaa?s=1&u=a"));
        let cover = "https://cdn.example.com/cover.jpg";
        assert_eq!(
            id(cover, "x-file-cifs://nas/a b.flac").as_deref(),
            Some("/getaa?s=1&u=x-file-cifs%3a%2f%2fnas%2fa%20b.flac")
        );
        assert_eq!(id(cover, ""), None);
        assert_eq!(art_id(None, "t"), None);
        assert_eq!(id(" ", "t"), None);
    }
}
