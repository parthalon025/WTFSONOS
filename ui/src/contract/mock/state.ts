import { BackendError, type CommandName } from '../backend';
import type * as Contract from '../bindings';
import * as data from './data';

/** One function per command. TypeScript reports any command that is missing. */
export type Handlers<K extends CommandName = CommandName> = {
  [Name in K]: (args: Contract.Commands[Name]['args']) => Contract.Commands[Name]['result'];
};

export function fail(kind: Contract.ErrorKind, message: string, nextStep: string): never {
  throw new BackendError({ kind, message, nextStep });
}

/** The same names the core accepts. */
export function checkName(name: string): string {
  return name.trim() || fail('invalidInput', 'Give it a name.', 'Correct it and try again.');
}

export const notFound = () => fail('notFound', 'That item no longer exists.', 'Refresh and try again.');

export type Emit = <K extends keyof Contract.Events>(event: K, payload: Contract.Events[K]) => void;

const clamp = (value: number) => Math.max(0, Math.min(100, Math.round(value)));

/** The state behind the mock, with the few operations its commands share. */
export class MockHousehold {
  rooms = data.rooms();
  groups: Contract.Group[] = this.rooms.map((room) => this.newGroup(room.id));
  /** The third track of the queue comes from Apple Music. */
  queues = new Map<string, Contract.Item[]>([
    ['workshop', data.tracks('Q:0', 12).map((track, i) => ({ ...track, favoritable: i === 2 }))],
  ]);
  sounds = new Map(this.rooms.map((room) => [room.id, data.sound(room)]));
  /** As on real speakers, the queue has a count of its own. */
  updateIds = { queue: 1, other: 1 };
  settings = data.settings;
  private lastId = 0;

  constructor(readonly emit: Emit) {
    this.playFromQueue('workshop', 1);
    this.group('workshop').playback.state = 'playing';
  }

  /** A copy, because the interface must not see later changes in an object it already has. */
  system(): Contract.System {
    for (const group of this.groups) {
      const members = group.members.map((id) => this.room(id));
      group.volume = clamp(members.reduce((sum, room) => sum + room.volume, 0) / members.length);
      group.muted = members.every((room) => room.muted);
    }
    return structuredClone({ rooms: this.rooms, groups: this.groups, stale: false });
  }

  changed(): null {
    this.emit('system-changed', this.system());
    return null;
  }

  contentChanged(area: Contract.ContentArea, room: string | null = null): null {
    this.updateIds[area === 'queue' ? 'queue' : 'other'] += 1;
    this.emit('content-changed', { area, room });
    return null;
  }

  newId(prefix: string): string {
    this.lastId += 1;
    return `${prefix}${this.lastId + 100}`;
  }

  room(id: string): Contract.Room {
    return (
      this.rooms.find((room) => room.id === id) ??
      fail('notFound', 'That room is no longer in your Sonos system.', 'Refresh and try again.')
    );
  }

  /** The group a room is in. */
  group(room: string): Contract.Group {
    this.room(room);
    return this.groups.find((group) => group.members.includes(room)) ?? this.newGroup(room);
  }

  setVolume(room: string, level: number): number {
    const target = this.room(room);
    if (target.fixedVolume) {
      fail('notSupported', 'This speaker does not support volume changes.', 'Choose another room.');
    }
    target.volume = clamp(level);
    return target.volume;
  }

  setGroupVolume(room: string, level: number): number {
    const members = this.group(room).members.map((id) => this.room(id));
    const average = members.reduce((sum, member) => sum + member.volume, 0) / members.length;
    for (const member of members) {
      this.setVolume(member.id, average === 0 ? level : (member.volume * level) / average);
    }
    return clamp(level);
  }

  leave(room: string): void {
    const group = this.group(room);
    if (group.members.length === 1) return;
    group.members = group.members.filter((id) => id !== room);
    if (group.coordinator === room) this.lead(group, group.members[0] ?? room);
    this.groups.push(this.newGroup(room));
  }

  join(room: string, withRoom: string): void {
    const group = this.group(withRoom);
    if (group.members.includes(room)) return;
    this.leave(room);
    this.groups = this.groups.filter((other) => !other.members.includes(room));
    group.members.push(room);
  }

  /** Hands a group and its queue to another member. */
  lead(group: Contract.Group, room: string): void {
    this.queues.set(room, this.queues.get(group.coordinator) ?? []);
    this.queues.delete(group.coordinator);
    group.coordinator = room;
    group.members = [room, ...group.members.filter((id) => id !== room)];
  }

  queue(room: string): Contract.Item[] {
    const { coordinator } = this.group(room);
    const queue = this.queues.get(coordinator) ?? [];
    this.queues.set(coordinator, queue);
    return queue;
  }

  playFromQueue(room: string, index: number): void {
    const track = this.queue(room)[index];
    if (!track)
      fail('notSupported', 'The speaker cannot do that right now.', 'Choose something to play first.');
    const { playback } = this.group(room);
    Object.assign(playback, {
      state: 'playing',
      source: { kind: 'queue' },
      track: {
        title: track.title,
        artist: track.subtitle,
        album: track.album,
        art: track.art,
        station: null,
      },
      positionSeconds: 0,
      durationSeconds: track.durationSeconds,
      actions: data.queueActions,
      queuePosition: index + 1,
    } satisfies Partial<Contract.Playback>);
  }

  playStream(room: string, source: Contract.Source, title: string): void {
    const { playback } = this.group(room);
    Object.assign(playback, data.silence, {
      state: 'playing',
      source,
      track: { title, artist: null, album: null, art: null, station: title },
      actions: data.streamActions,
    } satisfies Partial<Contract.Playback>);
  }

  private newGroup(room: string): Contract.Group {
    return {
      id: `group-${room}`,
      coordinator: room,
      members: [room],
      volume: 0,
      muted: false,
      playback: structuredClone(data.silence),
    };
  }
}

export function page(items: Contract.Item[], offset: number, limit: number, updateId: number) {
  return structuredClone({
    items: items.slice(offset, offset + limit),
    offset,
    total: items.length,
    updateId,
  });
}

/** Moves `count` items from `start` to before `before`, all counted from 0. */
export function move(items: unknown[], start: number, count: number, before: number): void {
  if (before >= start && before <= start + count) return;
  const moved = items.splice(start, count);
  items.splice(before > start ? before - count : before, 0, ...moved);
}
