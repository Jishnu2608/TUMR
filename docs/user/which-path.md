# Which path is for you

TUMR works from the desktop app, from VS Code, from your coding agent, or from a terminal. All of
them use the same runtime underneath, so you only need the one that fits how you work.

| You use… | Install | Then, once | Do you need the desktop app? |
|---|---|---|---|
| **VS Code** (with or without GitHub Copilot) | The TUMR installer and the [VS Code extension](vscode.md) (Marketplace or Open VSX) | Set up the Android tools for your project: the desktop app's setup, **or** `tumr install <project folder>` in a terminal; accept the licences | No. Its setup is just the easiest way to do the one-time install |
| **Claude Code, Codex, Grok Build or Antigravity** | The TUMR installer and the agent's plugin, or `tumr agent setup <agent>` (see [Agents](agents.md)) | The same one-time setup. For Codex, also run `tumr agent setup codex --hook-only` for the automatic error loop | No |
| **Claude Desktop** | The TUMR installer and the `.mcpb` file from the release | The same one-time setup | No |
| **A terminal only, or CI** | The CLI ZIP, or the installer | Put `tumr` on your `PATH` (below), then `tumr doctor`, `tumr install <project folder>`, `tumr trust <project folder>`, `tumr run` | No |
| **Not sure** | The installer | Open the app: it scans your PC, shows what your project needs, installs it and runs your app | It is the guided path |

**Always needed:** Windows 11 on an Intel or AMD (x64) PC with virtualization turned on, and the
TUMR runtime (the installer or the CLI ZIP). See [Requirements](requirements.md).

**Only a person can do these, once:** accept the Android SDK licence (and the other tools'
licences), and trust each new project folder, because building runs the project's own scripts.
No plugin, extension or agent can do them for you; TUMR asks in the desktop app or in a terminal.

## Putting `tumr` on your PATH
The installer does not change your `PATH`. Either tick **Use `tumr` in any terminal** on the
desktop app's Home screen, or run this once in PowerShell:

```powershell
& "$env:LOCALAPPDATA\Toolchain Universal Mobile Runtime\tumr.exe" path add
```

Terminals you open afterwards can run `tumr`. With the CLI ZIP, run the same command with the
`tumr.exe` from the folder you unpacked it to.
