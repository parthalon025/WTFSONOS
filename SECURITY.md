# Security

## Report a vulnerability

Use **Report a vulnerability** on the [Security page](https://github.com/parthalon025/WTFSONOS/security) of the repository. Do not open a public issue for it. Leave out addresses, room names and speaker ids.

Only the newest version gets fixes.

## What the app contacts

| What | When |
|---|---|
| Your speakers, on the local network: port 1400, and port 1443 for the announcement chime | While it runs |
| A search for speakers: multicast to 239.255.255.250, port 1900 | When it starts or loses the speakers |
| Help, project and connector pages, in your browser | When you click them |

It has no account, telemetry or update check. The installer downloads Microsoft's WebView2 runtime when it is missing.

Speakers fetch radio, streaming services and the web addresses you save by themselves. An assistant that you connect to Sonos 27mcp talks to Sonos itself: WTFSONOS is not involved.

## What it listens on

- **A web server** on a free port, only while PC sound or a spoken announcement plays. It serves one unguessable address, to the speakers that are to play it.
- **A named pipe** of your Windows user, through which the MCP server of an assistant reaches PC sound in the tray app.
- The MCP server uses standard input and output, and no network port.

## What it trusts

- **The local network.** Speakers have no password. Anyone on your network can control them, with or without this app, and a device that poses as a speaker can show you false rooms and titles. The app accepts speakers only at private and link-local addresses, fetches album art only from picture pages of known speakers, and treats names and titles as text.
- **Programs of your Windows user.** They can read the data folder and change its settings, the volume cap included.
- **Assistants, within limits.** The core caps the volume and refuses bonding, whatever a tool asks for. Web addresses and room setup are off until you allow them. Saved copies of an assistant's settings file can hold keys of other servers and are deleted by an uninstall.

The builds are not signed. Compare the download with `SHA256SUMS.txt`.
