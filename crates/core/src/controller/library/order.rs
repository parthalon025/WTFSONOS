//! Finds what an addition put into a queue, and the moves that bring it together. It only compares
//! lists of songs and sends nothing.
//!
//! In shuffle mode a speaker scatters what it is given and does not say where. The songs that were
//! there keep their order, so they are matched as a sequence, on both sides of the current song.
//! Where that leaves a choice between copies of a song, each choice gives the same queue.

use std::{cmp::Reverse, ops::Range};

use crate::types::QueuePlace;

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Mark {
    /// Was there before, or was added and has played.
    Old,
    /// The song the queue is at.
    Current,
    New,
}

/// Marks each song of `after`, which is `before` and an addition. `place` is where `before` was, and
/// `now` where `after` is, if the speaker plays it. None when it cannot be so: something else changed
/// the queue too.
pub(super) fn compare(
    before: &[String],
    after: &[String],
    place: Option<usize>,
    now: Option<usize>,
) -> Option<Vec<Mark>> {
    // While the queue does not play, only its songs tell where it is.
    let now = match (now, place) {
        (None, Some(place)) => Some(*follow(before.iter(), after, 0..after.len()).get(place)?),
        (now, _) => now,
    };
    // As close to the start as possible ahead of the current song, and as close to the end as
    // possible behind it: that leaves the new ones next to it, where they are wanted.
    let ahead = follow(before.iter(), after, 0..now.unwrap_or(0));
    let behind =
        follow(before.iter().rev(), after, (now.map_or(0, |now| now + 1)..after.len()).rev());
    let is_current = |&old: &usize| {
        let rest = before.len() - old - 1;
        now.is_some_and(|now| before[old] == after[now])
            && old <= ahead.len()
            && rest <= behind.len()
    };
    let current = (0..before.len()).filter(is_current);
    let (first, rest) = match current.min_by_key(|old| old.abs_diff(place.unwrap_or(0))) {
        Some(old) => (old, before.len() - old - 1),
        // It went on to one of the new songs.
        None if ahead.len() + behind.len() >= before.len() => {
            (ahead.len(), before.len() - ahead.len())
        }
        None => return None,
    };
    let mut marks = vec![Mark::New; after.len()];
    for &old in ahead[..first].iter().chain(&behind[..rest]) {
        marks[old] = Mark::Old;
    }
    if let Some(now) = now {
        marks[now] = Mark::Current;
    }
    Some(marks)
}

/// Where the songs of `old` are among those `places` of `list`, in this order, up to the first that
/// is missing.
fn follow<'a>(
    old: impl Iterator<Item = &'a String>,
    list: &[String],
    places: impl Iterator<Item = usize>,
) -> Vec<usize> {
    let mut old = old.peekable();
    places.filter(|&place| old.next_if(|song| **song == list[place]).is_some()).collect()
}

/// Whether all of `before` is still there, in the same order, whatever was added between.
pub(super) fn holds(after: &[String], before: &[String]) -> bool {
    follow(before.iter(), after, 0..after.len()).len() == before.len()
}

pub(super) fn current(marks: &[Mark]) -> Option<usize> {
    marks.iter().position(|&mark| mark == Mark::Current)
}

/// The next move on the way to all new songs right behind the current one, or at the top when there
/// is none: these songs, to before that place. Each goes only as far as the next new ones, and they
/// go on together.
pub(super) fn next_move(marks: &[Mark]) -> Option<(Range<usize>, usize)> {
    let new = |mark: &Mark| *mark == Mark::New;
    let start = current(marks).map_or(0, |current| current + 1);
    if let Some(last) = marks[start..].iter().rposition(new) {
        let end = start + last + 1;
        let first =
            marks[start..end].iter().rposition(|m| !new(m)).map_or(start, |i| start + i + 1);
        if first > start {
            let to = marks[start..first].iter().rposition(new).map_or(start, |i| start + i + 1);
            return Some((first..end, to));
        }
    }
    let first = marks[..start].iter().position(new)?;
    let end = first + marks[first..].iter().take_while(|m| new(m)).count();
    // Behind those that are there already: the first of them can begin to play at any moment.
    let there = start + marks[start..].iter().take_while(|m| new(m)).count();
    let to = marks[end..start].iter().position(new).map_or(there, |i| end + i);
    Some((first..end, to))
}

/// Moves these entries to before another place, as a speaker does.
pub(super) fn shift<T>(list: &mut [T], from: Range<usize>, before: usize) {
    let count = from.len();
    if before > from.end {
        list[from.start..before].rotate_left(count);
    } else if before < from.start {
        list[before..from.end].rotate_right(count);
    }
}

/// Describes the 0-based `index` of a queue, to find it again later.
pub(super) fn note(songs: &[String], index: usize) -> Option<QueuePlace> {
    Some(QueuePlace {
        track: u32::try_from(index).ok()?.checked_add(1)?,
        song: songs.get(index)?.clone(),
        previous: index.checked_sub(1).map(|previous| songs[previous].clone()),
        next: songs.get(index + 1).cloned(),
    })
}

/// Where that song is by now, 0-based. Of several copies, the one with the same neighbours, and then
/// the nearest.
pub(super) fn find(songs: &[String], place: &QueuePlace) -> Option<usize> {
    let neighbours = |index: usize| {
        let previous = index.checked_sub(1).map(|previous| &songs[previous]);
        usize::from(previous == place.previous.as_ref())
            + usize::from(songs.get(index + 1) == place.next.as_ref())
    };
    let far = |index: usize| (index + 1).abs_diff(usize::try_from(place.track).unwrap_or(0));
    (0..songs.len())
        .filter(|&index| songs[index] == place.song)
        .max_by_key(|&index| (neighbours(index), Reverse(far(index))))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn songs(text: &str) -> Vec<String> {
        text.chars().map(String::from).collect()
    }

    fn marked(before: &str, after: &str, place: usize, now: Option<usize>) -> Option<String> {
        let marks = compare(&songs(before), &songs(after), Some(place), now)?;
        let shown = |mark: &Mark| match mark {
            Mark::Old => '.',
            Mark::Current => '*',
            Mark::New => '+',
        };
        Some(marks.iter().map(shown).collect())
    }

    #[test]
    fn what_was_added_is_told_from_what_was_there() {
        let playing = |before, after, place, now| marked(before, after, place, Some(now));
        assert_eq!(playing("abc", "axbyc", 1, 2).as_deref(), Some(".+*+."));
        // The current song is an old one, whatever copy of it comes first.
        assert_eq!(playing("abc", "cabc", 2, 3).as_deref(), Some("+..*"));
        assert_eq!(playing("abcab", "aabcab", 0, 1).as_deref(), Some("+*...."));
        // The new ones keep their own order when they came as one.
        assert_eq!(playing("xab", "xacab", 0, 0).as_deref(), Some("*++.."));
        // The song ended, and the next old one or a new one plays.
        assert_eq!(playing("abc", "abxc", 1, 3).as_deref(), Some("..+*"));
        assert_eq!(playing("abc", "abxcx", 1, 2).as_deref(), Some("..*.+"));
        // Behind the radio only the songs tell.
        assert_eq!(marked("abac", "xabxac", 2, None).as_deref(), Some("+..+*."));
        // Something else changed the queue too.
        assert_eq!(playing("abc", "abdx", 1, 1), None);
        assert_eq!(playing("abc", "bcxa", 1, 0), None);
        assert_eq!(marked("abc", "axbd", 1, None), None);
    }

    /// Every way to scatter two songs over queues with copies, with every current song.
    #[test]
    fn the_moves_leave_the_old_order_and_the_new_songs_behind_the_current_one() {
        for old in ["a", "ab", "aa", "aba", "abab", "aabba", "abcde"] {
            for (first, second) in [('a', 'b'), ('a', 'a'), ('x', 'y'), ('b', 'x')] {
                for one in 0..=old.len() {
                    for two in 0..=old.len() + 1 {
                        for place in 0..old.len() {
                            for playing in [true, false] {
                                scatter(old, [(one, first), (two, second)], place, playing);
                            }
                        }
                    }
                }
            }
        }
    }

    fn scatter(old: &str, added: [(usize, char); 2], place: usize, playing: bool) {
        let (mut after, mut now) = (old.to_owned(), place);
        for (at, song) in added {
            after.insert(at, song);
            now += usize::from(at <= now);
        }
        let mut queue = songs(&after);
        let found = compare(&songs(old), &queue, Some(place), playing.then_some(now));
        let mut marks = found.unwrap_or_else(|| panic!("{old} {after}"));
        let mut moves = 0;
        while let Some((from, to)) = next_move(&marks) {
            shift(&mut queue, from.clone(), to);
            shift(&mut marks, from, to);
            moves += 1;
            assert!(moves <= 2, "{old} {after}");
        }
        assert_eq!(current(&marks), Some(place), "{old} {after}");
        let mut block: Vec<_> = queue.drain(place + 1..place + 3).collect();
        block.sort();
        let mut wanted = songs(&added.map(|(_, song)| song).iter().collect::<String>());
        wanted.sort();
        assert_eq!((queue, block), (songs(old), wanted), "{old} {after} {place}");
    }

    #[test]
    fn a_song_is_found_again_by_its_neighbours() {
        let find_in = |after: &str, before: &str, index| {
            find(&songs(after), &note(&songs(before), index).unwrap())
        };
        assert_eq!(find_in("abcad", "abcad", 3), Some(3));
        assert_eq!(find_in("xyabcad", "abcad", 3), Some(5));
        assert_eq!(find_in("bcad", "abcad", 3), Some(2));
        assert_eq!(find_in("bcd", "abcad", 3), None);
        assert_eq!(note(&songs("ab"), 2), None);
    }
}
