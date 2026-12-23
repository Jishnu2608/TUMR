# Uninstall and your data

## Where things are
| What | Where |
|---|---|
| The programs | `%LOCALAPPDATA%\Toolchain Universal Mobile Runtime` (installer) or wherever you unpacked the portable ZIP |
| Settings, database, logs, agent tokens | `%USERPROFILE%\.tumr` (`config.toml`, `tumr.db`, `logs\`, `agents\`). Audit entries and scans older than `[storage] retention_days` (default 90) are deleted when the Core starts |
| Toolchains, emulator images, emulators (AVDs), download cache | `[storage] toolchains_dir` in `config.toml`; empty = inside `%USERPROFILE%\.tumr` |
| Agent configuration written by `tumr agent setup` | the entries in `%USERPROFILE%\.claude.json`, the project's `.mcp.json` / `.claude\skills\tumr-runtime\`, `AGENTS.md`, `%CODEX_HOME%\config.toml` |
| Emulator settings, Expo and Flutter state | inside the toolchains folder (`android-user-home`, `expo-home`, `tmp`, `localappdata`): the tools run in an isolated environment |
| adb keys | `%USERPROFILE%\.android\adbkey` and `adbkey.pub` — Google's adb writes them there when it starts, even in the isolated environment, and Android Studio uses the same files. The only files the runtime causes outside its own folders |

## Free space without uninstalling
`tumr components` shows sizes; `tumr remove <id>` removes one component; `tumr clean` deletes the download cache, old logs and the quick-start states of emulators you have not started for 14 days. The emulator, its apps and their data stay; its next start takes about a minute, then it starts in seconds again. The setup window shows the same list under "Where the … go", with a **Clean up** button.

## Uninstall
Windows Settings → Apps → **Toolchain Universal Mobile Runtime** → Uninstall. It stops the Runtime Core and its emulators, takes the install folder off your user `PATH` (if you turned that on) and removes the programs. **Your data is kept** — emulator images and toolchains can be many GB and may be reused later. To remove everything, delete afterwards:
1. `%USERPROFILE%\.tumr`
2. your `toolchains_dir`, if you set one elsewhere
3. the agent entries (`tumr` in `%USERPROFILE%\.claude.json` and `.mcp.json`, the `tumr:begin … tumr:end` section in `AGENTS.md`, `[mcp_servers.tumr]` in Codex's `config.toml`)

The adb keys in `%USERPROFILE%\.android` stay: other Android tools use the same files. Delete them only if no other Android tool needs them; adb makes new ones on its next start, and devices then ask once to allow the computer again.

Portable copy: run `tumr stop`, then delete its folder and the items above.
