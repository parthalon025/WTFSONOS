// The `control` commands of the contract.
import type { CommandName } from '../backend';
import type { Autoplay, DeviceControls, LineIn, System } from '../bindings';
import * as data from './data';
import { type Handlers, type MockHousehold, fail } from './state';

type Names = Extract<
  CommandName,
  | 'get_cached_system'
  | 'get_system'
  | 'discover'
  | 'add_speaker'
  | 'remove_speaker'
  | 'join_room'
  | 'leave_group'
  | 'set_group_members'
  | 'group_all'
  | 'ungroup_all'
  | 'move_playback'
  | 'get_bonding_options'
  | 'create_stereo_pair'
  | 'separate_stereo_pair'
  | 'add_surrounds'
  | 'remove_surrounds'
  | 'add_sub'
  | 'remove_sub'
  | 'get_playback'
  | 'play'
  | 'pause'
  | 'stop'
  | 'next_track'
  | 'previous_track'
  | 'seek'
  | 'skip'
  | 'set_shuffle'
  | 'set_repeat'
  | 'set_crossfade'
  | 'set_sleep_timer'
  | 'set_room_volume'
  | 'adjust_room_volume'
  | 'set_room_mute'
  | 'begin_group_volume'
  | 'set_group_volume'
  | 'adjust_group_volume'
  | 'set_group_mute'
  | 'level_group'
  | 'lock_room_volume'
  | 'get_sound'
  | 'set_sound'
  | 'reset_sound'
  | 'rename_room'
  | 'get_device_details'
  | 'get_device_controls'
  | 'set_device_control'
  | 'check_speaker_update'
  | 'switch_source'
  | 'play_url'
  | 'get_autoplay'
  | 'set_autoplay'
  | 'get_line_in'
  | 'set_line_in'
>;

export function speakerCommands(h: MockHousehold): Handlers<Names> {
  const controls = new Map<string, DeviceControls>(
    h.rooms.map(({ id, capabilities: c }) => [
      id,
      {
        statusLight: c.statusLight ? true : null,
        touchLock: c.touchLock ? false : null,
        irRepeater: c.irRepeater ? false : null,
        irFeedbackLight: c.irFeedbackLight ? true : null,
      },
    ]),
  );
  const autoplay = new Map<string, Autoplay>();
  const lineIn = new Map<string, LineIn>([['workshop', { name: 'Turntable', level: 5, connected: true }]]);

  const playback = (room: string) => h.group(room).playback;
  const step = (room: string, by: number) => {
    h.playFromQueue(room, (playback(room).queuePosition ?? 1) - 1 + by);
    return h.changed();
  };
  const seek = (room: string, seconds: number) => {
    const target = playback(room);
    if (target.durationSeconds === null || seconds > target.durationSeconds) {
      fail('notSupported', 'That position is outside the track.', 'Choose a position inside the track.');
    }
    target.positionSeconds = Math.max(0, seconds);
    return h.changed();
  };
  const bond = (room: string, speaker: string, role: 'pairRight' | 'surroundLeft' | 'surroundRight') => {
    const { model } = h.room(speaker);
    h.leave(speaker);
    h.groups = h.groups.filter((group) => group.coordinator !== speaker);
    h.rooms = h.rooms.filter((other) => other.id !== speaker);
    h.room(room).players.push({ id: speaker, model, role });
  };
  const separate = (room: string, roles: string[]) => {
    const target = h.room(room);
    for (const player of target.players.filter((p) => roles.includes(p.role))) {
      h.rooms.push(data.room(player.id, `${target.name} ${player.model}`, player.model));
    }
    target.players = target.players.filter((p) => !roles.includes(p.role));
    for (const { id } of h.rooms) {
      if (!h.groups.some((group) => group.members.includes(id))) h.groups.push(h.group(id));
      if (!h.sounds.has(id)) h.sounds.set(id, data.sound(h.room(id)));
    }
    return h.changed();
  };

  return {
    get_cached_system: (): System => ({ ...h.system(), stale: true }),
    get_system: () => h.system(),
    discover: () => h.system(),
    add_speaker: ({ address }) => {
      if (!/^[\w.-]+(:\d+)?$/.test(address)) {
        fail('invalidInput', 'That is not an address.', 'Correct it and try again.');
      }
      h.settings = { ...h.settings, manualSpeakers: [...h.settings.manualSpeakers, address] };
      return h.system();
    },
    remove_speaker: ({ address }) => {
      const manualSpeakers = h.settings.manualSpeakers.filter((known) => known !== address);
      h.settings = { ...h.settings, manualSpeakers };
      return null;
    },

    join_room: (args) => {
      h.join(args.room, args.with);
      return h.changed();
    },
    leave_group: ({ room }) => {
      h.leave(room);
      return h.changed();
    },
    set_group_members: ({ coordinator, members }) => {
      for (const id of h.group(coordinator).members) {
        if (id !== coordinator && !members.includes(id)) h.leave(id);
      }
      for (const id of members) h.join(id, coordinator);
      return h.changed();
    },
    group_all: ({ coordinator }) => {
      for (const { id } of h.rooms) h.join(id, coordinator);
      return h.changed();
    },
    ungroup_all: () => {
      for (const { id } of h.rooms) h.leave(id);
      return h.changed();
    },
    move_playback: ({ from, to, keepSourceJoined }) => {
      h.join(to, from);
      h.lead(h.group(from), to);
      if (!keepSourceJoined) h.leave(from);
      return h.changed();
    },

    get_bonding_options: ({ room }) => {
      const target = h.room(room);
      const single = h.rooms.filter((other) => other.id !== room && other.players.length === 1);
      const has = (role: string) => target.players.some((player) => player.role === role);
      return {
        pairWith: target.capabilities.tv
          ? []
          : single.filter((r) => r.model === target.model).map((r) => r.id),
        surrounds: target.capabilities.tv && !has('surroundLeft') ? single.map((r) => r.id) : [],
        subs: [],
        canSeparatePair: has('pairRight'),
        canRemoveSurrounds: has('surroundLeft'),
        removableSubs: target.players.filter((player) => player.role === 'sub'),
      };
    },
    create_stereo_pair: ({ left, right }) => {
      if (h.room(left).model !== h.room(right).model) {
        fail('invalidInput', 'A stereo pair needs two speakers of the same model.', 'Choose two that match.');
      }
      bond(left, right, 'pairRight');
      return h.changed();
    },
    separate_stereo_pair: ({ room }) => separate(room, ['pairRight']),
    add_surrounds: ({ room, left, right }) => {
      bond(room, left, 'surroundLeft');
      bond(room, right, 'surroundRight');
      return h.changed();
    },
    remove_surrounds: ({ room }) => separate(room, ['surroundLeft', 'surroundRight']),
    add_sub: ({ room, sub }) => {
      h.room(room).players.push({ id: sub, model: 'Sonos Sub', role: 'sub' });
      return h.changed();
    },
    remove_sub: ({ room, sub }) => {
      const target = h.room(room);
      target.players = target.players.filter((player) => player.id !== sub);
      return h.changed();
    },

    get_playback: ({ room }) => structuredClone(playback(room)),
    play: ({ room }) => {
      if (!playback(room).actions.play) {
        fail('notSupported', 'The speaker cannot do that right now.', 'Choose something to play first.');
      }
      playback(room).state = 'playing';
      return h.changed();
    },
    pause: ({ room }) => {
      playback(room).state = 'paused';
      return h.changed();
    },
    stop: ({ room }) => {
      playback(room).state = 'stopped';
      return h.changed();
    },
    next_track: ({ room }) => step(room, 1),
    previous_track: ({ room }) => step(room, -1),
    seek: ({ room, seconds }) => seek(room, seconds),
    skip: ({ room, seconds }) => {
      const { positionSeconds, durationSeconds } = playback(room);
      return seek(room, Math.min((positionSeconds ?? 0) + seconds, durationSeconds ?? 0));
    },
    set_shuffle: ({ room, on }) => {
      playback(room).shuffle = on;
      return h.changed();
    },
    set_repeat: ({ room, mode }) => {
      playback(room).repeat = mode;
      return h.changed();
    },
    set_crossfade: ({ room, on }) => {
      playback(room).crossfade = on;
      return h.changed();
    },
    set_sleep_timer: ({ room, minutes }) => {
      playback(room).sleepTimerSeconds = minutes === null ? null : minutes * 60;
      return h.changed();
    },

    set_room_volume: ({ room, level }) => {
      const volume = h.setVolume(room, level);
      h.changed();
      return volume;
    },
    adjust_room_volume: ({ room, delta }) => {
      const volume = h.setVolume(room, h.room(room).volume + delta);
      h.changed();
      return volume;
    },
    set_room_mute: ({ room, muted }) => {
      h.room(room).muted = muted;
      return h.changed();
    },
    begin_group_volume: () => null,
    set_group_volume: ({ room, level }) => {
      const volume = h.setGroupVolume(room, level);
      h.changed();
      return volume;
    },
    adjust_group_volume: ({ room, delta }) => {
      h.system();
      const volume = h.setGroupVolume(room, h.group(room).volume + delta);
      h.changed();
      return volume;
    },
    set_group_mute: ({ room, muted }) => {
      for (const id of h.group(room).members) h.room(id).muted = muted;
      return h.changed();
    },
    level_group: ({ room, level }) => {
      for (const id of h.group(room).members) h.setVolume(id, level);
      return h.changed();
    },
    lock_room_volume: ({ room, level }) => {
      h.room(room).lockedVolume = level;
      if (level !== null) h.setVolume(room, level);
      return h.changed();
    },

    get_sound: ({ room }) => ({ ...(h.sounds.get(room) ?? data.sound(h.room(room))) }),
    set_sound: ({ room, change }) => {
      const sound = h.sounds.get(room) ?? data.sound(h.room(room));
      if (sound[change.setting] === null) {
        fail('notSupported', 'This speaker does not support that setting.', 'Choose another room.');
      }
      h.sounds.set(room, { ...sound, [change.setting]: change.value });
      if (change.setting === 'outputFixed') h.room(room).fixedVolume = change.value;
      return h.changed();
    },
    reset_sound: ({ room }) => {
      const sound = {
        ...(h.sounds.get(room) ?? data.sound(h.room(room))),
        bass: 0,
        treble: 0,
        loudness: true,
      };
      h.sounds.set(room, sound);
      return sound;
    },

    rename_room: ({ room, name }) => {
      h.room(room).name = name;
      return h.changed();
    },
    get_device_details: ({ room }) =>
      h.room(room).players.map((player) => ({
        id: player.id,
        role: player.role,
        model: player.model,
        modelNumber: 'S00',
        serialNumber: 'FAKE',
        softwareVersion: '99.9',
        hardwareVersion: '1.0',
        address: '127.0.0.1',
        macAddress: null,
        connection: 'wireless',
        microphone: player.model === 'Sonos One' ? 'off' : 'none',
        battery: h.room(room).battery,
      })),
    get_device_controls: ({ room }) => {
      h.room(room);
      return (
        controls.get(room) ?? { statusLight: true, touchLock: false, irRepeater: null, irFeedbackLight: null }
      );
    },
    set_device_control: ({ room, change }) => {
      const current = controls.get(h.room(room).id);
      if (current) controls.set(room, { ...current, [change.setting]: change.value });
      return null;
    },
    check_speaker_update: () => ({ available: false, version: null }),

    switch_source: ({ room, source }) => {
      if (source.kind === 'queue') {
        h.playFromQueue(room, 0);
      } else if (source.kind === 'tv') {
        h.playStream(room, { kind: 'tv', audioFormat: 'Dolby Atmos' }, 'TV');
      } else {
        const name = lineIn.get(source.room)?.name ?? 'Line-In';
        h.playStream(room, { kind: 'lineIn', room: source.room, name }, name);
      }
      return h.changed();
    },
    play_url: ({ room, url, title }) => {
      if (!/^https?:\/\//.test(url)) {
        fail('invalidInput', 'That is not a web address.', 'Correct it and try again.');
      }
      h.playStream(room, { kind: 'other', name: title }, title ?? url);
      return h.changed();
    },
    get_autoplay: ({ room, source }) =>
      autoplay.get(`${room}/${source}`) ?? { room, volume: null, includeGroupedRooms: true },
    set_autoplay: ({ room, source, autoplay: value }) => {
      autoplay.set(`${room}/${source}`, value);
      return null;
    },
    get_line_in: ({ room }) =>
      lineIn.get(room) ??
      fail('notSupported', 'This speaker does not support line-in.', 'Choose another room.'),
    set_line_in: ({ room, name, level }) => {
      lineIn.set(room, { name, level, connected: true });
      return null;
    },
  };
}
