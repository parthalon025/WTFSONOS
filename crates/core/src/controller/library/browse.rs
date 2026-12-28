use super::{history, items, playlists};
use crate::{
    controller::SonosController,
    didl::DidlObject,
    error::{Error, Result},
    household::To,
    soap::Service,
    types::{
        IndexEntry, Item, ItemId, ItemKind, ItemPage, LibraryCategory, LibraryShare, LibraryStatus,
    },
};

const TOP: &str = "A:";
const SHARES: &str = "S:";

fn row(object: &DidlObject) -> Item {
    let item = items::item(object, object.id.clone());
    if items::is_category(&object.id) {
        Item { kind: ItemKind::Folder, playable: false, container: true, ..item }
    } else {
        // A folder without an address of its own can still be played whole.
        let playable = item.playable || object.container;
        Item { playable, container: object.container, ..item }
    }
}

async fn page(c: &SonosController, id: &str, offset: u32, limit: u32) -> Result<ItemPage> {
    let page = items::browse(c, To::Any, id, offset, limit).await?;
    let items = page.objects.iter().map(row).collect();
    Ok(ItemPage { items, offset, total: page.total, update_id: page.update_id })
}

fn checked(container: &ItemId) -> Result<&str> {
    let id = container.as_str();
    if items::is_library(id) { Ok(id) } else { Err(Error::ItemNotFound) }
}

pub async fn browse_library(
    c: &SonosController,
    container: Option<ItemId>,
    offset: u32,
    limit: u32,
) -> Result<ItemPage> {
    let id = container.as_ref().map_or(Ok(TOP), checked)?;
    page(c, id, offset, limit).await
}

/// Everything but letters and digits as `%XX`, as the library's ids are written.
fn percent_encode(text: &str) -> String {
    text.bytes()
        .map(|b| match b {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                char::from(b).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}

pub async fn search_library(
    c: &SonosController,
    category: LibraryCategory,
    query: String,
    offset: u32,
    limit: u32,
) -> Result<ItemPage> {
    let words = query.trim();
    if words.is_empty() || words.chars().count() > 128 {
        return Err(Error::InvalidInput("Enter up to 128 characters to search for.".into()));
    }
    let category = match category {
        LibraryCategory::Artists => "A:ARTIST",
        LibraryCategory::AlbumArtists => "A:ALBUMARTIST",
        LibraryCategory::Albums => "A:ALBUM",
        LibraryCategory::Genres => "A:GENRE",
        LibraryCategory::Composers => "A:COMPOSER",
        LibraryCategory::Tracks => "A:TRACKS",
        LibraryCategory::Playlists => "A:PLAYLISTS",
    };
    // Turning pages is not a new search.
    if offset == 0 {
        super::or_warn("the search is not remembered", history::record_search(c, words));
    }
    match page(c, &format!("{category}:{}", percent_encode(words)), offset, limit).await {
        // Speakers may answer "no such folder" for a search without matches.
        Err(Error::ItemNotFound) => Ok(ItemPage { offset, ..ItemPage::default() }),
        other => other,
    }
}

pub async fn get_library_index(c: &SonosController, container: ItemId) -> Result<Vec<IndexEntry>> {
    let args = [("ObjectID", checked(&container)?)];
    let action = "GetAllPrefixLocations";
    let answer = c.household.call(To::Any, Service::ContentDirectory, action, &args).await?;
    // "A,0,B,12": letters and the places where they start.
    let fields: Vec<_> = answer.text("PrefixAndIndexCSV")?.split(',').collect();
    Ok(fields
        .chunks_exact(2)
        .filter_map(|pair| {
            Some(IndexEntry { label: pair[0].to_owned(), offset: pair[1].parse().ok()? })
        })
        .collect())
}

pub async fn get_library_status(c: &SonosController) -> Result<LibraryStatus> {
    let action = "GetShareIndexInProgress";
    let answer = c.household.call(To::Any, Service::ContentDirectory, action, &[]).await?;
    let shares = items::browse_all(c, SHARES)
        .await?
        .into_iter()
        .map(|o| LibraryShare { id: ItemId(o.id), path: o.title })
        .collect();
    Ok(LibraryStatus { indexing: answer.flag("IsIndexing")?, shares })
}

pub async fn reindex_library(c: &SonosController) -> Result<()> {
    let args = [("AlbumArtistDisplayOption", "")];
    c.household.call(To::Any, Service::ContentDirectory, "RefreshShareIndex", &args).await?;
    Ok(())
}

pub async fn remove_library_share(c: &SonosController, share: ItemId) -> Result<()> {
    // Only the folders listed as shares, never a folder inside one.
    let id = items::find(c, SHARES, share.as_str()).await?.id;
    playlists::destroy(c, &id).await
}
