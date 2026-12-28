# Architecture

WTFSONOS is one Windows program. It talks to Sonos speakers over local UPnP, plays PC sound on them, and serves MCP to AI assistants. The specification is issue 1.

## Modules

```
ui/                  React. Calls the Backend interface, nothing else.
   | Tauri commands and events
src-tauri/           The program. Windows, tray, hotkeys, start modes.
   |            \
   |             crates/mcp        MCP tools, connecting AI clients
   |            /        \
crates/pc-audio ----------+        Windows sound, clips, local web server
   |
crates/core          Every speaker command. No Windows code, no interface code.

crates/fake-sonos    A pretend household on 127.0.0.1. Tests only.
```

The program has four start modes, chosen in `src-tauri/src/lib.rs` before any window or single-instance code:

| Command | Mode |
|---|---|
| `wtfsonos.exe` | Tray app |
| `wtfsonos.exe mcp` | MCP over standard input and output. A separate process for each client. |
| `wtfsonos.exe --uninstall-cleanup` | Undo every change to Windows |
| `wtfsonos.exe --finish-update` | Install a new version while the app is closed. See "Updates". |

### Inside the core

| File | Does |
|---|---|
| `commands.rs` | The list of all commands. See "The contract". |
| `controller/` | The `Controller` trait and `SonosController`, one file per topic |
| `household.rs` | Sends a request to a room, a coordinator, one player or any speaker. Repairs a stale topology and retries once. Enforces assistant limits. |
| `soap/` | One request to one speaker: envelope, escaping, timeout, UPnP-off detection |
| `topology.rs` | Parses `ZoneGroupState`. Folds bonded speakers into rooms. |
| `discovery.rs` | The `Discovery` trait; `NetworkDiscovery` joins speakers added by address, the last known rooms and an SSDP search |
| `didl.rs` | Reads and writes DIDL-Lite, and `H:MM:SS` times |
| `store.rs` | JSON files in `%APPDATA%\io.github.parthalon025.wtfsonos` |
| `clips.rs` | The `ClipHost` trait, implemented by `pc-audio` |
| `error.rs`, `events.rs`, `types/` | Errors, event names and every shared type |

### Inside the shell

| File | Does |
|---|---|
| `app.rs`, `state.rs` | Starts the tray app and holds what every command shares. Every end of the app, Windows signing out included, first releases the speaker that plays PC sound |
| `speaker_commands.rs`, `app_commands/` | The Tauri commands, and which events follow them |
| `poller.rs` | Reads the speakers every second while a window is open, every 5 seconds otherwise. Also notices lists changed elsewhere and a new text size |
| `window.rs`, `placement.rs` | The three windows, and where the flyout goes |
| `tray.rs`, `playing.rs` | The icon, its menu and its tooltip; which group they are about |
| `actions.rs`, `media.rs` | Hotkeys, media keys and the Windows media panel. A failure opens the flyout and says why |
| `log.rs` | Warnings, in `logs/` in the data folder. The diagnostics page shows the end of it |
| `art.rs` | The `art` address |
| `updates/` | Automatic updates. See "Updates" |
| `desktop.rs` | The `Desktop` trait: every change to Windows outside our windows. Tests use a pretend one. |

## The contract

`crates/core/src/commands.rs` holds two tables. Everything else is generated from them:

- the `Controller` trait, and its implementation, which calls the function `name` in the module the table lists it under
- one Tauri command per row
- `ui/src/contract/bindings.ts`, with every type, command and event

**To write a command**, replace the body of its function. A function that is not written returns `Error::NotImplemented`. `controller/control/playback.rs` has `play` as an example, and `src-tauri/src/app_commands/settings.rs` has one for the app.

**To change the contract**, edit the table or a type, run `node scripts/check.mjs --update-bindings`, and follow the compiler: Rust and the mock backend both stop building until they match. Report the change to the other lanes.

Rules:

- **Rooms.** A `RoomId` is the id of the room's primary player. Every command takes a room, never an address or a group id. A group command works from any room in the group.
- **Names.** `Controller::find_room` turns what a person or assistant calls a room or group into its `RoomId`. The MCP tools take those names.
- **JSON** is camelCase. Command names are snake_case.
- **Lists** count from 0. UPnP counts from 1: convert next to the request.
- **Editing a list** needs the `updateId` of the page it was read from. An outdated one gives `ListChanged`.
- **Item ids** are opaque. `play_item` accepts any `Item.id`, whichever list it came from.
- **Text from speakers** (titles, room names) is untrusted.
- **Events.** The interface shows what `system-changed` says. A command does not return the new state.

### Errors

A command fails with an `ErrorReport`: `kind`, `message` (what happened) and `nextStep` (what to do). Rust code returns `Error`. Never put an address or a speaker id in an error.

### Requests to speakers

Use `c.household.call(to, service, action, args)`. Never build a `SoapClient` in a command. A request to a coordinator first reads the groups again when the last read is more than 5 seconds old: a speaker that left a group would otherwise let the command act on the old group without an error.

| `To` | For |
|---|---|
| `Room` | Volume, sound, device settings, joining, leaving |
| `Coordinator` | Playback, queue, group volume |
| `Player` | One exact speaker, such as a satellite |
| `Any` | Household lists: favorites, playlists, alarms |

`call` adds `InstanceID`, escapes values and turns error codes into `Error`. After error 701, 712 or 800 from a group command, or when no connection was made, it reads the topology again. It resends once, and only if the target changed. A request that timed out is never resent, because the speaker may have acted on it. Call `household.refresh()` after a command that changes groups or bonding.

### What real speakers do with lists

- **In shuffle mode `AddURIToQueue` scatters the songs**, those of a playlist one by one, and `FirstTrackNumberEnqueued` does not say where. With `EnqueueAsNext` the first lands right behind the current song and the others anywhere. The songs that were there keep their order. Never act on the returned number.
- **An outdated `UpdateID` is refused with error 1028**, which is `Error::ListChanged`. An addition takes no `UpdateID`.
- **A move in shuffle mode acts on the shown order and stays.** Whether switching shuffle off and on reorders the queue is not known, so nothing relies on it for a queue that is kept.
- **A queued track can get another address** (`x-sonos-http` becomes `x-sonosapi-hls-static`). Compare tracks with `items::song`, the id inside the address.
- **An edit by position names the song too.** Item ids carry the place and the song; `edit_queue` and `delete_saved_item` check them, or an `updateId`, before anything changes.
- **A new or removed favorite is listed only after some seconds.** `library/favorites.rs` waits for it with a limit, shows the change as made meanwhile (`History::favorite_changes`, shared with the MCP processes) and does not add twice. Once the list shows the change, only the list counts.
- **`SaveQueue` can leave songs out** (134 were saved as 130). Never use a saved playlist as the only copy of a queue; say how many were left out.

### Editing a queue

Everything that edits a queue is in `library/queue.rs`, under these rules:

- **One edit at a time, and the last press wins.** `queue::turn` gives turns in the order they were asked for, one line for each coordinator. Behind it is a lock on a file in the data folder, which holds between the window and the MCP processes but knows no order. Whatever chooses a source takes a turn too, before it asks a speaker anything. It waits up to 12 seconds, then says so (`Error::Busy`). Favorites and announcements use the same kind of turn. In the interface, `run` in `state.tsx` ignores a command of `ONCE` that only repeats the latest press while it runs.
- **What only this PC keeps never stops the music.** Without the lock file, or with a damaged history, a warning is logged (`or_warn`).
- **A room that is put back** takes a turn for at most 5 seconds. When somebody chose something else meanwhile, only its volume is put back (`snapshot::restore`).
- **Every removal and move carries the `UpdateID` of the queue it was planned on.** A move does not return the new id: the part of the queue that the next move is about is read again and compared. Anything unexpected ends the edit.
- **Requests go to `To::Room(lead)`**, not to whoever leads by now. A room that lost the lead refuses them, and no other queue is touched.
- **What was added is found by comparing the queue before and after**, as a sequence on both sides of the current song (`library/order.rs`). Songs can be in a queue more than once, so never look for "the song".
- **"Replace" adds first.** When the old songs are still one block, they go in one request. Otherwise the whole queue goes and the music is added again. An error says what the queue holds then (`Error::Unfinished`).
- **A lost answer** to an addition or a removal is settled by reading the list again. An addition by its length (`add_once`), a removal or a move by a checksum of the songs and their order (`settle`), which another app's edit cannot match by chance. When that does not tell, the result is said to be unknown. Never tell a person to try again.
- **The place to return to after radio is a song** with its neighbours (`QueuePlace`), not a number.

Removing a whole queue with `RemoveTrackRangeFromQueue` is not confirmed on real speakers. It is tried first because `RemoveAllTracksFromQueue` takes no `UpdateID`; that one follows when a speaker refuses the range.

### Limits on assistants

`Caller::Assistant` is set only by the MCP mode. `household.rs` then:

- lowers any volume in `SetVolume`, `SetGroupVolume`, `SetAutoplayVolume`, `CreateAlarm` and `UpdateAlarm` to the cap, read from the settings each time. `SetVolume` on the `LF` and `RF` channels is the balance, in percent, and is left alone
- refuses bonding, relative volume, fixed output and the speaker's volume limit
- refuses renaming, status light, touch lock, line-in and autoplay settings unless `allowRoomSetup` is on

`put_back` skips the cap, for a level that was read from the speaker itself: an alarm of which only the switch or the length changes, and a room after an announcement. Never give it a level that a tool named.

Three things it cannot see, which the lanes must handle and test:

1. `SetGroupVolume` moves rooms in proportion, so one room can pass the cap while the group stays below it. For an assistant, `volume.rs` therefore never sends it: it sets each room of the group by itself. Change group volume through the `Controller`, never with `household.call`.
2. An adjustment by an assistant must read the volume and set an absolute one.
3. The announcement service on port 1443 does not go through `call`. `announcements.rs` must apply the cap itself.

### Data files

`Store::update` takes a lock, reads the latest file, applies the change and swaps the file in one step. Several processes can use it at once. A damaged file, or one from a newer version, is an error and is left untouched. `Store::repair` starts a damaged one again, from the diagnostics page and only after a question. Damaged settings do not hide the rooms. The rules for adding fields are on `store::Document`.

| Document | Holds |
|---|---|
| `Settings` | The user's choices |
| `Presets`, `History` | Presets; played items, searches and each queue's last song |
| `LastSystem` | The last known rooms and where they answered. `get_system` writes it, `get_cached_system` and discovery read it. |
| `PcAudioRestore` | What to put back: output names, the default output, and one entry for each room that PC sound took. **Write it before changing Windows.** |

`updates.json` holds the version that did not work here, and how often an installer failed. Only `updates/trial.rs` uses it, and it starts again by itself when it is damaged.

### Events

Names are constants in `events.rs`. The shell sends them.

| Event | When |
|---|---|
| `system-changed` | The poller read a different `System` |
| `connection-changed` | The speakers stopped answering (a report) or answer again (null) |
| `content-changed` | A command changed a list, or one was found changed elsewhere |
| `settings-changed` | A setting was saved |
| `pc-audio-changed` | `LocalPcAudio::changes` fired |
| `action-failed` | A hotkey, media key or tray command failed (a report) |
| `update-changed` | A new version was found, or something happened to it |
| `navigate` | The tray menu asked for a page. Sent to the full window only. |

The poller calls `get_system`, sends the event if it differs, then calls `Controller::maintain`, which holds locked volumes and records history. While a window is open it also reads the lists every 5 seconds and sends `content-changed` for those that differ: a phone or an assistant changes them without a command of ours. It reads again right after every command that changes a speaker, and drops a read that overlapped one, so that a button never jumps back. A new command that changes a list needs a line in `lists_changed_by` in `speaker_commands.rs`.

Hotkeys, media keys, the tray menu and the tooltip are about one group: the default room's, or else one that plays, or else the first visible room's.

### Windows

The shell opens `index.html?window=flyout`, `main` or `mini`, with the same name as the window's label. The interface reads it with `currentWindow()`. A window opened for a page also gets `&page=<AppPage>`, because it cannot hear `navigate` while it loads. Closing a window hides it. The flyout is made at the start and stays hidden until the first click.

`build.rs` lists the commands for Tauri from the contract. The flyout and the full window may call every command. The mini player may call only those in `MINI` in `build.rs`: add a command there when the mini player starts to use it. A setting reaches Windows before it is saved, so a hotkey that Windows refuses is not saved.

Album art is `http://art.localhost/<encoded ArtId>`, a Tauri URI scheme named `art` that calls `Controller::load_art`.

### PC sound

The tray app calls `pc_audio::start`. The MCP server is another process, so it calls `connect_to_app`, which reaches the tray app through a local channel that `serve_to_assistants` provides. `restore_everything` is for uninstall and works without the app.

`crates/pc-audio/src/engine.rs` decides when a room plays PC sound. A room in a group plays it with the whole group, and the interface names the rooms first. With `only_this_room` it leaves the group and joins it again afterwards. An announcement's address counts as neither ours nor a person's: the engine waits until it is over. Afterwards no room that heard the sound may keep our address, whoever leads the group by then. When a person starts something else in the room, it stays theirs until the output is selected or used anew. Call `stop` before the app quits, so that the room gets its music back; otherwise the next start puts back the source, without music. No automatic test changes Windows: run `cargo test -p wtfsonos-pc-audio -- --ignored windows:: speech::` by hand to read this PC's real outputs.

### Updates

`src-tauri/src/updates/` looks once a day and installs when nobody uses the app. `tauri-plugin-updater` asks GitHub, downloads and checks the signature. We do not use its `install`, which ends the app and leaves nobody to see whether the new version starts:

1. The app copies its program and data files to `%LOCALAPPDATA%\<app id>\updates`, starts a copy of itself from there, the guard, and ends.
2. The guard waits until no process runs the installed program, and runs the installer with `/S /UPDATE`.
3. It starts the new version and waits up to 90 seconds for the file `started` with the new version number. The app writes it when its interface has sent a first command, so the program, its window and its page work. **Every version must go on writing this file in the same way**: the version before it waits for it.
4. Without the file, the guard ends the new version, puts the saved program back, corrects the version that Windows lists, puts back data files that the old version cannot read, notes the failed version and starts the old one. If the program cannot be put back, the rest stays as the new version left it.
5. When the installer itself fails, the guard puts back whatever changed and notes the try. The cause may pass, such as a full disk, so the app tries again a day later, three times in all.

The number that the app writes in step 3 comes from `Cargo.toml`, and the one that the guard waits for from `ui/package.json`. A test and the release workflow compare them.

If the PC loses power between steps 2 and 4, nobody goes back. Running an installer again repairs that.

- An assistant is connected while another process runs our program file. This needs no word from the MCP server, so it also counts servers of an older version.
- A copy updates itself only when Tauri packed it into an installer, it runs from the folder that Windows lists, and `plugins.updater.pubkey` is set. Any other copy is only told.
- `WTFSONOS_LOOPBACK_ONLY=1` switches the whole thing off. `tests/updates.rs` uses a release server on 127.0.0.1 and stand-ins for the installer and the program (`examples/stand_in.rs`). No signing key is in the repository: the tests use the public test data of the updater plugin and of minisign.
- A file that the installer puts beside the program must be in `BESIDE` in `trial.rs`. A test checks it.

### Assistants

`crates/mcp/src/clients.rs` writes two servers into the files of AI clients: this app, and Sonos 27mcp, the official server, which this app never calls itself. A preview holds only the entries that change, because the rest of a file can hold keys of other servers. The uninstall removes a Sonos entry only when this app added it, and deletes the copies of the files.

### Waiting for a test on real speakers

These calls are written but offered nowhere, because no real speaker has confirmed them yet:

- **A clip of our own through the clip service** (`clipType` `CUSTOM`). Spoken text is therefore played the other way, with the music put back afterwards. The built-in chime does use the service.
- **A favorite of anything but a saved playlist or a song from Apple Music.** `add_favorite` and `add_playing_to_favorites` refuse the rest, and `Item.favoritable` says what is offered. Albums and radio stations are issue 6. Songs of other services need their metadata confirmed first.

## Lanes and file ownership

Edit only your own files. For anything else, make the smallest change that works and report it.

| Lane | Owns |
|---|---|
| core-control | `crates/core/src/controller/control/`, `discovery.rs`, `topology.rs`; in the fake: `services/{topology,transport,rendering,device,pages}.rs` |
| core-library | `crates/core/src/controller/library/`, `didl.rs`; in the fake: `services/{queue,content,alarms}.rs` |
| pc-audio | `crates/pc-audio/` |
| mcp | `crates/mcp/` |
| shell | `src-tauri/`, except the installer files |
| updates | `src-tauri/src/updates/`, `src-tauri/tests/updates.rs`, `src-tauri/examples/stand_in.rs`, `ui/src/views/updates.tsx`, `scripts/release-manifest*.mjs`, `.github/workflows/release.yml`, `SECURITY.md` |
| installer | `src-tauri/src/cleanup.rs`, `src-tauri/installer/` (new), the `bundle` part of `tauri.conf.json` |
| ui | `ui/`, except `ui/src/contract/bindings.ts` (generated) |

Shared, changed only when needed: `commands.rs`, `types/`, `error.rs`, `events.rs`, `household.rs`, `soap/`, `store.rs`, `controller/mod.rs`, the fake's `lib.rs`, `server.rs` and `state.rs`, `Cargo.toml`, `scripts/`, this file.

Put new tests in a new file for your lane, for example `crates/core/tests/playback.rs`.

## Installer

`src-tauri/installer/` holds what is added to Tauri's NSIS installer.

| File | Does |
|---|---|
| `hooks.nsh` | The pages of the installer and the uninstaller, and what they do. Before an uninstall: ends the app, runs `--uninstall-cleanup`, says what could not be undone, offers to delete firewall rules. An update skips all of it |
| `decide.nsh` | Whether running the installer is an install, a repair, an update or a refusal |
| `place.nsh` | Puts the program in its folder in one step, so that an interruption leaves the old version or nothing |
| `look.nsh`, `fonts/` | How the pages look, and what screen readers say |
| `build.mjs` | Builds the installer, without the paths of the PC that builds it |
| `preview.nsi`, `preview.mjs`, `window.ps1` | The same pages with sections that do nothing, to look at and to test |
| `licenses.mjs` | Writes `THIRD-PARTY-LICENSES.txt`. Run it after adding a dependency: CI fails when it is out of date |
| `acceptance.mjs`, `snapshot.ps1` | Compares Windows before an install and after the uninstall, and before and after an update. `pack` makes a folder that runs `cases.mjs` on a clean PC |
| `cases.mjs` | Every kind of install and uninstall in the specification, with the real installer and without a person |

Our pages come before those of Tauri's template and end the program themselves, so the template's never show. With `/P` only the progress page shows; with `/S`, which `trial.rs` uses for updates, nothing does. An installed program is replaced in `NSIS_HOOK_PREINSTALL`: the template's own copy then finds the same file and skips it.

`cleanup.rs` also sets `came_back` in the settings. They are deleted next unless the person keeps them, and then the app says "Back together" the next time it is installed. The installer has no page for that, so that it is said once, and after a silent install too.

`cleanup.rs` undoes what the app changes outside its own folders. **A new change to Windows needs its undo there, and in `acceptance.mjs` if that does not record it yet.**

## Tests

`FakeHousehold::start()` gives a household with the rooms in `wtfsonos_fake::rooms`. Each player has its own port on 127.0.0.1. No address or port is built into the core: they come from discovery and from `ZoneGroupState`.

- `fake.state()` arranges and checks speakers. Do not hold it across an `await`.
- `fake.commands()` is what the speakers were told, in order.
- `fake.break_room(room, Fault::…)` and `fake.heal(room)` switch faults: offline, UPnP off, slow, hangs up, garbage, or a chosen UPnP error.
- `fake.at(action, skip, Event::…)` plans one event for a request: a refusal, a lost answer or request, a late one, or with `fake.meanwhile` something another app does just before it.
- `fake.move_room(room)` changes a speaker's address.

The fake does not use the core, so it cannot repeat the core's mistakes. Where hardware behaviour is not confirmed, the fake is a guess, such as that the play mode stays with the queue while a station plays.

**Real speakers are out of reach.** `.cargo/config.toml` sets `WTFSONOS_LOOPBACK_ONLY=1` for everything cargo starts, and the SOAP client then refuses any address outside 127.0.0.1. Never set it to 0 in a test.

In the interface, `createMockBackend()` implements the whole contract in memory. `npm run dev` in `ui/` uses it in a browser. `mock.fail(command, report)` shows an error state.

## Checks

```
node scripts/check.mjs                    everything
node scripts/check.mjs rust               one group: rust, ui or repo
node scripts/check.mjs --complete         also fail while a function is not written
node scripts/check.mjs --update-bindings  rewrite bindings.ts
```

| Group | Runs |
|---|---|
| rust | `cargo fmt --check`, clippy with warnings denied, all Rust tests, which include the check that `bindings.ts` is current |
| ui | types, ESLint, Prettier, Vitest, token lint, and a check of layout and high contrast in the installed Edge or Chrome |
| repo | private-data scan, its tests, the tests of the release manifest and of the acceptance comparison, and the tests of the installer: they open its preview for about a minute, and are skipped until `build.mjs` has fetched NSIS once |

Use the script rather than plain `cargo` in Git Bash: Git's own `link` program hides the one Rust needs, and the script works around it. In PowerShell plain `cargo` works. Set `CARGO_TARGET_DIR` to a folder of your own when several lanes build at once.

CI also builds and tests the core, the fake and the MCP crates on Linux. `pc-audio` compiles there with `elsewhere.rs` in place of its Windows parts.

The token lint rejects raw colours, sizes and durations outside `ui/src/styles/tokens.css`. The private-data scan rejects addresses, speaker ids, hardware addresses, e-mail addresses and Windows user names, in files, and in the messages and contents of unpushed commits. It cannot know room names: list those in a file outside git and point `WTFSONOS_PRIVATE_WORDS` at it.

To build the installer: `node src-tauri/installer/build.mjs`. To build only the program: `npm run build` in `ui/`, then `cargo build -p wtfsonos --features custom-protocol`. To try it without speakers, start it with `WTFSONOS_LOOPBACK_ONLY=1`, with `APPDATA` set to an empty folder, and add a player of a running `FakeHousehold` by address.
