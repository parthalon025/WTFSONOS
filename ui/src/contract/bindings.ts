// Generated from the Rust contract. Do not edit.
// Update with: node scripts/check.mjs --update-bindings

export type Alarm = { id: AlarmId, 
/**
 * The title of what it plays.
 */
soundTitle: string, room: RoomId, enabled: boolean, 
/**
 * Local time as "HH:MM".
 */
time: string, recurrence: Recurrence, durationMinutes: number | null, volume: number, 
/**
 * Null plays the Sonos chime.
 */
item: ItemId | null, shuffle: boolean, repeat: RepeatMode, 
/**
 * Also play in the rooms grouped with `room`.
 */
includeGroupedRooms: boolean, };

/**
 * A Sonos alarm.
 */
export type AlarmId = string;

export type AlarmSettings = { room: RoomId, enabled: boolean, 
/**
 * Local time as "HH:MM".
 */
time: string, recurrence: Recurrence, durationMinutes: number | null, volume: number, 
/**
 * Null plays the Sonos chime.
 */
item: ItemId | null, shuffle: boolean, repeat: RepeatMode, 
/**
 * Also play in the rooms grouped with `room`.
 */
includeGroupedRooms: boolean, };

/**
 * What `announce` plays. The rooms then return to what they were playing.
 */
export type Announcement = { "kind": "text", text: string, } | { "kind": "chime" };

export type AppInfo = { version: string, dataFolder: string, };

/**
 * Payload of the `navigate` event: a page the tray menu asked for.
 */
export type AppPage = "rooms" | "music" | "alarms" | "settings";

export type AppWindow = "flyout" | "main" | "mini";

/**
 * Album art, loadable only through the art proxy. Opaque.
 */
export type ArtId = string;

/**
 * Limits on AI assistants. Only the interface can change them.
 */
export type AssistantSettings = { 
/**
 * The loudest level an assistant can set, 0 to 100.
 */
volumeCap: number, allowPlayUrl: boolean, allowRoomSetup: boolean, };

export type AudioOutput = { id: OutputId, name: string, isDefault: boolean, 
/**
 * True when it is enabled and connected.
 */
active: boolean, };

/**
 * What happens when the TV or line-in starts to play.
 */
export type Autoplay = { 
/**
 * The room that plays it. Null turns autoplay off.
 */
room: RoomId | null, 
/**
 * The volume to start at. Null keeps the current volume.
 */
volume: number | null, 
/**
 * True also plays in the rooms grouped with `room`.
 */
includeGroupedRooms: boolean, };

export type AutoplaySource = "tv" | "lineIn";

export type Battery = { percent: number, charging: boolean, };

/**
 * Speakers that can be bonded to a room now, matched by model.
 */
export type BondingOptions = { pairWith: Array<RoomId>, surrounds: Array<RoomId>, subs: Array<Player>, canSeparatePair: boolean, canRemoveSurrounds: boolean, removableSubs: Array<Player>, };

/**
 * What a room can do, confirmed by its description and a successful read.
 * The interface shows a control only when its flag is true.
 */
export type Capabilities = { tv: boolean, lineIn: boolean, battery: boolean, balance: boolean, nightSound: boolean, 
/**
 * Highest Speech Enhancement level: 0 means unsupported, 1 is on/off, 4 is an Ultra bar.
 */
speechEnhancementLevels: number, lipSync: boolean, surrounds: boolean, sub: boolean, height: boolean, trueplay: boolean, volumeLimit: boolean, fixedOutput: boolean, irRepeater: boolean, irFeedbackLight: boolean, statusLight: boolean, touchLock: boolean, };

/**
 * The clock the speakers use for alarms.
 */
export type Clock = { 
/**
 * Sonos time zone index.
 */
timeZone: number, adjustForDaylightSaving: boolean, twentyFourHour: boolean, dateOrder: DateOrder, };

export type ConnectionKind = "wired" | "wireless" | "unknown";

export type ContentArea = "queue" | "playlists" | "favorites" | "radio" | "library" | "alarms" | "presets" | "history";

/**
 * Payload of the `content-changed` event: a list to load again.
 */
export type ContentChange = { area: ContentArea, 
/**
 * Set for `queue`: any room of the group.
 */
room: RoomId | null, };

export type DateOrder = "dayMonthYear" | "monthDayYear" | "yearMonthDay";

export type DeviceControlChange = { "setting": "statusLight", "value": boolean } | { "setting": "touchLock", "value": boolean } | { "setting": "irRepeater", "value": boolean } | { "setting": "irFeedbackLight", "value": boolean };

/**
 * Lights, buttons and infrared. A null value means the room does not support it.
 */
export type DeviceControls = { statusLight: boolean | null, touchLock: boolean | null, irRepeater: boolean | null, irFeedbackLight: boolean | null, };

/**
 * System details of one speaker. Shown on this PC only, never logged or sent.
 */
export type DeviceDetails = { id: PlayerId, role: PlayerRole, model: string, modelNumber: string | null, serialNumber: string | null, softwareVersion: string | null, hardwareVersion: string | null, address: string, macAddress: string | null, connection: ConnectionKind, microphone: MicrophoneState, battery: Battery | null, };

export type DiagnosticCheck = { name: string, passed: boolean, detail: string, };

/**
 * Facts for troubleshooting. Stays on this PC.
 */
export type Diagnostics = { checks: Array<DiagnosticCheck>, 
/**
 * The same facts as plain text, without addresses or ids, ready to copy.
 */
report: string, 
/**
 * The newest lines of the log, oldest first. They can name rooms, so they are not in the
 * report.
 */
log: Array<string>, 
/**
 * A saved file is damaged, and `repair_saved_data` can start it again.
 */
repairable: boolean, };

export type EntryChange = { 
/**
 * The list in the file, such as "mcpServers".
 */
place: string, 
/**
 * False when it is removed.
 */
added: boolean, 
/**
 * The whole entry, as it is written in the file.
 */
text: string, };

export type ErrorKind = "notImplemented" | "noSpeakers" | "notFound" | "unreachable" | "upnpDisabled" | "notSupported" | "listChanged" | "serviceNotLinked" | "invalidInput" | "assistantNotAllowed" | "speakerError" | "storage" | "pcAudio" | "system";

/**
 * An error as the interface and MCP clients see it.
 */
export type ErrorReport = { kind: ErrorKind, 
/**
 * What happened.
 */
message: string, 
/**
 * What to do about it.
 */
nextStep: string, };

/**
 * Pages WTFSONOS may open in the browser. No other address can be opened.
 */
export type ExternalPage = "connectionSecurityHelp" | "sonosWebApp" | "projectPage" | "reportProblem" | "newestRelease" | "claudeConnectors";

export type FileChange = { path: string, 
/**
 * True when the file does not exist yet.
 */
newFile: boolean, 
/**
 * Only what changes. The rest of the file can hold keys of other servers.
 */
entries: Array<EntryChange>, };

/**
 * Rooms playing together. A room on its own is a group of one.
 */
export type Group = { id: GroupId, coordinator: RoomId, 
/**
 * Includes the coordinator, first.
 */
members: Array<RoomId>, volume: number, muted: boolean, playback: Playback, };

/**
 * A group as Sonos names it. It changes whenever the coordinator changes, so use it only as a
 * list key. Commands take any `RoomId` in the group instead.
 */
export type GroupId = string;

/**
 * Something played recently. Kept only on this PC.
 */
export type HistoryEntry = { 
/**
 * Works with `play_item`.
 */
item: Item, 
/**
 * Seconds since 1970, UTC.
 */
playedAt: number, };

export type Hotkey = { action: HotkeyAction, 
/**
 * Tauri accelerator syntax, for example "Ctrl+Alt+Space".
 */
keys: string, };

export type HotkeyAction = "playPause" | "next" | "previous" | "volumeUp" | "volumeDown" | "toggleMute" | "openFlyout";

/**
 * A letter to jump to in a long library list.
 */
export type IndexEntry = { label: string, offset: number, };

/**
 * Something to play, open or both. Titles are untrusted text.
 */
export type Item = { id: ItemId, kind: ItemKind, title: string, 
/**
 * Artist, owner or description.
 */
subtitle: string | null, album: string | null, art: ArtId | null, durationSeconds: number | null, playable: boolean, 
/**
 * True when `browse_library` or `get_playlist` can list what is inside.
 */
container: boolean, 
/**
 * True when `add_favorite` takes it: a Sonos playlist, or a song from Apple Music.
 */
favoritable: boolean, };

/**
 * Anything playable: a favorite, playlist, station, library entry or history entry. Opaque.
 */
export type ItemId = string;

export type ItemKind = "track" | "album" | "artist" | "genre" | "composer" | "playlist" | "station" | "show" | "folder" | "other";

/**
 * One page of anything listable.
 */
export type ItemPage = { items: Array<Item>, 
/**
 * 0-based index of the first item.
 */
offset: number, 
/**
 * Number of items in the whole list.
 */
total: number, 
/**
 * Pass it back when editing, so an edit of a changed list is refused.
 */
updateId: number, };

export type LibraryCategory = "artists" | "albumArtists" | "albums" | "genres" | "composers" | "tracks" | "playlists";

export type LibraryShare = { id: ItemId, path: string, };

export type LibraryStatus = { indexing: boolean, shares: Array<LibraryShare>, };

export type LineIn = { name: string, 
/**
 * 0 to 12.
 */
level: number, connected: boolean | null, };

/**
 * An AI client that can use MCP servers.
 */
export type McpClient = { id: McpClientId, name: string, installed: boolean, 
/**
 * It uses the WTFSONOS server on this PC.
 */
connected: boolean, 
/**
 * It uses Sonos 27mcp, through its settings file.
 */
sonosConnected: boolean, 
/**
 * False when servers on the web are added in the client's own account instead of a file.
 */
sonosByFile: boolean, };

/**
 * Exactly what connecting or disconnecting a client would change.
 */
export type McpClientChange = { client: McpClientId, server: McpServer, connect: boolean, files: Array<FileChange>, 
/**
 * Pass it to `apply_mcp_client_change`, which refuses if a file changed since the preview.
 */
fingerprint: string, };

export type McpClientId = "claudeCode" | "claudeDesktop" | "cursor" | "vsCode";

/**
 * A server that an AI client can be connected to.
 */
export type McpServer = "wtfsonos" | "sonos";

export type MicrophoneState = "none" | "on" | "off";

export type MusicService = "spotify" | "appleMusic" | "tidal" | "deezer";

/**
 * A Windows sound output.
 */
export type OutputId = string;

/**
 * Ties a Windows output to a room: sound sent to `output` plays in `room`.
 */
export type PcAudioRoute = { output: OutputId, room: RoomId, 
/**
 * Show the output in Windows under the room's name. The old name is kept for restore.
 */
renameOutput: boolean, 
/**
 * Take the room out of its group while it plays, and put it back afterwards. Otherwise the
 * whole group plays.
 */
onlyThisRoom: boolean, };

export type PcAudioState = { "kind": "off" } | { "kind": "waiting" } | { "kind": "starting", room: RoomId, } | { "kind": "streaming", room: RoomId, } | { "kind": "releasing", room: RoomId, seconds: number, } | { "kind": "failed", message: string, };

export type PcAudioStatus = { route: PcAudioRoute | null, state: PcAudioState, };

export type PlayMode = "replace" | "next" | "add";

/**
 * What a group is playing. It is the same for every room in the group.
 */
export type Playback = { state: PlaybackState, source: Source, track: Track | null, 
/**
 * Null when the source has no position, such as radio.
 */
positionSeconds: number | null, durationSeconds: number | null, actions: PlaybackActions, shuffle: boolean, repeat: RepeatMode, crossfade: boolean, sleepTimerSeconds: number | null, 
/**
 * 1-based place in the queue, when the queue is the source.
 */
queuePosition: number | null, };

/**
 * Which buttons the current source allows.
 */
export type PlaybackActions = { play: boolean, pause: boolean, stop: boolean, next: boolean, previous: boolean, seek: boolean, shuffle: boolean, repeat: boolean, crossfade: boolean, };

export type PlaybackState = "playing" | "paused" | "stopped" | "transitioning";

export type Player = { id: PlayerId, model: string, role: PlayerRole, };

/**
 * One physical speaker, by its UPnP UUID.
 */
export type PlayerId = string;

export type PlayerRole = "primary" | "pairRight" | "surroundLeft" | "surroundRight" | "sub" | "other";

/**
 * A saved group, with optional volumes, content and sound settings.
 */
export type Preset = { id: PresetId, name: string, 
/**
 * The first room leads the group.
 */
rooms: Array<PresetRoom>, 
/**
 * What to play. Null only groups the rooms and sets their levels.
 */
item: PresetItem | null, };

export type PresetContents = { name: string, 
/**
 * The first room leads the group.
 */
rooms: Array<PresetRoom>, 
/**
 * What to play. Null only groups the rooms and sets their levels.
 */
item: PresetItem | null, };

/**
 * A preset stored by WTFSONOS.
 */
export type PresetId = string;

export type PresetItem = { id: ItemId, title: string, shuffle: boolean, };

export type PresetRoom = { room: RoomId, 
/**
 * Null keeps the current volume.
 */
volume: number | null, sound: Array<SoundChange>, };

export type Recurrence = { "kind": "once" } | { "kind": "daily" } | { "kind": "weekdays" } | { "kind": "weekends" } | { "kind": "days", days: Array<number>, };

export type RepeatMode = "off" | "all" | "one";

/**
 * One room. Stereo pairs, surrounds and subs appear only as `players` of their room.
 */
export type Room = { id: RoomId, name: string, 
/**
 * The primary player's model, for example "Sonos One".
 */
model: string, players: Array<Player>, capabilities: Capabilities, 
/**
 * 0 to 100.
 */
volume: number, muted: boolean, 
/**
 * Set when the output level is fixed and `volume` cannot change.
 */
fixedVolume: boolean, 
/**
 * The level WTFSONOS holds this room at inside a group, if locked.
 */
lockedVolume: number | null, battery: Battery | null, 
/**
 * False when the speaker is known but did not answer.
 */
reachable: boolean, };

/**
 * A room: the id of its primary player. Bonded speakers share their primary's room.
 */
export type RoomId = string;

/**
 * What saving the queue gave. Real speakers can leave songs out of the playlist.
 */
export type SavedQueue = { playlist: Item, 
/**
 * Songs in the queue.
 */
queued: number, 
/**
 * Songs in the playlist. Null when that could not be read.
 */
saved: number | null, };

/**
 * One setting to change.
 */
export type SettingChange = { "setting": "theme", "value": Theme } | { "setting": "defaultRoom", "value": RoomId | null } | { "setting": "roomOrder", "value": Array<RoomId> } | { "setting": "pinnedRooms", "value": Array<RoomId> } | { "setting": "hiddenRooms", "value": Array<RoomId> } | { "setting": "volumeStep", "value": number } | { "setting": "startAtSignIn", "value": boolean } | { "setting": "mediaKeys", "value": boolean } | { "setting": "hotkeys", "value": Array<Hotkey> } | { "setting": "assistant", "value": AssistantSettings } | { "setting": "welcomed", "value": boolean } | { "setting": "automaticUpdates", "value": boolean } | { "setting": "cameBack", "value": boolean };

/**
 * Everything the user chose. Anything that touches Windows is off until chosen.
 */
export type Settings = { theme: Theme, defaultRoom: RoomId | null, 
/**
 * Rooms in the user's order. Rooms not listed follow by name.
 */
roomOrder: Array<RoomId>, pinnedRooms: Array<RoomId>, hiddenRooms: Array<RoomId>, 
/**
 * Speakers added by address, as "host" or "host:port".
 */
manualSpeakers: Array<string>, favoriteOrder: Array<ItemId>, 
/**
 * How far one key press or wheel step moves the volume, 1 to 10.
 */
volumeStep: number, volumeLocks: { [key in RoomId]: number }, startAtSignIn: boolean, mediaKeys: boolean, hotkeys: Array<Hotkey>, pcAudioRoute: PcAudioRoute | null, assistant: AssistantSettings, 
/**
 * The three steps of the first start were finished or skipped.
 */
welcomed: boolean, 
/**
 * Look for new versions and install them. Off means no update traffic at all.
 */
automaticUpdates: boolean, 
/**
 * The app was uninstalled with its settings kept, and is here again. The uninstall sets
 * it; the "Back together" screen clears it.
 */
cameBack: boolean, };

/**
 * What a pasted link points at.
 */
export type ShareLink = { service: MusicService, kind: ItemKind, 
/**
 * False when the Sonos system does not offer the service at all. True does not mean that
 * somebody signed in to it: only playing shows that.
 */
offered: boolean, };

/**
 * Current sound settings. A null value means the room does not support it.
 */
export type Sound = { 
/**
 * -10 to 10.
 */
bass: number | null, 
/**
 * -10 to 10.
 */
treble: number | null, loudness: boolean | null, 
/**
 * -100 (left) to 100 (right).
 */
balance: number | null, nightSound: boolean | null, 
/**
 * 0 is off. The highest level is `Capabilities.speechEnhancementLevels`.
 */
speechEnhancement: number | null, 
/**
 * 0 to 5.
 */
lipSync: number | null, surroundsEnabled: boolean | null, 
/**
 * -15 to 15.
 */
surroundTvLevel: number | null, 
/**
 * -15 to 15.
 */
surroundMusicLevel: number | null, surroundMusicMode: SurroundMusicMode | null, subEnabled: boolean | null, 
/**
 * -15 to 15.
 */
subLevel: number | null, 
/**
 * 0 (automatic) or 50 to 110 Hz.
 */
subCrossover: number | null, 
/**
 * -10 to 10.
 */
heightLevel: number | null, 
/**
 * Null when the room has no Trueplay tuning.
 */
trueplay: boolean | null, 
/**
 * 1 to 100: the level that full volume maps to.
 */
volumeLimit: number | null, outputFixed: boolean | null, };

/**
 * One sound setting to change. Ranges are those of `Sound`.
 */
export type SoundChange = { "setting": "bass", "value": number } | { "setting": "treble", "value": number } | { "setting": "loudness", "value": boolean } | { "setting": "balance", "value": number } | { "setting": "nightSound", "value": boolean } | { "setting": "speechEnhancement", "value": number } | { "setting": "lipSync", "value": number } | { "setting": "surroundsEnabled", "value": boolean } | { "setting": "surroundTvLevel", "value": number } | { "setting": "surroundMusicLevel", "value": number } | { "setting": "surroundMusicMode", "value": SurroundMusicMode } | { "setting": "subEnabled", "value": boolean } | { "setting": "subLevel", "value": number } | { "setting": "subCrossover", "value": number } | { "setting": "heightLevel", "value": number } | { "setting": "trueplay", "value": boolean } | { "setting": "volumeLimit", "value": number } | { "setting": "outputFixed", "value": boolean };

export type Source = { "kind": "none" } | { "kind": "queue" } | { "kind": "radio", name: string | null, } | { "kind": "tv", audioFormat: string | null, } | { "kind": "lineIn", room: RoomId, name: string | null, } | { "kind": "pcAudio" } | { "kind": "airPlay" } | { "kind": "other", name: string | null, };

/**
 * A source to switch to.
 */
export type SourceChoice = { "kind": "tv" } | { "kind": "lineIn", room: RoomId, } | { "kind": "queue" };

export type SpeakerUpdate = { available: boolean, version: string | null, };

export type SurroundMusicMode = "ambient" | "full";

/**
 * Everything the interface shows at a glance.
 */
export type System = { rooms: Array<Room>, groups: Array<Group>, 
/**
 * True when this is the last known state and no speaker has answered yet.
 */
stale: boolean, };

export type Theme = "system" | "light" | "dark";

/**
 * Titles come from speakers and services: untrusted text.
 */
export type Track = { title: string, artist: string | null, album: string | null, art: ArtId | null, 
/**
 * Station or show name, for radio.
 */
station: string | null, };

export type UpdateState = { "kind": "off" } | { "kind": "unknown" } | { "kind": "current" } | { "kind": "waiting", version: string, } | { "kind": "installing", version: string, } | { "kind": "available", version: string, };

/**
 * Payload of the `update-changed` event.
 */
export type UpdateStatus = { state: UpdateState, 
/**
 * What went wrong with the last check or update, in plain words.
 */
problem: string | null, };

/** Every command: its arguments and what it resolves to. It rejects with an ErrorReport. */
export interface Commands {
  /** The last known rooms, at once and without asking any speaker. Null on first use. */
  get_cached_system: { args: Record<string, never>; result: System | null };
  /** Rooms, groups, volumes and playback, read now. */
  get_system: { args: Record<string, never>; result: System };
  /** Search the network again, then read everything. */
  discover: { args: Record<string, never>; result: System };
  /** Add a speaker by "host" or "host:port", for networks that block discovery. */
  add_speaker: { args: { address: string }; result: System };
  /** Forget a speaker added by address. */
  remove_speaker: { args: { address: string }; result: null };
  /** Add `room` to the group `with` is in. */
  join_room: { args: { room: RoomId; with: RoomId }; result: null };
  /** Take one room out of its group. The others keep playing. */
  leave_group: { args: { room: RoomId }; result: null };
  /** Make the group of `coordinator` contain exactly `members` and the coordinator. */
  set_group_members: { args: { coordinator: RoomId; members: Array<RoomId> }; result: null };
  /** Group every room with `coordinator`. */
  group_all: { args: { coordinator: RoomId }; result: null };
  /** Put every room on its own. */
  ungroup_all: { args: Record<string, never>; result: null };
  /** Move what `from` plays to `to`. */
  move_playback: { args: { from: RoomId; to: RoomId; keepSourceJoined: boolean }; result: null };
  /** What can be bonded to or separated from this room now. */
  get_bonding_options: { args: { room: RoomId }; result: BondingOptions };
  /** Bond two rooms of the same model as one stereo room. */
  create_stereo_pair: { args: { left: RoomId; right: RoomId }; result: null };
  separate_stereo_pair: { args: { room: RoomId }; result: null };
  add_surrounds: { args: { room: RoomId; left: RoomId; right: RoomId }; result: null };
  /** Separate both surrounds. This resets Trueplay on the room. */
  remove_surrounds: { args: { room: RoomId }; result: null };
  add_sub: { args: { room: RoomId; sub: PlayerId }; result: null };
  remove_sub: { args: { room: RoomId; sub: PlayerId }; result: null };
  /** Everything about what the room's group plays, including the sleep timer. */
  get_playback: { args: { room: RoomId }; result: Playback };
  play: { args: { room: RoomId }; result: null };
  pause: { args: { room: RoomId }; result: null };
  stop: { args: { room: RoomId }; result: null };
  next_track: { args: { room: RoomId }; result: null };
  previous_track: { args: { room: RoomId }; result: null };
  seek: { args: { room: RoomId; seconds: number }; result: null };
  /** Jump by a number of seconds, back when negative. */
  skip: { args: { room: RoomId; seconds: number }; result: null };
  set_shuffle: { args: { room: RoomId; on: boolean }; result: null };
  set_repeat: { args: { room: RoomId; mode: RepeatMode }; result: null };
  set_crossfade: { args: { room: RoomId; on: boolean }; result: null };
  /** Null cancels the timer. */
  set_sleep_timer: { args: { room: RoomId; minutes: number | null }; result: null };
  /** Returns the level that was set. */
  set_room_volume: { args: { room: RoomId; level: number }; result: number };
  /** Change by single steps. Returns the new level. */
  adjust_room_volume: { args: { room: RoomId; delta: number }; result: number };
  set_room_mute: { args: { room: RoomId; muted: boolean }; result: null };
  /** Call once when a group slider drag starts, so rooms keep their balance. */
  begin_group_volume: { args: { room: RoomId }; result: null };
  /** Returns the level that was set. */
  set_group_volume: { args: { room: RoomId; level: number }; result: number };
  /** Returns the new level. */
  adjust_group_volume: { args: { room: RoomId; delta: number }; result: number };
  set_group_mute: { args: { room: RoomId; muted: boolean }; result: null };
  /** Set every room of the group to one level. */
  level_group: { args: { room: RoomId; level: number }; result: null };
  /** Hold a room at a level inside its group. Null unlocks it. */
  lock_room_volume: { args: { room: RoomId; level: number | null }; result: null };
  get_sound: { args: { room: RoomId }; result: Sound };
  set_sound: { args: { room: RoomId; change: SoundChange }; result: null };
  /** Set bass, treble and loudness back to their defaults. */
  reset_sound: { args: { room: RoomId }; result: Sound };
  rename_room: { args: { room: RoomId; name: string }; result: null };
  /** System details of every speaker in the room. */
  get_device_details: { args: { room: RoomId }; result: Array<DeviceDetails> };
  get_device_controls: { args: { room: RoomId }; result: DeviceControls };
  set_device_control: { args: { room: RoomId; change: DeviceControlChange }; result: null };
  /** Ask Sonos whether newer speaker software exists. Nothing is installed. */
  check_speaker_update: { args: Record<string, never>; result: SpeakerUpdate };
  switch_source: { args: { room: RoomId; source: SourceChoice }; result: null };
  /** Play an http or https stream. */
  play_url: { args: { room: RoomId; url: string; title: string | null }; result: null };
  get_autoplay: { args: { room: RoomId; source: AutoplaySource }; result: Autoplay };
  set_autoplay: { args: { room: RoomId; source: AutoplaySource; autoplay: Autoplay }; result: null };
  get_line_in: { args: { room: RoomId }; result: LineIn };
  set_line_in: { args: { room: RoomId; name: string; level: number }; result: null };
  get_queue: { args: { room: RoomId; offset: number; limit: number }; result: ItemPage };
  /** Play any item: a favorite, playlist, station, library entry or history entry. */
  play_item: { args: { room: RoomId; item: ItemId; mode: PlayMode }; result: null };
  /**
   * Jump to a 0-based place in the queue and play. With `update_id`, only while the
   * queue is still the one that was read.
   */
  play_queue_position: { args: { room: RoomId; index: number; updateId: number | null }; result: null };
  /** Remove items by 0-based index. */
  remove_from_queue: { args: { room: RoomId; indexes: Array<number>; updateId: number }; result: null };
  /** Move `count` items from `start` to before `insert_before`. All 0-based. */
  move_in_queue: { args: { room: RoomId; start: number; count: number; insertBefore: number; updateId: number }; result: null };
  /** With `update_id`, only while the queue is still the one that was read. */
  clear_queue: { args: { room: RoomId; updateId: number | null }; result: null };
  save_queue_as_playlist: { args: { room: RoomId; title: string }; result: SavedQueue };
  list_playlists: { args: Record<string, never>; result: Array<Item> };
  get_playlist: { args: { playlist: ItemId; offset: number; limit: number }; result: ItemPage };
  create_playlist: { args: { title: string }; result: Item };
  add_to_playlist: { args: { playlist: ItemId; item: ItemId }; result: null };
  remove_from_playlist: { args: { playlist: ItemId; indexes: Array<number>; updateId: number }; result: null };
  move_in_playlist: { args: { playlist: ItemId; from: number; to: number; updateId: number }; result: null };
  rename_playlist: { args: { playlist: ItemId; title: string }; result: null };
  delete_playlist: { args: { playlist: ItemId }; result: null };
  /** In the user's own order. */
  list_favorites: { args: Record<string, never>; result: Array<Item> };
  /** A Sonos playlist or a song from Apple Music. Returns once the speakers list it. */
  add_favorite: { args: { item: ItemId }; result: null };
  /** Add what the room plays now. */
  add_playing_to_favorites: { args: { room: RoomId }; result: null };
  remove_favorite: { args: { item: ItemId }; result: null };
  /** Kept by WTFSONOS. The official apps keep their own order. */
  set_favorite_order: { args: { items: Array<ItemId> }; result: null };
  list_radio_stations: { args: Record<string, never>; result: Array<Item> };
  add_radio_station: { args: { title: string; url: string }; result: null };
  remove_radio_station: { args: { item: ItemId }; result: null };
  /** List a library folder. Null lists the top level. */
  browse_library: { args: { container: ItemId | null; offset: number; limit: number }; result: ItemPage };
  /** Search the music library. The words are kept in the search history. */
  search_library: { args: { category: LibraryCategory; query: string; offset: number; limit: number }; result: ItemPage };
  /** Letters to jump to inside a library list. */
  get_library_index: { args: { container: ItemId }; result: Array<IndexEntry> };
  get_library_status: { args: Record<string, never>; result: LibraryStatus };
  reindex_library: { args: Record<string, never>; result: null };
  remove_library_share: { args: { share: ItemId }; result: null };
  /** Recognize a Spotify, Apple Music, TIDAL or Deezer link. */
  inspect_share_link: { args: { url: string }; result: ShareLink };
  play_share_link: { args: { room: RoomId; url: string; mode: PlayMode }; result: null };
  /** Newest first. */
  list_recently_played: { args: Record<string, never>; result: Array<HistoryEntry> };
  /** Newest first. */
  list_recent_searches: { args: Record<string, never>; result: Array<string> };
  clear_history: { args: Record<string, never>; result: null };
  list_alarms: { args: Record<string, never>; result: Array<Alarm> };
  create_alarm: { args: { alarm: AlarmSettings }; result: Alarm };
  update_alarm: { args: { id: AlarmId; alarm: AlarmSettings }; result: Alarm };
  set_alarm_enabled: { args: { id: AlarmId; enabled: boolean }; result: null };
  delete_alarm: { args: { id: AlarmId }; result: null };
  /** Snooze the alarm sounding in this room. */
  snooze_alarm: { args: { room: RoomId; minutes: number }; result: null };
  get_clock: { args: Record<string, never>; result: Clock };
  set_clock: { args: { clock: Clock }; result: null };
  list_presets: { args: Record<string, never>; result: Array<Preset> };
  /** A preset of the room's group as it is now. It is not saved. */
  capture_preset: { args: { room: RoomId; name: string }; result: PresetContents };
  /** Save a new preset, or replace the one with `id`. */
  save_preset: { args: { id: PresetId | null; preset: PresetContents }; result: Preset };
  apply_preset: { args: { id: PresetId }; result: null };
  delete_preset: { args: { id: PresetId }; result: null };
  /** Play a short announcement, then resume what each room was playing. */
  announce: { args: { rooms: Array<RoomId>; announcement: Announcement; volume: number | null }; result: null };
  get_settings: { args: Record<string, never>; result: Settings };
  change_setting: { args: { change: SettingChange }; result: Settings };
  list_audio_outputs: { args: Record<string, never>; result: Array<AudioOutput> };
  get_pc_audio: { args: Record<string, never>; result: PcAudioStatus };
  /** Tie a Windows output to a room. Null undoes it and restores the output's name. */
  set_pc_audio_route: { args: { route: PcAudioRoute | null }; result: PcAudioStatus };
  /**
   * Send what the PC plays now to a room, without a spare output. The rooms grouped
   * with it play too, unless `only_this_room` takes it out of its group meanwhile.
   */
  send_pc_sound: { args: { room: RoomId; onlyThisRoom: boolean }; result: PcAudioStatus };
  stop_pc_sound: { args: Record<string, never>; result: PcAudioStatus };
  list_mcp_clients: { args: Record<string, never>; result: Array<McpClient> };
  /** Show what would change. Nothing is written. */
  preview_mcp_client_change: { args: { client: McpClientId; server: McpServer; connect: boolean }; result: McpClientChange };
  apply_mcp_client_change: { args: { client: McpClientId; server: McpServer; connect: boolean; fingerprint: string }; result: McpClient };
  show_window: { args: { window: AppWindow }; result: null };
  hide_window: { args: { window: AppWindow }; result: null };
  quit_app: { args: Record<string, never>; result: null };
  get_app_info: { args: Record<string, never>; result: AppInfo };
  get_diagnostics: { args: Record<string, never>; result: Diagnostics };
  /** Start damaged files again from their defaults. The damaged ones are set aside. */
  repair_saved_data: { args: Record<string, never>; result: null };
  open_external_page: { args: { page: ExternalPage }; result: null };
  get_update_status: { args: Record<string, never>; result: UpdateStatus };
}

/** Every event and its payload. */
export interface Events {
  'system-changed': System;
  'connection-changed': ErrorReport | null;
  'content-changed': ContentChange;
  'settings-changed': Settings;
  'pc-audio-changed': PcAudioStatus;
  'action-failed': ErrorReport;
  'update-changed': UpdateStatus;
  'navigate': AppPage;
}
