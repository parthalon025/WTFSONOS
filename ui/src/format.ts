// Pure helpers that turn contract values into words.
import type {
  Group,
  Item,
  ItemKind,
  MusicService,
  Recurrence,
  Room,
  Settings,
  Source,
  System,
} from './contract';

const pad = (value: number) => String(value).padStart(2, '0');

/** 185 is "3:05" and 3723 is "1:02:03". */
export function duration(seconds: number): string {
  const total = Math.max(0, Math.floor(seconds));
  const hours = Math.floor(total / 3600);
  const minutes = Math.floor(total / 60) % 60;
  return hours > 0 ? `${hours}:${pad(minutes)}:${pad(total % 60)}` : `${minutes}:${pad(total % 60)}`;
}

/** Pinned rooms first, then the user's order, then by name. */
export function sortRooms<T extends Pick<Room, 'id' | 'name'>>(rooms: T[], settings: Settings | null): T[] {
  const pinned = settings?.pinnedRooms ?? [];
  const order = settings?.roomOrder ?? [];
  const place = (id: string) => (order.includes(id) ? order.indexOf(id) : order.length);
  return rooms.toSorted(
    (a, b) =>
      Number(pinned.includes(b.id)) - Number(pinned.includes(a.id)) ||
      place(a.id) - place(b.id) ||
      a.name.localeCompare(b.name),
  );
}

/**
 * The groups to offer, in the order of their rooms. A group of only hidden rooms is left out, unless
 * it holds `keep`.
 */
export function visibleGroups(system: System, settings: Settings | null, keep?: string): Group[] {
  const hidden = settings?.hiddenRooms ?? [];
  const order = sortRooms(system.rooms, settings).map((room) => room.id);
  const place = (group: Group) => Math.min(...group.members.map((id) => order.indexOf(id)));
  return system.groups
    .filter((group) => group.members.some((id) => id === keep || !hidden.includes(id)))
    .toSorted((a, b) => place(a) - place(b));
}

export function roomName(rooms: Room[], id: string): string {
  return rooms.find((room) => room.id === id)?.name ?? 'Unknown room';
}

export function groupName(group: Group, rooms: Room[]): string {
  return group.members.map((id) => roomName(rooms, id)).join(' + ');
}

/** What is bonded to a room, or null for a single speaker. */
export function bondedNote(room: Room): string | null {
  const has = (role: string) => room.players.some((player) => player.role === role);
  const parts = [
    has('pairRight') ? 'Stereo pair' : null,
    has('surroundLeft') || has('surroundRight') ? 'Surrounds' : null,
    has('sub') ? 'Sub' : null,
  ].filter((part) => part !== null);
  return parts.length > 0 ? parts.join(', ') : null;
}

export function sourceLabel(source: Source, rooms: Room[]): string {
  switch (source.kind) {
    case 'none':
      return 'Nothing chosen';
    case 'queue':
      return 'Queue';
    case 'radio':
      return source.name ? `Radio: ${source.name}` : 'Radio';
    case 'tv':
      return source.audioFormat ? `TV: ${source.audioFormat}` : 'TV';
    case 'lineIn':
      return `Line-in: ${source.name ?? roomName(rooms, source.room)}`;
    case 'pcAudio':
      return 'PC sound';
    case 'airPlay':
      return 'AirPlay';
    case 'other':
      return source.name ?? 'Stream';
  }
}

export const DAY_NAMES = ['Sunday', 'Monday', 'Tuesday', 'Wednesday', 'Thursday', 'Friday', 'Saturday'];

export function recurrenceLabel(recurrence: Recurrence): string {
  switch (recurrence.kind) {
    case 'once':
      return 'Once';
    case 'daily':
      return 'Every day';
    case 'weekdays':
      return 'Weekdays';
    case 'weekends':
      return 'Weekends';
    case 'days':
      return recurrence.days.map((day) => DAY_NAMES[day]?.slice(0, 3)).join(', ') || 'No days';
  }
}

export const SERVICE_NAMES: Record<MusicService, string> = {
  spotify: 'Spotify',
  appleMusic: 'Apple Music',
  tidal: 'TIDAL',
  deezer: 'Deezer',
};

export const KIND_NAMES: Record<ItemKind, string> = {
  track: 'Track',
  album: 'Album',
  artist: 'Artist',
  genre: 'Genre',
  composer: 'Composer',
  playlist: 'Playlist',
  station: 'Station',
  show: 'Show',
  folder: 'Folder',
  other: 'Item',
};

/**
 * A key for each row that stays with its item when the list is reordered. Ids name a place in the
 * list, and the same track can be there twice.
 */
export function rowKeys(items: Item[]): string[] {
  const seen = new Map<string, number>();
  return items.map((item) => {
    const what = JSON.stringify([item.title, item.subtitle, item.album, item.durationSeconds]);
    const count = seen.get(what) ?? 0;
    seen.set(what, count + 1);
    return `${what}/${count}`;
  });
}
