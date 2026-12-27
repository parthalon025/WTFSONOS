use super::{ArtId, ItemId, contract};

contract! {
    /// One page of anything listable.
    #[derive(Default)]
    pub struct ItemPage {
        pub items: Vec<Item>,
        /// 0-based index of the first item.
        pub offset: u32,
        /// Number of items in the whole list.
        pub total: u32,
        /// Pass it back when editing, so an edit of a changed list is refused.
        pub update_id: u32,
    }

    /// Something to play, open or both. Titles are untrusted text.
    pub struct Item {
        pub id: ItemId,
        pub kind: ItemKind,
        pub title: String,
        /// Artist, owner or description.
        pub subtitle: Option<String>,
        pub album: Option<String>,
        pub art: Option<ArtId>,
        pub duration_seconds: Option<u32>,
        pub playable: bool,
        /// True when `browse_library` or `get_playlist` can list what is inside.
        pub container: bool,
        /// True when `add_favorite` takes it: a Sonos playlist, or a song from Apple Music.
        #[serde(default)]
        pub favoritable: bool,
    }

    /// What saving the queue gave. Real speakers can leave songs out of the playlist.
    pub struct SavedQueue {
        pub playlist: Item,
        /// Songs in the queue.
        pub queued: u32,
        /// Songs in the playlist. Null when that could not be read.
        pub saved: Option<u32>,
    }

    #[derive(Copy, Eq)]
    pub enum ItemKind {
        Track,
        Album,
        Artist,
        Genre,
        Composer,
        Playlist,
        Station,
        Show,
        Folder,
        Other,
    }

    #[derive(Copy, Eq)]
    pub enum PlayMode {
        /// Replace the queue and play now.
        Replace,
        /// Play after the current track.
        Next,
        /// Add to the end of the queue.
        Add,
    }

    #[derive(Copy, Eq)]
    pub enum LibraryCategory {
        Artists,
        AlbumArtists,
        Albums,
        Genres,
        Composers,
        Tracks,
        Playlists,
    }

    /// A letter to jump to in a long library list.
    #[derive(Eq)]
    pub struct IndexEntry {
        pub label: String,
        pub offset: u32,
    }

    #[derive(Default)]
    pub struct LibraryStatus {
        pub indexing: bool,
        pub shares: Vec<LibraryShare>,
    }

    #[derive(Eq)]
    pub struct LibraryShare {
        pub id: ItemId,
        pub path: String,
    }

    #[derive(Copy, Eq)]
    pub enum MusicService {
        Spotify,
        AppleMusic,
        Tidal,
        Deezer,
    }

    /// What a pasted link points at.
    #[derive(Eq)]
    pub struct ShareLink {
        pub service: MusicService,
        pub kind: ItemKind,
        /// False when the Sonos system does not offer the service at all. True does not mean that
        /// somebody signed in to it: only playing shows that.
        pub offered: bool,
    }

    /// Something played recently. Kept only on this PC.
    pub struct HistoryEntry {
        /// Works with `play_item`.
        pub item: Item,
        /// Seconds since 1970, UTC.
        #[ts(type = "number")]
        pub played_at: u64,
    }
}
