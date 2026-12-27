// The pretend household of the mock. The rooms match the ones in crates/fake-sonos.
import type { Alarm, Capabilities, Item, Playback, Player, Preset, Room, Settings, Sound } from '../bindings';

const noCapabilities: Capabilities = {
  tv: false,
  lineIn: false,
  battery: false,
  balance: true,
  nightSound: false,
  speechEnhancementLevels: 0,
  lipSync: false,
  surrounds: false,
  sub: false,
  height: false,
  trueplay: false,
  volumeLimit: true,
  fixedOutput: false,
  irRepeater: false,
  irFeedbackLight: false,
  statusLight: true,
  touchLock: true,
};

const player = (id: string, model: string, role: Player['role']): Player => ({ id, model, role });

export function room(id: string, name: string, model: string, changes: Partial<Room> = {}): Room {
  return {
    id,
    name,
    model,
    players: [player(id, model, 'primary')],
    capabilities: noCapabilities,
    volume: 20,
    muted: false,
    fixedVolume: false,
    lockedVolume: null,
    battery: null,
    reachable: true,
    ...changes,
  };
}

export const rooms = (): Room[] => [
  room('cinema', 'Cinema', 'Sonos Arc Ultra', {
    players: [
      player('cinema', 'Sonos Arc Ultra', 'primary'),
      player('cinema-left', 'Sonos Era 100', 'surroundLeft'),
      player('cinema-right', 'Sonos Era 100', 'surroundRight'),
      player('cinema-sub', 'Sonos Sub', 'sub'),
    ],
    capabilities: {
      ...noCapabilities,
      tv: true,
      balance: false,
      nightSound: true,
      speechEnhancementLevels: 4,
      lipSync: true,
      surrounds: true,
      sub: true,
      height: true,
      trueplay: true,
      irRepeater: true,
      irFeedbackLight: true,
    },
  }),
  room('observatory', 'Observatory', 'Sonos One', {
    players: [
      player('observatory', 'Sonos One', 'primary'),
      player('observatory-right', 'Sonos One', 'pairRight'),
    ],
  }),
  room('greenhouse', 'Greenhouse', 'Sonos Move 2', {
    capabilities: { ...noCapabilities, battery: true },
    battery: { percent: 80, charging: false },
  }),
  room('workshop', 'Workshop', 'Sonos Five', {
    capabilities: { ...noCapabilities, lineIn: true, fixedOutput: true },
  }),
  room('boathouse', 'Boathouse', 'Sonos Era 100'),
  room('lighthouse', 'Lighthouse', 'Sonos Era 100'),
];

export const silence: Playback = {
  state: 'stopped',
  source: { kind: 'none' },
  track: null,
  positionSeconds: null,
  durationSeconds: null,
  actions: {
    play: false,
    pause: false,
    stop: false,
    next: false,
    previous: false,
    seek: false,
    shuffle: false,
    repeat: false,
    crossfade: false,
  },
  shuffle: false,
  repeat: 'off',
  crossfade: false,
  sleepTimerSeconds: null,
  queuePosition: null,
};

export const queueActions: Playback['actions'] = {
  play: true,
  pause: true,
  stop: true,
  next: true,
  previous: true,
  seek: true,
  shuffle: true,
  repeat: true,
  crossfade: true,
};

export const streamActions: Playback['actions'] = { ...silence.actions, play: true, pause: true, stop: true };

export function item(id: string, kind: Item['kind'], title: string, changes: Partial<Item> = {}): Item {
  return {
    id,
    kind,
    title,
    subtitle: null,
    album: null,
    art: null,
    durationSeconds: null,
    playable: true,
    container: false,
    favoritable: id.startsWith('SQ:'),
    ...changes,
  };
}

export const tracks = (prefix: string, count: number): Item[] =>
  Array.from({ length: count }, (_, i) =>
    item(`${prefix}/${i + 1}`, 'track', `Track ${i + 1}`, {
      subtitle: 'The Placeholders',
      album: 'Test & Measure',
      art: `art-${i + 1}`,
      durationSeconds: 181 + i,
    }),
  );

export const playlists = () => [
  item('SQ:1', 'playlist', 'Morning', { container: true, subtitle: 'Sonos playlist' }),
  item('SQ:2', 'playlist', 'A playlist with a much longer name than usual, to test wrapping', {
    container: true,
    subtitle: 'Sonos playlist',
  }),
];

export const favorites = () => [
  item('FV:2/1', 'station', 'Placeholder Radio', { subtitle: 'Station' }),
  item('FV:2/2', 'album', 'Test & Measure', { subtitle: 'The Placeholders', art: 'art-1' }),
];

export const stations = () => [item('R:0/0/1', 'station', 'Example FM')];

/** Library folders by id. The empty id is the top level. */
export const library = (): Record<string, Item[]> => ({
  '': [
    item('A:ARTIST', 'folder', 'Artists', { container: true, playable: false }),
    item('A:ALBUM', 'folder', 'Albums', { container: true, playable: false }),
    item('A:TRACKS', 'folder', 'Tracks', { container: true }),
  ],
  'A:ARTIST': [item('A:ARTIST/1', 'artist', 'The Placeholders', { container: true })],
  'A:ARTIST/1': [item('A:ALBUM/1', 'album', 'Test & Measure', { container: true, art: 'art-1' })],
  'A:ALBUM': [item('A:ALBUM/1', 'album', 'Test & Measure', { container: true, art: 'art-1' })],
  'A:ALBUM/1': tracks('A:ALBUM/1', 8),
  'A:TRACKS': tracks('A:TRACKS', 250),
});

export const alarms = (): Alarm[] => [
  {
    id: 'alarm-1',
    soundTitle: 'Sonos chime',
    room: 'greenhouse',
    enabled: true,
    time: '07:30',
    recurrence: { kind: 'weekdays' },
    durationMinutes: 60,
    volume: 15,
    item: null,
    shuffle: false,
    repeat: 'off',
    includeGroupedRooms: false,
  },
];

export const presets = (): Preset[] => [
  {
    id: 'preset-1',
    name: 'Evening',
    rooms: [
      { room: 'workshop', volume: 25, sound: [] },
      { room: 'greenhouse', volume: 15, sound: [] },
    ],
    item: { id: 'SQ:1', title: 'Morning', shuffle: true },
  },
];

export const settings: Settings = {
  theme: 'system',
  defaultRoom: null,
  roomOrder: [],
  pinnedRooms: [],
  hiddenRooms: [],
  manualSpeakers: [],
  favoriteOrder: [],
  volumeStep: 2,
  volumeLocks: {},
  startAtSignIn: false,
  mediaKeys: false,
  hotkeys: [],
  pcAudioRoute: null,
  assistant: { volumeCap: 60, allowPlayUrl: false, allowRoomSetup: false },
  welcomed: true,
  automaticUpdates: true,
  cameBack: false,
};

/** Sound of a room, with null where `capabilities` says it is not supported. */
export function sound({ capabilities: c }: Room): Sound {
  const when = <T>(supported: boolean, value: T) => (supported ? value : null);
  return {
    bass: 0,
    treble: 0,
    loudness: true,
    balance: when(c.balance, 0),
    nightSound: when(c.nightSound, false),
    speechEnhancement: when(c.speechEnhancementLevels > 0, 0),
    lipSync: when(c.lipSync, 0),
    surroundsEnabled: when(c.surrounds, true),
    surroundTvLevel: when(c.surrounds, 0),
    surroundMusicLevel: when(c.surrounds, 0),
    surroundMusicMode: when(c.surrounds, 'full'),
    subEnabled: when(c.sub, true),
    subLevel: when(c.sub, 0),
    subCrossover: when(c.sub, 0),
    heightLevel: when(c.height, 0),
    trueplay: when(c.trueplay, true),
    volumeLimit: when(c.volumeLimit, 100),
    outputFixed: when(c.fixedOutput, false),
  };
}
