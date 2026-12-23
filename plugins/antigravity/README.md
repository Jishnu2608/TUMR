# Toolchain Universal Mobile Runtime for Antigravity

Install: `tumr agent setup antigravity --plugin`, then restart Antigravity. It writes this plugin
(built into `tumr.exe`) into `%USERPROFILE%\.gemini\config\plugins\tumr`, showing each file first;
`tumr agent setup antigravity --plugin --remove` deletes it again. Or, from a clone of the TUMR
repository: `agy plugin install ./plugins/antigravity`. Without the plugin, `tumr agent setup
antigravity` writes the runtime's MCP server and stop hook into Antigravity's own settings.

Run your Android app (Kotlin/Java, Flutter, React Native/Expo) on an emulator next to Antigravity:

- The phone opens in its own window on the right of the screen and updates live as the agent edits
  the code (Flutter hot reload, React Native Fast Refresh, an incremental Gradle rebuild for
  Kotlin/Java).
- The agent gets the runtime's MCP tools (`runtime_status`, `get_diagnostic`, `screenshot`, `tap`,
  `wait_for_app` and more).
- When the agent finishes a task and the app still has a build error, crash or runtime error, the
  runtime hands it back to the agent, which keeps fixing until the app is clean. A long Gradle build
  is waited for first. The loop stops when the agent changes no file, meets the same
  problem five times in a row or goes in circles, and the runtime's home screen says so.

## Requirements

- Windows 11 (x64).
- Toolchain Universal Mobile Runtime installed and opened once:
  https://github.com/Jishnu2608/TUMR/releases/latest (the `_x64-setup.exe` file). The plugin finds it in its default folder
  (`%LOCALAPPDATA%\Toolchain Universal Mobile Runtime`), through the `TUMR_EXE` environment
  variable, or on `PATH`.

Before the first run, run TUMR's setup once for your project: open the desktop app, or run
`tumr install <project folder>` in a terminal. It installs the Android tools and asks you to accept
their licences, which the agent cannot do for you; until then the agent's `run_project` answers
`tools_missing`. Without TUMR installed at all, the agent sees one tool, `tumr_not_installed`, that
says how to install it.

On first use the plugin connects Antigravity to the runtime by itself; the runtime's home screen shows
"Antigravity connected itself through its plugin". Disconnect it on the runtime's Agents page.

Licence: Apache-2.0. Name and logo: see TRADEMARKS.md in the repository.
