# Changelog

All notable changes are listed here. The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versions follow [Semantic Versioning](https://semver.org/).

## [1.0.0] - 2026-12-28

The first version.

### Added

- Tray app for Windows 11 with a flyout beside the clock, a full window and a mini player.
- Speaker discovery on the local network, and adding a speaker by address.
- Rooms and groups, playback, volume with per-speaker limits and locks, sound settings, and the settings of each speaker.
- Queue, Sonos playlists, favorites, saved radio, the music library, share links, alarms, presets, history and announcements.
- PC sound: a Windows output that plays in a Sonos room.
- A local MCP server for AI assistants, with a volume cap they cannot change, and a switch for each assistant to use Sonos 27mcp.
- Three first steps: find the icon, find the rooms, press play.
- Automatic updates from the published releases on GitHub, with a switch. They wait until the app is idle, are checked against the SHA-256 checksum of the release, and the previous version comes back when the new one does not start.
- Per-user installer with one button that needs no administrator rights, and repairs and updates in place. A failed or interrupted install leaves the version you had.
- An uninstall that asks one question, keeps your settings or removes everything, and restores what the app changed. Installing again after keeping your settings says so.

### Not in this version yet

- Sending recorded clips to the speakers' own announcement service, until it is tested on real speakers.
- Adding an album or a radio station to the favorites, or a song from anywhere but Apple Music, for the same reason. A Sonos playlist and a song from Apple Music can be added.

[1.0.0]: https://github.com/parthalon025/WTFSONOS/releases/tag/v1.0.0
