![A colored pencil sketch of a theater stage. A speaker stands in the spotlight under a sign with light bulbs that says WTFSONOS, and a board below it: Windows Theatrical For Windows.](assets/logo/banner.webp)

<img src="assets/logo/logo.webp" width="150" align="right" alt="The WTFS logo">

# WTFSONOS

[![Release](https://img.shields.io/github/v/release/parthalon025/WTFSONOS?color=E8721A)](https://github.com/parthalon025/WTFSONOS/releases/latest)
[![Checks](https://github.com/parthalon025/WTFSONOS/actions/workflows/checks.yml/badge.svg?branch=main)](https://github.com/parthalon025/WTFSONOS/actions/workflows/checks.yml)
[![License: MIT](https://img.shields.io/badge/license-MIT-0A0A0A)](LICENSE)
![Windows 11](https://img.shields.io/badge/Windows-11-0A0A0A)
[![MCP server](https://img.shields.io/badge/MCP-server-0A0A0A)](#ai-assistants-mcp)

**Windows Theatrical For Windows**: a Sonos controller that lives next to the Windows clock.

It finds your speakers on your own network and controls rooms, groups, playback, volume, sound, the queue, playlists, favorites and alarms. It can play your PC's sound on a speaker, and AI assistants can use it through MCP. There is no account and no cloud.

> **Unofficial.** WTFSONOS is not affiliated with, endorsed by or supported by Sonos, Inc. "Sonos" is a trademark of Sonos, Inc.

[**Download**](https://github.com/parthalon025/WTFSONOS/releases/latest) · [Install](#install) · [Use](#use) · [AI assistants](#ai-assistants-mcp) · [Privacy](#privacy) · [Contribute](CONTRIBUTING.md)

![The full window with rooms, a group and volume sliders, in the dark theme](assets/screenshots/rooms-dark.webp)

| The flyout beside the clock | Sound settings, light theme |
|---|---|
| <img src="assets/screenshots/flyout-dark.webp" height="380" alt="The flyout with rooms and volume"> | <img src="assets/screenshots/sound-light.webp" height="380" alt="Bass, treble, loudness, Night Sound and Speech Enhancement"> |

The rooms and tracks in these pictures are made up.

## Features

- **Rooms:** group, ungroup, move the music, save groups and presets.
- **Music:** queue, Sonos playlists, favorites, radio, your own library, and pasted Spotify, Apple Music, TIDAL or Deezer links.
- **Sound:** volume for a room or a group, limits, EQ, Night Sound, Speech Enhancement, surrounds and sub.
- **PC sound:** choose a Sonos room as a Windows output.
- **Windows:** tray flyout, full window, mini player, hotkeys and media keys, light and dark, keyboard and screen reader.
- **AI assistants:** a local MCP server with a volume cap that assistants cannot change.
- **Clean:** no account, no tracking, one-button install, and an uninstall that takes back everything the app did. Only [records that Windows itself keeps](#remove-everything) stay.

What comes next is in the [issues](https://github.com/parthalon025/WTFSONOS/issues).

## Install

You need Windows 11, and speakers on the same network as the PC.

1. Download `WTFSONOS_<version>_x64-setup.exe` and `SHA256SUMS.txt` from the [releases](https://github.com/parthalon025/WTFSONOS/releases).
2. Check the download. The two values must match:

   ```powershell
   Get-FileHash .\WTFSONOS_*-setup.exe -Algorithm SHA256
   Get-Content .\SHA256SUMS.txt
   ```

3. Run the installer. The builds are not signed, so Windows SmartScreen warns about an unknown publisher: choose **More info**, then **Run anyway**, only after step 2 matched.

The installer has one page and one button. When it is ready, WTFSONOS opens and shows where its icon is.

It installs for your user only, into `%LOCALAPPDATA%\WTFSONOS`, without administrator rights. If Microsoft's WebView2 runtime is missing, the installer downloads it.

**To update or repair**, run an installer again. Your settings, connected assistants and startup entry stay, even while the app is open. An older installer changes nothing. If an install fails or is interrupted, the version you had still works, and running the installer again puts it right.

### Automatic updates

Once a day WTFSONOS looks for a newer version and installs it by itself, without a window. It waits until it is idle: no open window, no PC sound playing and no assistant connected. An assistant that is always open, such as Claude Desktop, therefore holds an update back until you close it.

Your settings stay. If the new version does not start, the previous one comes back by itself, and **Settings** says so. That version is not tried again.

To switch this off, open **Settings, Updates**. While it is off, nothing is asked or downloaded. A copy that you built yourself only tells you about a new version.

## Use

Click the WTFS icon beside the clock. The same controls open as a full window or a mini player.

- **No speakers found?** Some networks block discovery. Add a speaker by its address.
- **UPnP is switched off?** In the Sonos app open Settings, Privacy & Security, Connection Security and turn on UPnP.
- **Start at sign-in, media keys and global hotkeys** are off until you turn them on under Settings.

### PC sound

In **PC sound**, pick a Windows output you do not use and a room, then select that output in Windows: every program now plays in the room. When you choose another output, the speaker is released after 60 seconds and goes back to what it was playing. Without a spare output, **Send current sound** copies what the PC plays to a room.

A room in a group takes the whole group along. The app names those rooms first, and **Only in** plays in the chosen room alone, which joins its group again afterwards.

The sound arrives with a delay. It suits music, not video or games.

The first time, Windows Firewall asks whether WTFSONOS may be reached. Allow it on private networks, or the speaker cannot fetch the sound.

## AI assistants (MCP)

WTFSONOS has a local [MCP](https://modelcontextprotocol.io) server for Claude Code, Claude Desktop, Cursor and VS Code. It runs on your PC, and the assistant talks to it over standard input and output, not over the network.

Under **Settings, Assistants**, choose **Connect** next to a client. You see the change to its configuration file before it is made. To set up Claude Code yourself:

```powershell
claude mcp add --transport stdio --scope user wtfsonos -- "$env:LOCALAPPDATA\WTFSONOS\wtfsonos.exe" mcp
```

What an assistant cannot do:

- set a volume above your cap, which starts at 60 and changes only in the app
- pair or separate speakers
- play or save web addresses, or change a room's name, lights, locks, line-in and autoplay, unless you allow it under Settings, Assistants

PC sound tools need the tray app to be running.

### Sonos 27mcp

The same page can connect an assistant to Sonos 27mcp, the official Sonos server, alone or together with WTFSONOS. It can also find music in your streaming services. It needs a Sonos sign-in, which the assistant keeps, it goes through the Sonos cloud, and it does not follow your volume cap. WTFSONOS only writes the address into the assistant's settings file. For Claude Desktop it opens the connectors page of your account instead.

## What it contacts

| What | Why | Switch it off |
|---|---|---|
| Your speakers, on your own network | To control them | |
| `github.com` and the GitHub server that holds the downloads | To look for a newer version, once a day, and to download it | **Settings, Updates** |

Nothing else, unless you click a link or connect an assistant. The installer downloads Microsoft's WebView2 runtime when it is missing. [SECURITY.md](SECURITY.md) has the details, and how an update is checked.

## Privacy

- WTFSONOS sends nothing to its authors or to Sonos. It has no account and no telemetry. GitHub sees your internet address when the app looks for an update.
- It talks to your speakers on your own network. Album art comes from the speakers. PC sound and announcements are served from your PC, only to the speakers that are to play them.
- Settings, presets, recently played items and searches are files in `%APPDATA%\io.github.parthalon025.wtfsonos`. The interface's browser cache is in `%LOCALAPPDATA%\io.github.parthalon025.wtfsonos`.
- Before an assistant's settings file is changed, a copy goes to the data folder. It can hold keys of other servers. An uninstall deletes the copies, also when you keep your settings.
- The diagnostics page and the log stay on your PC.
- **An AI assistant you connect** reads room names, titles and what is playing, and handles them the way that assistant handles everything else, which may mean sending them to its provider.
- Links to help or the project page open in your browser only when you click them.

## Remove everything

Open Windows **Settings, Apps, Installed apps**, and uninstall WTFSONOS. It asks one question: choose **Remove everything**. **Keep my settings** leaves your settings, presets, history and the interface's cache for a later install: the app then says **Back together**, with everything as it was except connected assistants, which you connect again. **Stay together** changes nothing. If Windows Firewall has rules for the app, it also offers to remove those, which needs an administrator.

Removing everything takes away the program and its shortcuts, your settings and cache, the startup entry, the notification and tray icon entries, and the entries in AI clients. A renamed Windows output gets its own name back, a changed default output is restored, and a speaker playing PC sound goes back to what it played before, without starting it.

What stays:

- What you saved on the speakers themselves: playlists, favorites, alarms, groups and sound settings.
- Records Windows keeps about every program it has run, such as its lists for Windows Backup and the Start menu.

**Silent removal**, for example by an administrator, run as the user who installed it:

```powershell
& "$env:LOCALAPPDATA\WTFSONOS\uninstall.exe" /S /DELETEAPPDATA
```

The command returns before the uninstall has finished. A silent uninstall cannot ask for elevation, so it leaves the firewall rules. Delete them from an administrator terminal:

```powershell
netsh advfirewall firewall delete rule name=all program="$env:LOCALAPPDATA\WTFSONOS\wtfsonos.exe"
```

[SECURITY.md](SECURITY.md) lists everything the app contacts and listens on, and how to report a vulnerability.

## Development

[CONTRIBUTING.md](CONTRIBUTING.md) says how to set up and send a change. [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) explains how the code is organized.

| To | Run |
|---|---|
| Build the installer | `npm ci` in `ui`, then `node src-tauri/installer/build.mjs` |
| See the pages of the installer, without installing | `node src-tauri/installer/preview.mjs <folder>` saves pictures of them |
| Update the third-party licenses | `node src-tauri/installer/licenses.mjs` |
| Test every kind of install and uninstall, by itself | `node src-tauri/installer/acceptance.mjs pack <folder> <setup.exe>`, then open the two `.wsb` files in that folder in the Windows Sandbox, or run its `start.cmd` on a clean PC |
| Test install and uninstall by hand, on a PC without WTFSONOS | `node src-tauri/installer/acceptance.mjs run <setup.exe>` |
| Test an update by hand, on a PC without WTFSONOS | `node src-tauri/installer/acceptance.mjs upgrade <old-setup.exe> <new-setup.exe>` |

The acceptance tests record files, registry, startup entries, sound outputs, firewall rules and assistant configurations, install, uninstall and compare. Any difference fails. The folder that `pack` makes needs nothing else on the PC. The tests by hand wait while you use the app, for what only a person can do, such as naming a sound output after a room.

### Release

The version stands in two files, `ui/package.json` and `Cargo.toml` under `[workspace.package]`. Change both: the checks and the release fail while they differ, because every installed copy would take such an update back.

A tag `vX.Y.Z` that matches the version makes a draft release with the installer, `latest.json` and the SHA-256 sum. No key or secret is needed: installed copies take an installer only from this repository, over HTTPS, and only with the checksum in `latest.json`. Test the installer, then publish the draft: from then on, installed copies update themselves to it. A tag with a hyphen, such as `v1.0.0-beta.1`, makes a pre-release, which they never take.

## License

[MIT](LICENSE). The logo and banner were made with Higgsfield, an AI image service. They are not marks of Sonos. The software WTFSONOS includes is listed in [THIRD-PARTY-LICENSES.txt](THIRD-PARTY-LICENSES.txt).
