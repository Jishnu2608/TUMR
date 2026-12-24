# Toolchain Universal Mobile Runtime for Claude Code

Install in Claude Code: `/plugin marketplace add Jishnu2608/TUMR`, then `/plugin install tumr@tumr`
(from a terminal: `claude plugin marketplace add Jishnu2608/TUMR`, then
`claude plugin install tumr@tumr`).

Run your Android app (Kotlin/Java, Flutter, React Native/Expo) on an emulator next to Claude Code:

- The phone opens in its own window on the right of the screen and updates live as the agent edits
  the code (Flutter hot reload, React Native Fast Refresh, an incremental Gradle rebuild for
  Kotlin/Java).
- The agent gets the runtime's MCP tools (`runtime_status`, `get_diagnostic`, `screenshot`, `tap`,
  `wait_for_app` and more).
- When the agent finishes a task and the app still has a build error, crash or runtime error, the
  runtime hands it back to the agent, which keeps fixing until the app is clean. A long Gradle build
  is waited for first. The loop stops when the agent changes no file, meets the same
  problem five times in a row or goes in circles, and the runtime's home screen says so.

## Try it

With TUMR installed and your project open in Claude Code:

- "Run this app on the emulator and show me a screenshot."
- "Make the save button blue, then check that the app still runs."
- "The app closes when I tap Settings. Find out why and fix it."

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

On first use the plugin connects Claude Code to the runtime by itself; the runtime's home screen shows
"Claude Code connected itself through its plugin". Disconnect it on the runtime's Agents page.

## What the plugin runs and what it reads

Everything runs on your PC. The plugin holds text files only: two scripts, one skill and the settings
that start them.

- **MCP server `tumr`:** `cmd` runs `bin/tumr.cmd`, which finds the installed `tumr.exe` and starts
  `tumr.exe mcp`. It talks to TUMR's background program through a pipe that only your Windows user
  can open. It gives Claude the tools to see and control the app you run.
- **Stop hook:** when Claude finishes, `tumr.exe agent hook claude-code` asks TUMR whether the app of
  this project still has problems, and waits for a running build (up to 10 minutes). Open problems go
  back to Claude as text with file and line. You choose this with
  `tumr agent loop claude-code --mode auto`, `ask` or `off`.
- **After-edit hook:** after Claude edits a file, the same program reports new problems (up to
  10 seconds).
- **When TUMR is not installed:** `bin/tumr.cmd` starts `bin/not-installed-mcp.ps1` with Windows
  PowerShell (`-ExecutionPolicy Bypass`, for this one file, so that it also starts on a PC with the
  default policy). The script answers with the text that says how to install TUMR. It downloads and
  changes nothing.

Claude receives what the tools return: problems, log lines, screenshots and the texts on your app's
screen. TUMR masks tokens, keys, e-mail addresses and user names in text. The plugin sends nothing
anywhere else and has no account and no telemetry. From what Claude Code passes to a hook, TUMR uses
the project folder and whether a new turn began; it stores no part of your conversation. TUMR itself
contacts the internet to download the Android tools you accept, from their publishers, and to look for a
newer version of itself.

You approve in TUMR's window before an agent runs a new folder, uses a phone, or deletes app data.

Privacy: https://www.tumr.workers.dev/privacy/

## If something does not work

- `/mcp` in Claude Code shows whether `tumr` is connected.
- Only the tool `tumr_not_installed` is there: install TUMR, open it once, then restart Claude Code.
- `run_project` answers `tools_missing`: run TUMR's setup once for the project (see Requirements).
- `tumr status` in a terminal shows whether TUMR runs, `tumr problems` lists what it found.
- More: https://www.tumr.workers.dev/docs/troubleshooting/

Questions and bugs: https://github.com/Jishnu2608/TUMR/issues. Security reports: the **Security** tab
of the same repository, **Report a vulnerability**.

TUMR is an independent open source project. It is not made or endorsed by Anthropic.

Licence: Apache-2.0. Name and logo: see TRADEMARKS.md in the repository.
