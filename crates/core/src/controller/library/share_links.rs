//! Links copied from a music service, sent to the speaker in the form SoCo's ShareLink plugin uses.

use super::{
    items::{self, Playable},
    queue,
};
use crate::{
    controller::SonosController,
    didl::{self, DidlObject},
    error::{Error, Result},
    household::To,
    soap::Service,
    types::{ItemKind, MusicService, PlayMode, RoomId, ShareLink},
};

#[derive(Debug, PartialEq)]
struct Link {
    service: MusicService,
    /// The service's own word for what it is: track, album, playlist, song, episode or show.
    what: &'static str,
    id: String,
}

/// How a speaker wants each kind of link: the address prefix, the metadata id prefix, the class.
fn form(what: &str) -> (&'static str, &'static str, &'static str) {
    const CONTAINER: &str = "x-rincon-cpcontainer:1006206c";
    const PLAYLIST: &str = "object.container.playlistContainer";
    const TRACK: &str = "object.item.audioItem.musicTrack";
    match what {
        "album" => {
            ("x-rincon-cpcontainer:1004206c", "00040000", "object.container.album.musicAlbum")
        }
        "playlist" => (CONTAINER, "1006206c", PLAYLIST),
        "show" => (CONTAINER, "1006206c", PLAYLIST),
        "song" => ("", "10032020", TRACK),
        _ => ("", "00032020", TRACK),
    }
}

fn kind(what: &str) -> ItemKind {
    match what {
        "album" => ItemKind::Album,
        "playlist" => ItemKind::Playlist,
        "show" | "episode" => ItemKind::Show,
        _ => ItemKind::Track,
    }
}

impl MusicService {
    fn name(self) -> &'static str {
        match self {
            Self::Spotify => "Spotify",
            Self::AppleMusic => "Apple Music",
            Self::Tidal => "TIDAL",
            Self::Deezer => "Deezer",
        }
    }

    /// Sonos service types. Spotify has one for the US and one for elsewhere.
    fn types(self) -> &'static [u32] {
        match self {
            Self::Spotify => &[2311, 3079],
            Self::AppleMusic => &[items::APPLE_MUSIC],
            Self::Tidal => &[44551],
            Self::Deezer => &[519],
        }
    }

    fn scheme(self) -> &'static str {
        match self {
            Self::Spotify => "spotify",
            Self::AppleMusic => "",
            Self::Tidal => "tidal",
            Self::Deezer => "deezer",
        }
    }
}

fn unrecognised() -> Error {
    let message = "Paste the full link to a song, album or playlist on Spotify, Apple Music, TIDAL \
                   or Deezer.";
    Error::InvalidInput(message.into())
}

fn parse(url: &str) -> Result<Link> {
    let url = url.trim();
    if url.len() > 2000 {
        return Err(unrecognised());
    }
    if let Some(rest) = url.strip_prefix("spotify:") {
        let parts: Vec<_> = rest.split(':').collect();
        return last_pair(&parts, MusicService::Spotify);
    }
    let rest = url.strip_prefix("https://").or_else(|| url.strip_prefix("http://"));
    let rest = rest.ok_or_else(unrecognised)?;
    let rest = rest.split('#').next().unwrap_or_default();
    let (path, query) = rest.split_once('?').unwrap_or((rest, ""));
    let mut parts: Vec<_> = path.split('/').filter(|p| !p.is_empty()).collect();
    if parts.is_empty() {
        return Err(unrecognised());
    }
    match parts.remove(0) {
        "open.spotify.com" | "play.spotify.com" => last_pair(&parts, MusicService::Spotify),
        "tidal.com" | "www.tidal.com" | "listen.tidal.com" => {
            last_pair(&parts, MusicService::Tidal)
        }
        "deezer.com" | "www.deezer.com" => last_pair(&parts, MusicService::Deezer),
        "music.apple.com" => apple(&parts, query),
        _ => Err(unrecognised()),
    }
}

/// The last "kind/id" in a path, so that a track inside an album is the track.
fn last_pair(parts: &[&str], service: MusicService) -> Result<Link> {
    const SPOTIFY: [&str; 5] = ["track", "album", "playlist", "episode", "show"];
    let known = if service == MusicService::Spotify { &SPOTIFY[..] } else { &SPOTIFY[..3] };
    parts
        .windows(2)
        .rev()
        .find_map(|pair| {
            let what = known.iter().find(|k| **k == pair[0])?;
            let digits_only = service == MusicService::Deezer;
            let valid = is_id(pair[1]) && (!digits_only || is_number(pair[1]));
            valid.then(|| Link { service, what, id: pair[1].to_owned() })
        })
        .ok_or_else(unrecognised)
}

/// `/<country>/album/<name>/<id>?i=<song>`, and the same for `song` and `playlist`.
fn apple(parts: &[&str], query: &str) -> Result<Link> {
    let link = |what, id: &str| Link { service: MusicService::AppleMusic, what, id: id.to_owned() };
    let song = query.split('&').find_map(|pair| pair.strip_prefix("i="));
    match (parts.get(1).copied(), parts.last().copied()) {
        (Some("album"), Some(id)) if is_number(id) => match song {
            Some(song) if is_number(song) => Ok(link("song", song)),
            _ => Ok(link("album", id)),
        },
        (Some("song"), Some(id)) if is_number(id) => Ok(link("song", id)),
        (Some("playlist"), Some(id)) if id.starts_with("pl.") && is_id(id) => {
            Ok(link("playlist", id))
        }
        _ => Err(unrecognised()),
    }
}

fn is_id(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
}

fn is_number(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit())
}

fn playable(link: &Link, service_type: u32) -> Playable {
    let (prefix, key, class) = form(link.what);
    let separator = if link.service.scheme().is_empty() { "" } else { "%3a" };
    let encoded = format!("{}{separator}{}%3a{}", link.service.scheme(), link.what, link.id);
    let metadata = didl::write(&DidlObject {
        id: format!("{key}{encoded}"),
        class: class.to_owned(),
        account: Some(didl::service_account(service_type)),
        ..DidlObject::default()
    });
    Playable {
        uri: format!("{prefix}{encoded}"),
        metadata,
        title: String::new(),
        kind: kind(link.what),
    }
}

/// The types of this service that the household offers. Real speakers may offer services nobody
/// has signed in to, so a refusal when adding also means "not linked".
async fn offered(c: &SonosController, service: MusicService) -> Result<Vec<u32>> {
    let action = "ListAvailableServices";
    let answer = c.household.call(To::Any, Service::MusicServices, action, &[]).await?;
    let listed: Vec<u32> = answer
        .text("AvailableServiceTypeList")?
        .split(',')
        .filter_map(|t| t.trim().parse().ok())
        .collect();
    Ok(service.types().iter().copied().filter(|t| listed.contains(t)).collect())
}

pub async fn inspect_share_link(c: &SonosController, url: String) -> Result<ShareLink> {
    let link = parse(&url)?;
    let offered = !offered(c, link.service).await?.is_empty();
    Ok(ShareLink { service: link.service, kind: kind(link.what), offered })
}

pub async fn play_share_link(
    c: &SonosController,
    room: RoomId,
    url: String,
    mode: PlayMode,
) -> Result<()> {
    let link = parse(&url)?;
    let turn = queue::turn(c, &room).await?;
    let not_linked = || Error::ServiceNotLinked { service: link.service.name().to_owned() };
    for service_type in offered(c, link.service).await? {
        let what = playable(&link, service_type);
        match queue::play(c, &turn, &what, mode).await {
            Err(Error::Refused { action, .. }) if action == "AddURIToQueue" => {}
            Err(Error::UnsupportedFormat) => {}
            other => return other,
        }
    }
    Err(not_linked())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(url: &str) -> (MusicService, &'static str, String) {
        let link = parse(url).unwrap();
        (link.service, link.what, link.id)
    }

    #[test]
    fn links_from_the_four_services_are_recognised() {
        use MusicService::*;
        let cases = [
            ("https://open.spotify.com/track/4uLU6hMC?si=x", Spotify, "track", "4uLU6hMC"),
            ("https://open.spotify.com/intl-de/album/1DFix", Spotify, "album", "1DFix"),
            ("https://open.spotify.com/user/someone/playlist/37i9", Spotify, "playlist", "37i9"),
            ("spotify:episode:512ojh", Spotify, "episode", "512ojh"),
            ("https://open.spotify.com/show/5Cfc#top", Spotify, "show", "5Cfc"),
            (
                "https://music.apple.com/dk/album/name/217502930?i=217503142",
                AppleMusic,
                "song",
                "217503142",
            ),
            ("https://music.apple.com/us/album/name/217502930", AppleMusic, "album", "217502930"),
            ("https://music.apple.com/us/song/name/217503142", AppleMusic, "song", "217503142"),
            (
                "https://music.apple.com/gb/playlist/a-list/pl.u-9N9Lr",
                AppleMusic,
                "playlist",
                "pl.u-9N9Lr",
            ),
            ("https://tidal.com/browse/playlist/1b4e-28ba", Tidal, "playlist", "1b4e-28ba"),
            ("https://listen.tidal.com/album/1/track/2", Tidal, "track", "2"),
            ("https://tidal.com/track/77646168/u", Tidal, "track", "77646168"),
            ("https://www.deezer.com/en/album/302127", Deezer, "album", "302127"),
            ("https://www.deezer.com/track/3135556?utm=1", Deezer, "track", "3135556"),
        ];
        for (url, service, what, id) in cases {
            assert_eq!(found(url), (service, what, id.to_owned()), "{url}");
        }
    }

    #[test]
    fn anything_else_is_refused() {
        for url in [
            "",
            "https://",
            "https://example.com/track/1",
            "https://open.spotify.com.example.com/track/1",
            "https://open.spotify.com/artist/1",
            "https://open.spotify.com/track/a%20b",
            "https://spotify.link/abc",
            "https://music.apple.com/us/artist/name/1",
            "https://www.deezer.com/track/abc",
            "file:///track/1",
        ] {
            assert!(parse(url).is_err(), "{url}");
        }
    }

    #[test]
    fn the_address_and_account_match_the_service() {
        let link = parse("https://open.spotify.com/album/1DFix").unwrap();
        let what = playable(&link, 3079);
        assert_eq!(what.uri, "x-rincon-cpcontainer:1004206cspotify%3aalbum%3a1DFix");
        assert!(what.metadata.contains("SA_RINCON3079_X_#Svc3079-0-Token"));
        let song = parse("https://music.apple.com/us/song/name/9").unwrap();
        assert_eq!(playable(&song, 52231).uri, "song%3a9");
    }
}
