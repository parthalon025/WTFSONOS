//! The one list of commands. The `Controller` trait, the Tauri commands and the TypeScript bindings
//! are all generated from the two tables here, so they cannot disagree.
//!
//! A table reads: module, then `/// doc`, `name(argument: Type) -> Result;`. Each command is
//! implemented by the free function `name` in the module it is listed under.
//!
//! Callers of the tables must have `types::*` in scope.

/// Speaker commands. Modules live in `controller/`.
#[macro_export]
macro_rules! with_speaker_commands {
    ($callback:path) => {
        $callback! {
            control::system {
                /// The last known rooms, at once and without asking any speaker. Null on first use.
                get_cached_system() -> Option<System>;
                /// Rooms, groups, volumes and playback, read now.
                get_system() -> System;
                /// Search the network again, then read everything.
                discover() -> System;
                /// Add a speaker by "host" or "host:port", for networks that block discovery.
                add_speaker(address: String) -> System;
                /// Forget a speaker added by address.
                remove_speaker(address: String) -> ();
            }
            control::groups {
                /// Add `room` to the group `with` is in.
                join_room(room: RoomId, with: RoomId) -> ();
                /// Take one room out of its group. The others keep playing.
                leave_group(room: RoomId) -> ();
                /// Make the group of `coordinator` contain exactly `members` and the coordinator.
                set_group_members(coordinator: RoomId, members: Vec<RoomId>) -> ();
                /// Group every room with `coordinator`.
                group_all(coordinator: RoomId) -> ();
                /// Put every room on its own.
                ungroup_all() -> ();
                /// Move what `from` plays to `to`.
                move_playback(from: RoomId, to: RoomId, keep_source_joined: bool) -> ();
            }
            control::bonding {
                /// What can be bonded to or separated from this room now.
                get_bonding_options(room: RoomId) -> BondingOptions;
                /// Bond two rooms of the same model as one stereo room.
                create_stereo_pair(left: RoomId, right: RoomId) -> ();
                separate_stereo_pair(room: RoomId) -> ();
                add_surrounds(room: RoomId, left: RoomId, right: RoomId) -> ();
                /// Separate both surrounds. This resets Trueplay on the room.
                remove_surrounds(room: RoomId) -> ();
                add_sub(room: RoomId, sub: PlayerId) -> ();
                remove_sub(room: RoomId, sub: PlayerId) -> ();
            }
            control::playback {
                /// Everything about what the room's group plays, including the sleep timer.
                get_playback(room: RoomId) -> Playback;
                play(room: RoomId) -> ();
                pause(room: RoomId) -> ();
                stop(room: RoomId) -> ();
                next_track(room: RoomId) -> ();
                previous_track(room: RoomId) -> ();
                seek(room: RoomId, seconds: u32) -> ();
                /// Jump by a number of seconds, back when negative.
                skip(room: RoomId, seconds: i32) -> ();
                set_shuffle(room: RoomId, on: bool) -> ();
                set_repeat(room: RoomId, mode: RepeatMode) -> ();
                set_crossfade(room: RoomId, on: bool) -> ();
                /// Null cancels the timer.
                set_sleep_timer(room: RoomId, minutes: Option<u32>) -> ();
            }
            control::volume {
                /// Returns the level that was set.
                set_room_volume(room: RoomId, level: u8) -> u8;
                /// Change by single steps. Returns the new level.
                adjust_room_volume(room: RoomId, delta: i8) -> u8;
                set_room_mute(room: RoomId, muted: bool) -> ();
                /// Call once when a group slider drag starts, so rooms keep their balance.
                begin_group_volume(room: RoomId) -> ();
                /// Returns the level that was set.
                set_group_volume(room: RoomId, level: u8) -> u8;
                /// Returns the new level.
                adjust_group_volume(room: RoomId, delta: i8) -> u8;
                set_group_mute(room: RoomId, muted: bool) -> ();
                /// Set every room of the group to one level.
                level_group(room: RoomId, level: u8) -> ();
                /// Hold a room at a level inside its group. Null unlocks it.
                lock_room_volume(room: RoomId, level: Option<u8>) -> ();
            }
            control::sound {
                get_sound(room: RoomId) -> Sound;
                set_sound(room: RoomId, change: SoundChange) -> ();
                /// Set bass, treble and loudness back to their defaults.
                reset_sound(room: RoomId) -> Sound;
            }
            control::device {
                rename_room(room: RoomId, name: String) -> ();
                /// System details of every speaker in the room.
                get_device_details(room: RoomId) -> Vec<DeviceDetails>;
                get_device_controls(room: RoomId) -> DeviceControls;
                set_device_control(room: RoomId, change: DeviceControlChange) -> ();
                /// Ask Sonos whether newer speaker software exists. Nothing is installed.
                check_speaker_update() -> SpeakerUpdate;
            }
            control::sources {
                switch_source(room: RoomId, source: SourceChoice) -> ();
                /// Play an http or https stream.
                play_url(room: RoomId, url: String, title: Option<String>) -> ();
                get_autoplay(room: RoomId, source: AutoplaySource) -> Autoplay;
                set_autoplay(room: RoomId, source: AutoplaySource, autoplay: Autoplay) -> ();
                get_line_in(room: RoomId) -> LineIn;
                set_line_in(room: RoomId, name: String, level: u8) -> ();
            }
            library::queue {
                get_queue(room: RoomId, offset: u32, limit: u32) -> ItemPage;
                /// Play any item: a favorite, playlist, station, library entry or history entry.
                play_item(room: RoomId, item: ItemId, mode: PlayMode) -> ();
                /// Jump to a 0-based place in the queue and play. With `update_id`, only while the
                /// queue is still the one that was read.
                play_queue_position(room: RoomId, index: u32, update_id: Option<u32>) -> ();
                /// Remove items by 0-based index.
                remove_from_queue(room: RoomId, indexes: Vec<u32>, update_id: u32) -> ();
                /// Move `count` items from `start` to before `insert_before`. All 0-based.
                move_in_queue(room: RoomId, start: u32, count: u32, insert_before: u32, update_id: u32) -> ();
                /// With `update_id`, only while the queue is still the one that was read.
                clear_queue(room: RoomId, update_id: Option<u32>) -> ();
                save_queue_as_playlist(room: RoomId, title: String) -> SavedQueue;
            }
            library::playlists {
                list_playlists() -> Vec<Item>;
                get_playlist(playlist: ItemId, offset: u32, limit: u32) -> ItemPage;
                create_playlist(title: String) -> Item;
                add_to_playlist(playlist: ItemId, item: ItemId) -> ();
                remove_from_playlist(playlist: ItemId, indexes: Vec<u32>, update_id: u32) -> ();
                move_in_playlist(playlist: ItemId, from: u32, to: u32, update_id: u32) -> ();
                rename_playlist(playlist: ItemId, title: String) -> ();
                delete_playlist(playlist: ItemId) -> ();
            }
            library::favorites {
                /// In the user's own order.
                list_favorites() -> Vec<Item>;
                /// A Sonos playlist or a song from Apple Music. Returns once the speakers list it.
                add_favorite(item: ItemId) -> ();
                /// Add what the room plays now.
                add_playing_to_favorites(room: RoomId) -> ();
                remove_favorite(item: ItemId) -> ();
                /// Kept by WTFSONOS. The official apps keep their own order.
                set_favorite_order(items: Vec<ItemId>) -> ();
            }
            library::radio {
                list_radio_stations() -> Vec<Item>;
                add_radio_station(title: String, url: String) -> ();
                remove_radio_station(item: ItemId) -> ();
            }
            library::browse {
                /// List a library folder. Null lists the top level.
                browse_library(container: Option<ItemId>, offset: u32, limit: u32) -> ItemPage;
                /// Search the music library. The words are kept in the search history.
                search_library(category: LibraryCategory, query: String, offset: u32, limit: u32) -> ItemPage;
                /// Letters to jump to inside a library list.
                get_library_index(container: ItemId) -> Vec<IndexEntry>;
                get_library_status() -> LibraryStatus;
                reindex_library() -> ();
                remove_library_share(share: ItemId) -> ();
            }
            library::share_links {
                /// Recognize a Spotify, Apple Music, TIDAL or Deezer link.
                inspect_share_link(url: String) -> ShareLink;
                play_share_link(room: RoomId, url: String, mode: PlayMode) -> ();
            }
            library::history {
                /// Newest first.
                list_recently_played() -> Vec<HistoryEntry>;
                /// Newest first.
                list_recent_searches() -> Vec<String>;
                clear_history() -> ();
            }
            library::alarms {
                list_alarms() -> Vec<Alarm>;
                create_alarm(alarm: AlarmSettings) -> Alarm;
                update_alarm(id: AlarmId, alarm: AlarmSettings) -> Alarm;
                set_alarm_enabled(id: AlarmId, enabled: bool) -> ();
                delete_alarm(id: AlarmId) -> ();
                /// Snooze the alarm sounding in this room.
                snooze_alarm(room: RoomId, minutes: u32) -> ();
                get_clock() -> Clock;
                set_clock(clock: Clock) -> ();
            }
            library::presets {
                list_presets() -> Vec<Preset>;
                /// A preset of the room's group as it is now. It is not saved.
                capture_preset(room: RoomId, name: String) -> PresetContents;
                /// Save a new preset, or replace the one with `id`.
                save_preset(id: Option<PresetId>, preset: PresetContents) -> Preset;
                apply_preset(id: PresetId) -> ();
                delete_preset(id: PresetId) -> ();
            }
            library::announcements {
                /// Play a short announcement, then resume what each room was playing.
                announce(rooms: Vec<RoomId>, announcement: Announcement, volume: Option<u8>) -> ();
            }
        }
    };
}

/// Commands about this PC and this app. Modules live in `src-tauri/src/app_commands/`.
/// The MCP server cannot reach them.
#[macro_export]
macro_rules! with_app_commands {
    ($callback:path) => {
        $callback! {
            settings {
                get_settings() -> Settings;
                change_setting(change: SettingChange) -> Settings;
            }
            pc_audio {
                list_audio_outputs() -> Vec<AudioOutput>;
                get_pc_audio() -> PcAudioStatus;
                /// Tie a Windows output to a room. Null undoes it and restores the output's name.
                set_pc_audio_route(route: Option<PcAudioRoute>) -> PcAudioStatus;
                /// Send what the PC plays now to a room, without a spare output. The rooms grouped
                /// with it play too, unless `only_this_room` takes it out of its group meanwhile.
                send_pc_sound(room: RoomId, only_this_room: bool) -> PcAudioStatus;
                stop_pc_sound() -> PcAudioStatus;
            }
            assistants {
                list_mcp_clients() -> Vec<McpClient>;
                /// Show what would change. Nothing is written.
                preview_mcp_client_change(client: McpClientId, server: McpServer, connect: bool) -> McpClientChange;
                apply_mcp_client_change(client: McpClientId, server: McpServer, connect: bool, fingerprint: String) -> McpClient;
            }
            windows {
                show_window(window: AppWindow) -> ();
                hide_window(window: AppWindow) -> ();
                quit_app() -> ();
            }
            system {
                get_app_info() -> AppInfo;
                get_diagnostics() -> Diagnostics;
                /// Start damaged files again from their defaults. The damaged ones are set aside.
                repair_saved_data() -> ();
                open_external_page(page: ExternalPage) -> ();
                get_update_status() -> UpdateStatus;
            }
        }
    };
}
