//! ContentDirectory and MusicServices.

use super::{Answer, INVALID_ACTION, INVALID_ARGS, bit, queue::renumber};
use crate::{
    Request,
    state::{Entry, Household, Unlisted, didl},
};

const NO_SUCH_OBJECT: u16 = 701;

pub(super) fn control(h: &mut Household, r: &Request) -> Answer {
    match r.action.as_str() {
        "Browse" => browse(h, r),
        "CreateObject" => create(h, r),
        "DestroyObject" => {
            let id = r.need("ObjectID")?;
            let entry = h
                .entries
                .iter()
                .find(|e| e.id == id && ["SQ:", "FV:2", "R:0/0", "S:"].contains(&e.parent.as_str()))
                .cloned()
                .ok_or(NO_SUCH_OBJECT)?;
            let parent = entry.parent.clone();
            if parent == "FV:2" {
                unlisted(h, entry, true);
            }
            h.entries.retain(|e| e.id != id && e.parent != id);
            if parent == "R:0/0" {
                renumber(h, &parent);
            }
            h.update_id += 1;
            Ok(vec![])
        }
        "UpdateObject" => {
            let id = r.need("ObjectID")?;
            let (current, new) = (r.need("CurrentTagValue")?, r.need("NewTagValue")?);
            let title = |tag: &str| {
                let inner = tag.strip_prefix("<dc:title>")?.strip_suffix("</dc:title>")?;
                let xml = format!("<t>{inner}</t>");
                let document = roxmltree::Document::parse(&xml).ok()?;
                Some(document.root_element().text().unwrap_or_default().to_owned())
            };
            let (current, new) =
                (title(current).ok_or(INVALID_ARGS)?, title(new).ok_or(INVALID_ARGS)?);
            let entry = h.entries.iter_mut().find(|e| e.id == id).ok_or(NO_SUCH_OBJECT)?;
            if entry.title != current {
                return Err(702);
            }
            entry.title = new;
            h.update_id += 1;
            Ok(vec![])
        }
        "GetAllPrefixLocations" => {
            let children = children(h, &r.player, r.need("ObjectID")?);
            let mut prefixes: Vec<(char, usize)> = Vec::new();
            for (index, entry) in children.iter().enumerate() {
                let letter = entry.title.chars().next().unwrap_or('#').to_ascii_uppercase();
                if prefixes.last().is_none_or(|(l, _)| *l != letter) {
                    prefixes.push((letter, index));
                }
            }
            let list: Vec<_> = prefixes.iter().map(|(l, i)| format!("{l},{i}")).collect();
            Ok(vec![
                ("TotalPrefixes", prefixes.len().to_string()),
                ("PrefixAndIndexCSV", list.join(",")),
                ("UpdateID", h.update_id.to_string()),
            ])
        }
        "RefreshShareIndex" => {
            r.need("AlbumArtistDisplayOption")?;
            h.indexing = true;
            Ok(vec![])
        }
        "GetShareIndexInProgress" => Ok(vec![("IsIndexing", bit(h.indexing))]),
        "ListAvailableServices" => Ok(vec![
            (
                "AvailableServiceDescriptorList",
                "<Services SchemaVersion=\"1\"><Service Id=\"9\" Name=\"Spotify\" Version=\"1.1\" Uri=\"http://example.com\" SecureUri=\"https://example.com\" ContainerType=\"MService\" Capabilities=\"0\"><Policy Auth=\"AppLink\" PollInterval=\"30\"/></Service></Services>"
                    .to_owned(),
            ),
            ("AvailableServiceTypeList", "2311".to_owned()),
            ("AvailableServiceListVersion", "RINCON_FAKE:1".to_owned()),
        ]),
        _ => Err(INVALID_ACTION),
    }
}

const LONGEST_ANSWER: usize = 1000;

fn browse(h: &mut Household, r: &Request) -> Answer {
    let id = r.need("ObjectID")?;
    let start: usize = r.number("StartingIndex")?;
    let count: usize = r.number("RequestedCount")?;
    r.need("Filter")?;
    r.need("SortCriteria")?;
    let update_id = if id == "Q:0" { h.player(&r.player).queue_update_id } else { h.update_id };
    let (page, total) = match r.need("BrowseFlag")? {
        "BrowseMetadata" => {
            let queue = h.player(&r.player).queue.iter();
            let entry = h.entries.iter().chain(queue).find(|e| e.id == id);
            (vec![entry.ok_or(NO_SUCH_OBJECT)?.clone()], 1)
        }
        "BrowseDirectChildren" => {
            let known = ["Q:0", "SQ:", "FV:2", "R:0/0", "A:", "S:"].contains(&id)
                || h.entries.iter().any(|e| e.id == id)
                || search(id).is_some();
            if !known {
                return Err(NO_SUCH_OBJECT);
            }
            let all = if id == "FV:2" { favorites(h) } else { children(h, &r.player, id) };
            let total = all.len();
            // A real player reads 0 as "as many as possible", and never returns more than this.
            let count = if count == 0 { LONGEST_ANSWER } else { count.min(LONGEST_ANSWER) };
            (all.into_iter().skip(start).take(count).collect(), total)
        }
        _ => return Err(INVALID_ARGS),
    };
    let page: Vec<&Entry> = page.iter().collect();
    Ok(vec![
        ("Result", didl(&page)),
        ("NumberReturned", page.len().to_string()),
        ("TotalMatches", total.to_string()),
        ("UpdateID", update_id.to_string()),
    ])
}

/// `A:TRACKS:words` searches one category.
fn search(id: &str) -> Option<(&str, String)> {
    let end = id.strip_prefix("A:")?.find(':')? + 2;
    let words = decode(&id[end + 1..]).to_lowercase();
    Some((&id[..end], words))
}

/// Undoes `%XX` escapes.
fn decode(text: &str) -> String {
    let mut bytes = Vec::with_capacity(text.len());
    let mut rest = text.as_bytes();
    while let Some((&first, mut after)) = rest.split_first() {
        let hex = after.get(..2).and_then(|h| std::str::from_utf8(h).ok());
        match hex.and_then(|h| u8::from_str_radix(h, 16).ok()).filter(|_| first == b'%') {
            Some(byte) => {
                bytes.push(byte);
                after = &after[2..];
            }
            None => bytes.push(first),
        }
        rest = after;
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

fn children(h: &Household, player: &str, id: &str) -> Vec<Entry> {
    if id == "Q:0" {
        let queue = h.player(player).queue.iter().enumerate();
        return queue
            .map(|(i, e)| Entry {
                id: format!("Q:0/{}", i + 1),
                parent: "Q:0".to_owned(),
                ..e.clone()
            })
            .collect();
    }
    let (parent, words) = search(id).unwrap_or((id, String::new()));
    h.entries
        .iter()
        .filter(|e| e.parent == parent && e.title.to_lowercase().contains(&words))
        .cloned()
        .collect()
}

fn create(h: &mut Household, r: &Request) -> Answer {
    let container = r.need("ContainerID")?.to_owned();
    if !["FV:2", "R:0/0"].contains(&container.as_str()) {
        return Err(NO_SUCH_OBJECT);
    }
    let elements = r.need("Elements")?;
    let document = roxmltree::Document::parse(elements).map_err(|_| INVALID_ARGS)?;
    let text = |name: &str| {
        let node = document.descendants().find(|n| n.tag_name().name() == name)?;
        node.text().map(str::to_owned)
    };
    // A favorite, in the shape that real speakers accepted.
    if container == "FV:2" {
        let item = document.root_element().first_element_child().ok_or(INVALID_ARGS)?;
        let attribute = |name: &str| item.attribute(name);
        let shaped = item.tag_name().name() == "item"
            && attribute("parentID") == Some("FV:2")
            && attribute("restricted") == Some("false")
            && text("type").as_deref() == Some("instantPlay")
            && text("ordinal").is_some()
            && text("description").is_some()
            && text("resMD").is_some_and(|inner| inner.contains("<item "));
        if !shaped {
            return Err(INVALID_ARGS);
        }
    }
    let entry = Entry {
        id: format!("{container}/{}", h.new_id()),
        parent: container,
        title: text("title").ok_or(INVALID_ARGS)?,
        class: text("class").ok_or(INVALID_ARGS)?,
        uri: Some(text("res").ok_or(INVALID_ARGS)?),
        metadata: text("resMD"),
        description: text("description"),
        ..Entry::default()
    };
    let answer = vec![("ObjectID", entry.id.clone()), ("Result", didl(&[&entry]))];
    if entry.parent == "FV:2" {
        unlisted(h, entry.clone(), false);
    }
    h.entries.push(entry);
    h.update_id += 1;
    Ok(answer)
}

fn unlisted(h: &mut Household, entry: Entry, removed: bool) {
    h.unlisted.retain(|u| u.entry.id != entry.id);
    if h.favorite_lag > 0 {
        h.unlisted.push(Unlisted { entry, removed, reads_left: h.favorite_lag });
    }
}

/// The favorites as the speaker lists them, which lags behind what it holds.
fn favorites(h: &mut Household) -> Vec<Entry> {
    let mut listed = children(h, "", "FV:2");
    for change in &h.unlisted {
        if change.removed {
            listed.push(change.entry.clone());
        } else {
            listed.retain(|e| e.id != change.entry.id);
        }
    }
    for change in &mut h.unlisted {
        change.reads_left -= 1;
    }
    h.unlisted.retain(|change| change.reads_left > 0);
    listed
}
