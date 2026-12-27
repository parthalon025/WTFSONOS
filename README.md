# WTFSONOS

**Windows Theatrical For Windows**: a Sonos controller that lives next to the Windows clock.

It finds your speakers on your own network and controls rooms, groups, playback, volume, sound, the queue, playlists, favorites and alarms. It can play your PC's sound on a speaker, and AI assistants can use it through MCP. There is no account and no cloud.

> **Unofficial.** WTFSONOS is not affiliated with, endorsed by or supported by Sonos, Inc. "Sonos" is a trademark of Sonos, Inc.

In development: no version is released yet. The specification is [issue 1](https://github.com/parthalon025/WTFSONOS/issues/1).

## Install

You need Windows 11, and speakers on the same network as the PC.

1. Download `WTFSONOS_<version>_x64-setup.exe` and `SHA256SUMS.txt` from the [releases](https://github.com/parthalon025/WTFSONOS/releases).
2. Check the download. The two values must match:

   ```powershell
   Get-FileHash .\WTFSONOS_*-setup.exe -Algorithm SHA256
   Get-Content .\SHA256SUMS.txt
   ```

3. Run the installer. The builds are not signed, so Windows SmartScreen warns about an unknown publisher: choose **More info**, then **Run anyway**, only after step 2 matched.

It installs for your user only, into `%LOCALAPPDATA%\WTFSONOS`, without administrator rights. If Microsoft's WebView2 runtime is missing, the installer downloads it.

**To update**, run the new installer and choose **Do not uninstall**. Your settings, connected assistants and startup entry stay. The other choice, **Uninstall before installing**, removes the startup entry and the assistant connections.

## Use

Click the WTFS icon beside the clock. The same controls open as a full window or a mini player.

- **No speakers found?** Some networks block discovery. Add a speaker by its address.
- **UPnP is switched off?** In the Sonos app open Settings, Privacy & Security, Connection Security and turn on UPnP.
- **Start at sign-in, media keys and global hotkeys** are off until you turn them on under Settings.

### PC sound

In **PC sound**, pick a Windows output you do not use and a room, then select that output in Windows: every program now plays in the room. When you choose another output, the speaker is released after 60 seconds and goes back to what it was playing. Without a spare output, **Send current sound** copies what the PC plays to a room.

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
- play web addresses, or rename rooms and change lights and locks, unless you allow it under Settings, Assistants

PC sound tools need the tray app to be running.

## Privacy

- WTFSONOS sends nothing to its authors or to Sonos. It has no account, telemetry or update check of its own.
- It talks to your speakers on your own network. Album art comes from the speakers. PC sound and announcements are served from your PC, only to the speakers that are to play them.
- Settings, presets, recently played items and searches are files in `%APPDATA%\io.github.parthalon025.wtfsonos`. The interface's browser cache is in `%LOCALAPPDATA%\io.github.parthalon025.wtfsonos`.
- The diagnostics page stays on your PC.
- **An AI assistant you connect** reads room names, titles and what is playing, and handles them the way that assistant handles everything else, which may mean sending them to its provider.
- Links to help or the project page open in your browser only when you click them.

## Remove everything

Open Windows **Settings, Apps, Installed apps**, and uninstall WTFSONOS. Tick **Delete the application data**, and accept the question about firewall rules, which needs an administrator.

This removes the program and its shortcuts, your settings and cache, the startup entry, the notification and tray icon entries, and the entries in AI clients. A renamed Windows output gets its own name back, a changed default output is restored, and a speaker playing PC sound goes back to what it played before, without starting it.

What stays:

- What you saved on the speakers themselves: playlists, favorites, alarms, groups and sound settings.
- Records Windows keeps about every program it has run.

**Silent removal**, for example by an administrator, run as the user who installed it:

```powershell
& "$env:LOCALAPPDATA\WTFSONOS\uninstall.exe" /S /DELETEAPPDATA
```

The command returns before the uninstall has finished. A silent uninstall cannot ask for elevation, so it leaves the firewall rules. Delete them from an administrator terminal:

```powershell
netsh advfirewall firewall delete rule name=all program="$env:LOCALAPPDATA\WTFSONOS\wtfsonos.exe"
```

## Development

You need Rust, Node.js and the Visual Studio C++ build tools. `node scripts/check.mjs` runs every check. [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) explains how the code is organised.

| To | Run |
|---|---|
| Build the installer | `npm ci` in `ui`, then `ui\node_modules\.bin\tauri.cmd build` |
| Update the third-party licences | `node src-tauri/installer/licenses.mjs` |
| Test install and uninstall on a PC without WTFSONOS | `node src-tauri/installer/acceptance.mjs run <setup.exe>` |

The acceptance test records files, registry, startup entries, sound outputs, firewall rules and assistant configurations, installs, waits while you use the app, uninstalls and compares. Any difference fails.

A tag `vX.Y.Z` that matches the version in `ui/package.json` makes a draft release with an unsigned installer and its SHA-256 sum.

## Licence

[MIT](LICENSE). The software WTFSONOS includes is listed in [THIRD-PARTY-LICENSES.txt](THIRD-PARTY-LICENSES.txt).
