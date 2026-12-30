<img src="./images/cover.svg" alt="Codex Deck" width="100%">

# Codex Deck

Compare Codex accounts on Windows without switching between them. Each card shows the active plan, subscription dates, remaining quotas and local reset times. The active account stays highlighted as data changes.

[中文](../README.md) · [Releases](https://github.com/Sleep-jay/Codex-Deck/releases) · [Development](./DEVELOPMENT.md) · [Architecture](./ARCHITECTURE.md)

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="./images/dark.png">
  <img src="./images/light.png" alt="Three sample accounts with usage and renewal details" width="100%">
</picture>

## Getting started

1. Download a release or follow the [build guide](./DEVELOPMENT.md). To build on Windows, install Node.js 22.12+, Rust stable MSVC, the Visual Studio C++ build tools, Windows SDK and WebView2. Run `npm ci` followed by `npm run tauri:build`.
2. Choose **Add account** to sign in, read the active Codex login or import an auth file. Press **Ctrl + F** to search by email or alias.
3. Choose **Switch** on a card. Save your work first if you enabled desktop restart.
4. In Settings, choose one of 22 languages or use the Windows default. Unsupported locales fall back to English. Some translations are machine-assisted.

Quick login uses a separate directory. Cancelling leaves the current account signed in. If a previous version flagged an account for sign-in, reconnect that account once after upgrading.

## How updates work

The active account follows local session activity. Other accounts refresh on a configurable interval and near known reset times. When a renewal date is missing, Deck keeps the last known date visible until it receives confirmation. You can minimize Deck to the tray and reopen the same window from its shortcut.

The optional five-hour feature sends a single “1” in a temporary session after a confirmed reset for an eligible Plus account. It consumes quota and requires the application to stay open. The service may retain records.

## Data handling

Deck stores account metadata and settings in `%LOCALAPPDATA%\codex-deck` and login files in `%USERPROFILE%\.codex_deck\auths`. Switching updates the local Codex login. Backups contain credentials. Keep them out of public repositories, screenshots and issue reports.
## License

Original contributions by Sleep-jay are available under the [MIT License](../LICENSE). Third-party code and dependencies retain their own copyright and license terms.

Maintained by [Sleep-jay](https://github.com/Sleep-jay). This third-party desktop application is unaffiliated with OpenAI.
