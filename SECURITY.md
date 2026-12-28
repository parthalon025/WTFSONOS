# Security

## Report a vulnerability

Use **Report a vulnerability** on the [Security page](https://github.com/parthalon025/WTFSONOS/security) of the repository. Do not open a public issue for it. Leave out addresses, room names and speaker ids.

Only the newest version gets fixes.

## What the app contacts

| What | When |
|---|---|
| Your speakers, on the local network: port 1400, and port 1443 for the announcement chime | While it runs |
| A search for speakers: multicast to 239.255.255.250, port 1900 | When it starts or loses the speakers |
| Help, project, download and connector pages, in your browser | When you click them |
| `github.com`, and the GitHub server it sends downloads on to, over HTTPS | A minute after the start and then once a day, only while **Settings, Updates** is on. After a check without an answer, again after an hour |

It has no account and no telemetry. For an update it fetches `latest.json` of the newest published release and, when that is newer, the installer. Like every web server, GitHub sees your internet address. The request names the updater library, and nothing about you, your PC or your speakers. The installer downloads Microsoft's WebView2 runtime when it is missing.

Speakers fetch radio, streaming services and the web addresses you save by themselves. An assistant that you connect to Sonos 27mcp talks to Sonos itself: WTFSONOS is not involved.

## What it listens on

- **A web server** on a free port, only while PC sound or a spoken announcement plays. It serves one unguessable address, to the speakers that are to play it.
- **A named pipe** of your Windows user, through which the MCP server of an assistant reaches PC sound in the tray app.
- The MCP server uses standard input and output, and no network port.

## What it trusts

- **The local network.** Speakers have no password. Anyone on your network can control them, with or without this app, and a device that poses as a speaker can show you false rooms and titles. The app accepts speakers only at private and link-local addresses, fetches album art only from picture pages of known speakers, and treats names and titles as text.
- **Programs of your Windows user.** They can read the data folder and change its settings, the volume cap included.
- **Assistants, within limits.** The core caps the volume and refuses bonding, whatever a tool asks for. Web addresses and room setup are off until you allow them. Saved copies of an assistant's settings file can hold keys of other servers and are deleted by an uninstall.

## How an update is checked

- Only published releases of this repository count. Drafts and pre-releases are never taken.
- The installer must carry a signature that belongs to the public key inside the installed app and names exactly the offered version. Otherwise nothing is replaced. An old installer offered under a new number is refused too.
- The private key is a secret of the repository. The release workflow uses it in a job that runs no build script and nothing that was built. If it leaks, tell us as described above: installed copies trust whoever has it.
- An update is installed only while no window is open, no PC sound plays and no assistant is connected. The app keeps the old version until the new one has started, and puts it back if that takes longer than 90 seconds.
- A copy that the installer did not make is only told about a new version.

The installer has no Windows certificate, so Windows does not know its publisher. Compare your first download with `SHA256SUMS.txt`.
