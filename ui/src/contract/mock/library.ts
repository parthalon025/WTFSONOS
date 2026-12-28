// The `library` commands of the contract.
import type { CommandName } from '../backend';
import type { Clock, Item, LibraryCategory, MusicService, PlayMode } from '../bindings';
import * as data from './data';
import { type Handlers, type MockHousehold, checkName, fail, move, notFound, page } from './state';

type Names = Extract<
  CommandName,
  | 'get_queue'
  | 'play_item'
  | 'play_queue_position'
  | 'remove_from_queue'
  | 'move_in_queue'
  | 'clear_queue'
  | 'save_queue_as_playlist'
  | 'list_playlists'
  | 'get_playlist'
  | 'create_playlist'
  | 'add_to_playlist'
  | 'remove_from_playlist'
  | 'move_in_playlist'
  | 'rename_playlist'
  | 'delete_playlist'
  | 'list_favorites'
  | 'add_favorite'
  | 'add_playing_to_favorites'
  | 'remove_favorite'
  | 'set_favorite_order'
  | 'list_radio_stations'
  | 'add_radio_station'
  | 'remove_radio_station'
  | 'browse_library'
  | 'search_library'
  | 'get_library_index'
  | 'get_library_status'
  | 'reindex_library'
  | 'remove_library_share'
  | 'inspect_share_link'
  | 'play_share_link'
  | 'list_recently_played'
  | 'list_recent_searches'
  | 'clear_history'
  | 'list_alarms'
  | 'create_alarm'
  | 'update_alarm'
  | 'set_alarm_enabled'
  | 'delete_alarm'
  | 'snooze_alarm'
  | 'get_clock'
  | 'set_clock'
  | 'list_presets'
  | 'capture_preset'
  | 'save_preset'
  | 'apply_preset'
  | 'delete_preset'
  | 'announce'
>;

const CATEGORY_FOLDERS: Record<LibraryCategory, string> = {
  artists: 'A:ARTIST',
  albumArtists: 'A:ALBUMARTIST',
  albums: 'A:ALBUM',
  genres: 'A:GENRE',
  composers: 'A:COMPOSER',
  tracks: 'A:TRACKS',
  playlists: 'A:PLAYLISTS',
};

const LINK_HOSTS: Record<string, MusicService> = {
  'open.spotify.com': 'spotify',
  'music.apple.com': 'appleMusic',
  'tidal.com': 'tidal',
  'www.deezer.com': 'deezer',
};

export function libraryCommands(h: MockHousehold): Handlers<Names> {
  let playlists = data.playlists();
  const contents = new Map(playlists.map((list, i) => [list.id, data.tracks(list.id, 5 + i * 30)]));
  let favorites = data.favorites();
  let stations = data.stations();
  const library = data.library();
  let shares = [{ id: 'S:1', path: '//nas/music' }];
  let played = [{ item: data.tracks('history', 1)[0] ?? notFound(), playedAt: 1_800_000_000 }];
  let searches = ['placeholder'];
  let alarms = data.alarms();
  let clock: Clock = {
    timeZone: 8,
    adjustForDaylightSaving: true,
    twentyFourHour: false,
    dateOrder: 'monthDayYear',
  };
  let presets = data.presets();

  const find = (id: string): Item =>
    [
      ...playlists,
      ...favorites,
      ...stations,
      ...Object.values(library).flat(),
      ...[...contents.values()].flat(),
      ...played.map((entry) => entry.item),
      ...[...h.queues.values()].flat(),
    ].find((entry) => entry.id === id) ?? notFound();

  const playlist = (id: string) => contents.get(id) ?? notFound();

  /** What an item adds to a queue or playlist. */
  const tracksOf = (entry: Item): Item[] => contents.get(entry.id) ?? library[entry.id] ?? [entry];

  const checkUpdateId = (list: keyof typeof h.updateIds, updateId: number) => {
    if (updateId !== h.updateIds[list]) {
      fail('listChanged', 'The list changed while you were editing it.', 'Refresh and try again.');
    }
  };

  const enqueue = (room: string, added: Item[], mode: PlayMode) => {
    const queue = h.queue(room);
    if (mode === 'replace') queue.length = 0;
    const next = h.group(room).playback.queuePosition ?? 0;
    queue.splice(mode === 'next' ? next : queue.length, 0, ...added);
    if (mode === 'replace') {
      h.playFromQueue(room, 0);
      h.changed();
    }
    return h.contentChanged('queue', room);
  };

  const play = (room: string, entry: Item, mode: PlayMode) => {
    if (entry.kind === 'station') {
      h.playStream(room, { kind: 'radio', name: entry.title }, entry.title);
      return h.changed();
    }
    return enqueue(room, tracksOf(entry), mode);
  };

  const newPlaylist = (name: string, items: Item[]): Item => {
    const title = checkName(name);
    const created = data.item(h.newId('SQ:'), 'playlist', title, { container: true });
    playlists = [...playlists, created];
    contents.set(created.id, items);
    h.contentChanged('playlists');
    return created;
  };

  const linkService = (url: string): MusicService => {
    const host = URL.canParse(url) ? new URL(url).host : '';
    return (
      LINK_HOSTS[host] ??
      fail(
        'invalidInput',
        'That is not a Spotify, Apple Music, TIDAL or Deezer link.',
        'Correct it and try again.',
      )
    );
  };

  return {
    get_queue: ({ room, offset, limit }) => page(h.queue(room), offset, limit, h.updateIds.queue),
    play_item: ({ room, item, mode }) => play(room, find(item), mode),
    play_queue_position: ({ room, index, updateId }) => {
      if (updateId !== null) checkUpdateId('queue', updateId);
      h.playFromQueue(room, index);
      return h.changed();
    },
    remove_from_queue: ({ room, indexes, updateId }) => {
      checkUpdateId('queue', updateId);
      const kept = h.queue(room).filter((_, index) => !indexes.includes(index));
      h.queues.set(h.group(room).coordinator, kept);
      return h.contentChanged('queue', room);
    },
    move_in_queue: ({ room, start, count, insertBefore, updateId }) => {
      checkUpdateId('queue', updateId);
      move(h.queue(room), start, count, insertBefore);
      return h.contentChanged('queue', room);
    },
    clear_queue: ({ room, updateId }) => {
      if (updateId !== null) checkUpdateId('queue', updateId);
      const group = h.group(room);
      h.queues.set(group.coordinator, []);
      if (group.playback.source.kind === 'queue') group.playback = structuredClone(data.silence);
      h.changed();
      return h.contentChanged('queue', room);
    },
    save_queue_as_playlist: ({ room, title }) => {
      const songs = [...h.queue(room)];
      return { playlist: newPlaylist(title, songs), queued: songs.length, saved: songs.length };
    },

    list_playlists: () => [...playlists],
    get_playlist: ({ playlist: id, offset, limit }) => page(playlist(id), offset, limit, h.updateIds.other),
    create_playlist: ({ title }) => newPlaylist(title, []),
    add_to_playlist: ({ playlist: id, item }) => {
      playlist(id).push(...tracksOf(find(item)));
      return h.contentChanged('playlists');
    },
    remove_from_playlist: ({ playlist: id, indexes, updateId }) => {
      checkUpdateId('other', updateId);
      contents.set(
        id,
        playlist(id).filter((_, index) => !indexes.includes(index)),
      );
      return h.contentChanged('playlists');
    },
    move_in_playlist: ({ playlist: id, from, to, updateId }) => {
      checkUpdateId('other', updateId);
      move(playlist(id), from, 1, to > from ? to + 1 : to);
      return h.contentChanged('playlists');
    },
    rename_playlist: ({ playlist: id, title: name }) => {
      const title = checkName(name);
      playlist(id);
      playlists = playlists.map((entry) => (entry.id === id ? { ...entry, title } : entry));
      return h.contentChanged('playlists');
    },
    delete_playlist: ({ playlist: id }) => {
      playlist(id);
      contents.delete(id);
      playlists = playlists.filter((entry) => entry.id !== id);
      return h.contentChanged('playlists');
    },

    list_favorites: () => [...favorites],
    add_favorite: ({ item }) => {
      favorites = [...favorites, { ...find(item), id: h.newId('FV:2/'), favoritable: false }];
      return h.contentChanged('favorites');
    },
    add_playing_to_favorites: ({ room }) => {
      const { track } = h.group(room).playback;
      if (!track) fail('notFound', 'Nothing is playing in that room.', 'Choose something to play first.');
      favorites = [
        ...favorites,
        data.item(h.newId('FV:2/'), 'track', track.title, { subtitle: track.artist }),
      ];
      return h.contentChanged('favorites');
    },
    remove_favorite: ({ item }) => {
      favorites = favorites.filter((entry) => entry.id !== item);
      return h.contentChanged('favorites');
    },
    set_favorite_order: ({ items }) => {
      const place = (entry: Item) => (items.includes(entry.id) ? items.indexOf(entry.id) : items.length);
      favorites = favorites.toSorted((a, b) => place(a) - place(b));
      h.settings = { ...h.settings, favoriteOrder: items };
      return h.contentChanged('favorites');
    },

    list_radio_stations: () => [...stations],
    add_radio_station: ({ title }) => {
      stations = [...stations, data.item(h.newId('R:0/0/'), 'station', title)];
      return h.contentChanged('radio');
    },
    remove_radio_station: ({ item }) => {
      stations = stations.filter((entry) => entry.id !== item);
      return h.contentChanged('radio');
    },

    browse_library: ({ container, offset, limit }) =>
      page(library[container ?? ''] ?? notFound(), offset, limit, h.updateIds.other),
    search_library: ({ category, query, offset, limit }) => {
      searches = [query, ...searches.filter((words) => words !== query)];
      const found = (library[CATEGORY_FOLDERS[category]] ?? []).filter((entry) =>
        entry.title.toLowerCase().includes(query.toLowerCase()),
      );
      return page(found, offset, limit, h.updateIds.other);
    },
    get_library_index: ({ container }) => {
      const seen = new Map<string, number>();
      (library[container] ?? notFound()).forEach((entry, offset) => {
        const label = entry.title.charAt(0).toUpperCase();
        if (!seen.has(label)) seen.set(label, offset);
      });
      return [...seen].map(([label, offset]) => ({ label, offset }));
    },
    get_library_status: () => ({ indexing: false, shares }),
    reindex_library: () => h.contentChanged('library'),
    remove_library_share: ({ share }) => {
      shares = shares.filter((entry) => entry.id !== share);
      return h.contentChanged('library');
    },

    inspect_share_link: ({ url }) => {
      const service = linkService(url);
      return { service, kind: 'album', offered: service === 'spotify' };
    },
    play_share_link: ({ room, url, mode }) => {
      if (linkService(url) !== 'spotify') {
        fail(
          'serviceNotLinked',
          'That service is not linked to your Sonos system.',
          'Add the service in the Sonos app, then try again.',
        );
      }
      return enqueue(room, data.tracks(h.newId('link-'), 3), mode);
    },

    list_recently_played: () => [...played],
    list_recent_searches: () => [...searches],
    clear_history: () => {
      played = [];
      searches = [];
      return h.contentChanged('history');
    },

    list_alarms: () => structuredClone(alarms),
    create_alarm: ({ alarm }) => {
      const created = {
        ...alarm,
        id: h.newId('alarm-'),
        soundTitle: alarm.item ? find(alarm.item).title : 'Sonos chime',
      };
      alarms = [...alarms, created];
      h.contentChanged('alarms');
      return created;
    },
    update_alarm: ({ id, alarm }) => {
      const old = alarms.find((entry) => entry.id === id) ?? notFound();
      const updated = { ...old, ...alarm };
      alarms = alarms.map((entry) => (entry.id === id ? updated : entry));
      h.contentChanged('alarms');
      return updated;
    },
    set_alarm_enabled: ({ id, enabled }) => {
      alarms = alarms.map((entry) => (entry.id === id ? { ...entry, enabled } : entry));
      return h.contentChanged('alarms');
    },
    delete_alarm: ({ id }) => {
      alarms = alarms.filter((entry) => entry.id !== id);
      return h.contentChanged('alarms');
    },
    snooze_alarm: () => null,
    get_clock: () => clock,
    set_clock: (args) => {
      ({ clock } = args);
      return null;
    },

    list_presets: () => structuredClone(presets),
    capture_preset: ({ room, name }) => ({
      name,
      rooms: h.group(room).members.map((id) => ({ room: id, volume: h.room(id).volume, sound: [] })),
      item: null,
    }),
    save_preset: ({ id, preset }) => {
      const saved = { ...preset, name: checkName(preset.name), id: id ?? h.newId('preset-') };
      presets = [...presets.filter((entry) => entry.id !== saved.id), saved];
      h.contentChanged('presets');
      return saved;
    },
    apply_preset: ({ id }) => {
      const { rooms, item } = presets.find((entry) => entry.id === id) ?? notFound();
      const leader = rooms[0]?.room ?? notFound();
      for (const other of h.group(leader).members) h.leave(other);
      for (const { room, volume } of rooms) {
        h.join(room, leader);
        if (volume !== null) h.setVolume(room, volume);
      }
      return item ? play(leader, find(item.id), 'replace') : h.changed();
    },
    delete_preset: ({ id }) => {
      presets = presets.filter((entry) => entry.id !== id);
      return h.contentChanged('presets');
    },

    announce: () => null,
  };
}
