# Agents (MCP)

The runtime is an MCP server, so any coding agent that speaks MCP can see and drive your running app. Install the runtime on your Windows PC, then connect each agent once. The agent starts `tumr mcp` on the same PC; nothing goes through the internet.

## Install a plugin (the easy way)
Each agent has a plugin that brings the `tumr` MCP server, the runtime's instructions and the error loop in one install. Install the runtime first and open it once; the plugin finds `tumr.exe` in the default install folder, through the `TUMR_EXE` environment variable, or on `PATH`. On first use the plugin connects the agent by itself, and the home screen says "<agent> connected itself through its plugin".

| Agent | Install |
|---|---|
| Claude Code | `/plugin marketplace add Jishnu2608/TUMR`, then `/plugin install tumr@tumr` (in a terminal: `claude plugin marketplace add Jishnu2608/TUMR`, then `claude plugin install tumr@tumr`) |
| Codex | `codex plugin marketplace add Jishnu2608/TUMR` (in the app: Plugins → Add marketplace, source `https://github.com/Jishnu2608/TUMR.git`, ref `main`, sparse paths empty), then install **tumr**. The Codex app does not offer the hooks of a plugin from a marketplace, so for the error loop also run `tumr agent setup codex --hook-only`: it adds only the Stop hook, and the plugin's `tumr` server stays the one in use (a full setup adds a server entry of the same name, which hides the plugin's) |
| Grok Build (called Cursor until November 2026) | Copy the repository's folder `plugins/cursor` to `%USERPROFILE%\.cursor\plugins\local\tumr` and run **Developer: Reload Window**. Teams: Dashboard → **Plugins & MCPs** → **New marketplace** → **Import from a repository** with `https://github.com/Jishnu2608/TUMR`, then install **tumr** on the Customize page. Or use `tumr agent setup grok-build` below, without a plugin |
| Antigravity | `tumr agent setup antigravity --plugin` (installs the plugin into `%USERPROFILE%\.gemini\config\plugins\tumr`; `--remove --plugin` takes it out), then restart Antigravity. Or, from a clone of this repository: `agy plugin install ./plugins/antigravity` |
| VS Code (Copilot) | The VS Code extension `tumr.tumr-vscode`, then **Connect Copilot (agent mode)** |
| Claude Desktop | Open the `tumr-mcp_<version>_win32-x64.mcpb` file from the release page |
| Any other MCP client | `tumr agent setup <agent>` (see below), or the MCP Registry entry `io.github.Jishnu2608/tumr` |

When an agent starts the app (`run_project`), the phone opens in its own window on the right of the screen. If you move it, it stays where you put it. In VS Code the Mobile Preview opens to the right of the code.

To disconnect a plugin, remove the agent on the runtime's Agents page (or `tumr agent remove <agent>`): the plugin then stays disconnected until you connect the agent again there or with `tumr agent setup`.

## Connect an agent without a plugin
| Agent | Command | What is written |
|---|---|---|
| Claude Code | `tumr agent setup claude-code` | Claude Code's **local** scope: a private entry for this project in `%USERPROFILE%\.claude.json`, the skill `<project>\.claude\skills\tumr-runtime\SKILL.md` and the stop hook in `<project>\.claude\settings.local.json`. With `--scope project`: `<project>\.mcp.json` in place of the private entry. With `--scope user`: `%USERPROFILE%\.claude.json`, `%USERPROFILE%\.claude\skills\tumr-runtime\SKILL.md` and `%USERPROFILE%\.claude\settings.json` (all projects) |
| Codex | `tumr agent setup codex` | `%CODEX_HOME%\config.toml` (`[mcp_servers.tumr]`), the stop hook in `%CODEX_HOME%\hooks.json` and a marked section in `<project>\AGENTS.md`. With `--scope project`: `<project>\.codex\config.toml` and `<project>\.codex\hooks.json` (Codex reads them in trusted projects) |
| Grok Build (desktop app and `grok` in the terminal) | `tumr agent setup grok-build` | `<project>\.cursor\mcp.json`, the rule `<project>\.cursor\rules\tumr-runtime.mdc` and the stop hook in `<project>\.cursor\hooks.json`. With `--scope user`: `%USERPROFILE%\.cursor\mcp.json` and `%USERPROFILE%\.cursor\hooks.json` |
| Claude Desktop | `tumr agent setup claude-desktop` | Claude Desktop's `claude_desktop_config.json` (all chats); then quit Claude Desktop completely and start it again |
| VS Code (agent mode) | `tumr agent setup vscode` | `<project>\.vscode\mcp.json`, `<project>\.github\instructions\tumr-runtime.instructions.md` and the stop hook in `<project>\.github\hooks\tumr.json`. With `--scope user`: the user `mcp.json` and `%USERPROFILE%\.copilot\hooks\tumr.json` |
| Antigravity | `tumr agent setup antigravity` | `%USERPROFILE%\.gemini\config\mcp_config.json` (App, CLI and IDE), the rule `%USERPROFILE%\.gemini\config\rules\tumr-runtime.md` and the stop hook in `%USERPROFILE%\.gemini\config\hooks.json` (all projects). With `--scope project`: `<project>\.agents\mcp_config.json`, `<project>\.agents\rules\tumr-runtime.md` and `<project>\.agents\hooks.json` (read by the Antigravity CLI and IDE). Then refresh `tumr` under MCP Servers and start a new conversation |
| Any other MCP client | `tumr agent add <name>` | Nothing: add a stdio server yourself, command = the full path of `tumr.exe`, arguments = `mcp --client <name>` |

- `<project>` is the current folder, or `--project <folder>`.
- Setup shows every change as a diff and asks first (`--yes` skips the question, `--dry-run` only shows). Other servers and settings in those files are kept, in their order. Running setup again changes nothing if the files are current.
- **Claude Code has three scopes.** `local` (the default) is for you and this project only; inside a git repository it covers the whole repository. `user` makes TUMR's tools available in all your projects. `project` writes a `.mcp.json` for teams that want a shared file; the entry holds this PC's path to `tumr.exe`, and setup tells you when git would share it.
- **Claude Code with its own settings folder:** when `CLAUDE_CONFIG_DIR` is set, TUMR uses that folder too.
- **Your existing connections stay as they are.** Setup without `--scope` updates the scope a project is connected in already. To change it, set up the new scope and take out the old one, for example `tumr agent setup claude-code --scope local`, then `tumr agent setup claude-code --remove --scope project`. When several scopes exist, Claude Code uses local before project before user.
- `--remove` disconnects an agent: it takes out only the `tumr` entry and the runtime's instructions (files setup created are deleted, a shared file goes back to how it was) and revokes the agent's token.
- `--print` prints the entry without writing anything, for setting a client up by hand.
- No secret goes into any agent's files: each agent's token stays in `%USERPROFILE%\.tumr\agents\`.
- `tumr agent instructions` prints the instructions agents get.

### Problems go back to the agent
For Claude Code, Codex, Grok Build, Antigravity and GitHub Copilot in VS Code, setup (and each plugin) also adds a **stop hook**: `tumr agent hook <agent>` runs each time the agent ends its turn. It works the same for every framework the runtime runs (Kotlin, Java, Dart/Flutter, React Native/Expo):

1. It waits until the rebuild or reload started by the agent's last saves has finished. The wait depends on what runs: with nothing building it answers within a second or two; while Gradle (or Flutter, or Metro) builds, it waits for the build, however long, for up to about ten minutes.
2. If the app does not build, or a new runtime error or crash appeared, it hands the agent a short report — kind, `file:line`, message, and the fingerprint for `get_diagnostic` — and the agent keeps working on it instead of stopping. Claude Code, Codex and Copilot get it as the reason the stop was blocked; Grok Build as a follow-up message; Antigravity as a reason to continue.
3. When everything builds and runs, the agent stops as usual. Build warnings stay in the Problems panel; **Send to agent** hands one over.

**The loop belongs to your prompt.** You give a task, the agent writes code, the runtime shows it live. When the agent finishes and the app has a problem, the agent goes on fixing; when the task is done and the app is clean, it stops. The loop then rests until your next prompt changes the code. It also works when the app has never built: if the first build fails, the runtime keeps watching the folder and builds again on the next save. The runtime also notices when more send-backs would not help, and lets the agent stop:

- the agent ends its turn **without changing a file**: it left the problem on purpose or has a question for you;
- the **same** problem comes back five times in a row;
- the agent **goes in circles**: the same problems keep taking turns, and one returns for the third time.

The home screen then says "Stopped sending <agent> back" and why, so you can look at it yourself or send it again with **Send to agent**. Your next prompt starts all counts again as soon as it changes a file (with Antigravity, as soon as the problems change). A build that is still running after ten minutes sends the agent back to wait for it with the `wait_for_app` tool (at most three times in a row).

#### How many times your agent is sent back
Each send-back is another turn for your agent, and uses your agent's plan. You decide how far it
goes, per agent, in the desktop app's **Agents** screen or with `tumr agent loop`:

| Setting | What it does |
|---|---|
| **Auto** (default) | Sends the agent back by itself, at most **10 times per prompt** (change it with `--cap`), even when the problems keep changing. Then the agent stops and the home screen says why |
| **Ask me each time** | Before each send-back, the TUMR window asks **Allow** or **Deny**. No answer within two minutes: the agent stops, and the problem stays in Problems |
| **Off** | Never sends the agent back. Problems are only listed; **Send to agent** in the Problems list still works |

```powershell
tumr agent loop claude-code                              # show the settings
tumr agent loop claude-code --mode ask                   # ask before each send-back
tumr agent loop claude-code --cap 8                      # at most 8 send-backs per prompt
tumr agent loop codex --mode off                         # never send Codex back
```

A problem you send with **Send to agent** always goes through.

The hook never stands in the way: when nothing of that folder runs or the Runtime Core is not started, the agent simply stops. Problems of the toolchain or the device are not sent to the agent; they are shown to you. The hook uses the agent's own token (read-only scope) and never the administrator token. GitHub Copilot's hook goes to `%USERPROFILE%\.copilot\hooks\tumr.json` (all projects) or `<project>\.github\hooks\tumr.json`.

**During the turn (Claude Code only).** The stop hook speaks when the agent ends its turn. Claude Code also gets an **after-edit hook** (`tumr agent hook claude-code --after-edit`, on its `PostToolUse` event for the edit tools): after each file edit it passes on problems the running app already shows from earlier saves, as extra context, without waiting for a build and without stopping the agent. Each set of problems is said once. For Codex and Grok Build the runtime uses only the end-of-turn hook (a mid-turn report there is not built or checked yet), so for them the report comes when they finish; ask them to call `runtime_status` after larger changes if you want it sooner. Older setups get a doctor warning and pick the hook up with `tumr agent setup claude-code`.

Codex asks you to trust new hooks once (`/hooks` in Codex). **Codex app (ChatGPT desktop) on Windows:** with its Windows sandbox on (`[windows] sandbox = "elevated"` in `~/.codex/config.toml`), Codex runs hooks as its own sandbox account (`CodexSandboxOnline`). The runtime only lets your own Windows account in, so that hook cannot report and Codex stops as usual. This is on purpose: an agent's sandbox account does not get into your runtime. Codex's `tumr` tools work as normal (Codex starts them as you), and there `wait_for_app` carries the loop: Codex calls it before it finishes, and the answer says `done: true`, or `done: false` with what to do next. The same rules and your **Auto / Ask me / Off** setting apply. Codex makes this call itself; if it finishes early, write "call wait_for_app until it says done" or use **Send to agent** in the preview. **`grok` in the terminal** works the same way: it runs the stop hook, and `wait_for_app` tells it to go on. The Claude Code hook goes to `settings.local.json`, which Claude Code keeps out of git, because it holds this PC's `tumr.exe` path.

### In the desktop app
**Agent** at the side of the TUMR window lists the coding agents on your PC. For each one: **Connect** shows the files it will change as a diff and writes them when you press **Apply**; **Check** runs the doctor below; **Disconnect** takes the runtime out again. The page runs the same `tumr agent` commands as the command line.

### One-click install links
`tumr agent link grok-build` and `tumr agent link vscode` print an install link made for your PC (it contains the path of your `tumr.exe`). Open it, and Grok Build or VS Code shows the `tumr` server and asks before adding it. The link adds only the server; `tumr agent setup` also adds the agent instructions. On the website, this page has the same as two buttons; they fit every PC with TUMR in its default folder.

## New projects and opening an agent
When you create a project with TUMR Create ([Create a new project](create-project.md)), the agent is connected differently from `tumr agent setup`: its own settings (all projects) get the `tumr` server once, only if they do not have it yet, and the new project gets the agent's instructions file. The same step on its own:

- `tumr agent connect <agent> --project <folder>` lists those changes as JSON; `--yes` makes them. Every existing file it changes is backed up first to `%USERPROFILE%\.tumr\backups\agent-config\`. `tumr agent setup` and `tumr agent doctor --fix` back up the same way.
- `tumr agent open <agent> [folder]` starts the agent in a project folder (Claude Code and the Codex CLI in a new PowerShell window, Grok Build, Antigravity and VS Code with the folder) and reports what TUMR could see: app launched, workspace opened, MCP config written, MCP connected, session ready. A step TUMR could not see is reported as such, never as done. The limits of each agent are in [Create a new project](create-project.md#opening-the-agent).
- `tumr agent clients` shows each agent's state: **ready** (installed, connected), **not-configured** (installed; `tumr agent setup` or `connect` connects it), **not-installed**, or **unsupported** (found, but TUMR cannot start it).

## Check a connection
- `tumr agent clients` lists the coding agents found on your PC and whether each one is connected (`--json` adds the config file paths and the exact entries).
- `tumr agent doctor [agent]` checks every connected agent end to end: the config entry, the `tumr.exe` it points at, the agent's token, a real MCP handshake (the same start-up the agent does) and the agent's last tool call. Each problem comes with the command that fixes it.
- `tumr agent doctor --fix` points entries back at the current `tumr.exe`, for example after you moved the runtime or used the portable ZIP from another folder.

| Doctor says | What to do |
|---|---|
| no `tumr` server in its config | `tumr agent setup <agent>` |
| Claude Desktop has been open since before TUMR was installed or updated | Quit Claude Desktop from the Windows tray and open it again |
| program not found / points at another tumr.exe | `tumr agent doctor <agent> --fix` |
| no token for client | `tumr agent setup <agent>` (or `tumr agent add <name>`) |
| is not plain JSON | The file has comments or a syntax error. Fix it in the editor (VS Code allows comments in `mcp.json`; the runtime does not edit such a file), then run setup again |
| MCP handshake failed | `tumr status`, then `tumr start`; run the doctor again |

The claude.ai website and mobile app cannot use the runtime: their connectors run in Anthropic's cloud and cannot reach a program on your PC.

## Tools
| Tool | What it does |
|---|---|
| `runtime_status` | What runs and what changed since the last call (≤ 1 KB). Agents call it after every edit |
| `get_diagnostics`, `get_diagnostic` | Problems by category with origin (your code / environment), file and line; one problem with its stack |
| `get_logs` | Recent app log (logcat), tool output and progress |
| `screenshot`, `ui_tree` | The screen (scaled image) and its elements with coordinates; on a phone only while your app is in front |
| `tap`, `swipe`, `type_text`, `press_key`, `rotate` | Input in device pixels |
| `fingerprint` | Touch the fingerprint sensor (enrolled finger 1): unlocks the lock screen or passes the app's `BiometricPrompt`; says whether the phone is still locked |
| `reload`, `run_project`, `stop_app` | Hot / restart / full reload; run a project folder (after 50 seconds `run_project` answers with the current build step, and the build goes on); stop the app |
| `run_tests` | Run a project's unit tests on the PC, with no device needed: counts, and each failed test with file and line |
| `switch_device`, `list_device_profiles` | Change the phone size |
| `list_devices`, `device_info`, `device_capabilities` | Emulators and USB phones (opaque `d-` ids, never serial numbers), their details, and the hardware a phone reports and whether it is on |
| `device_logs` | The whole device's log, read live while a session runs (`level` W = warnings and errors); says when a phone keeps only seconds of log |
| `build_status` | The build / install / launch steps of the current and last runs, and where one failed |
| `app_permissions`, `app_perf` | Permission problems with a fix each, and which hardware the app really used; memory / CPU / start-up time |
| `select_device`, `start_app`, `restart_app` | Choose a device (asks you first); start or restart the app without rebuilding |
| `clear_app_data`, `uninstall_app` | Delete the app's data / remove it — asks you **every time** |

## Permissions
- Each agent has its own client and token (`tumr agent list`). Agents get **observe, interact and control**, never admin: they cannot install software, trust folders or manage other clients.
- The first time an agent runs a project folder, or whenever it switches the device, the runtime **asks you**: a banner in the preview window (Allow / Always / Deny) or `tumr approvals`. "Always" remembers it for that agent (`tumr agent grant|ungrant`).
- Deleting things — clearing an app's data, uninstalling it, deleting kept device logs — asks you **every time**; "Always" is not remembered for them. Reading a folder's project files, selecting a phone and running a new folder ask too, unless you trusted or granted the folder.
- Every call an agent makes is recorded: `tumr agent audit [--client <name>]`. In the TUMR window: Agent, **Permissions and history**. There you also take back what you allowed for good.
- Everything agents read is sanitised: tokens, keys, passwords, e-mail addresses and your user name are masked.
- `tumr` commands that delete data, trust a folder, answer an approval, create or grant agent clients, remove components or run administrator steps need **you at a real terminal**: run through an agent's tools (which use pipes, not a terminal) they stop and tell the agent to ask you, even with `--yes`.
- **What TUMR cannot stop:** an agent that may run shell commands runs them as *you*. It could call Google's `adb` directly, or type into a terminal window, and nothing inside your Windows account can tell that apart from you. If that matters, run your agent in its own sandbox or permission mode — for example Claude Code's permission prompts or sandbox, Codex's sandbox / approval modes, Grok Build's command allow-list — so it asks before shell commands, and keep "run shell commands without asking" off.

Closing or killing the agent never stops the device or the app.
