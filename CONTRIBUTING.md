# Contributing

Thanks for helping. Bug reports, ideas, documentation and code are all welcome.

## Report a bug or ask for a feature

Use the [issue forms](https://github.com/parthalon025/WTFSONOS/issues/new/choose). For a security problem, follow [SECURITY.md](SECURITY.md) instead of opening an issue.

Leave out private details: IP addresses, speaker ids and room names. The diagnostics page of the app shows what is safe to copy.

## Set up

You need Windows 11, [Rust](https://rustup.rs) 1.92, [Node.js](https://nodejs.org) 24 and the Visual Studio C++ build tools.

```powershell
git clone https://github.com/parthalon025/WTFSONOS.git
cd WTFSONOS
npm ci --prefix ui
node scripts/check.mjs
```

`node scripts/check.mjs` runs every check that a pull request must pass. Run cargo from PowerShell: Git Bash puts another `link` program before the one Rust needs.

You do not need Sonos speakers. Tests and development builds use a pretend household and can only reach your own PC.

[docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) explains how the code is organized and which rules it follows.

## Send a pull request

1. For anything larger than a small fix, open an issue first, so that nobody works for nothing.
2. Keep one change per pull request, and add a test that fails without it.
3. Write interface text short and plain, and use the design tokens in `ui/src/styles/tokens.css` for every size and colour.
4. Say in the description what you tested on real speakers, and what you did not.

By contributing you agree that your work is published under the [MIT license](LICENSE), and that you follow the [code of conduct](CODE_OF_CONDUCT.md).
