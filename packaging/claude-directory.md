# Claude plugin directory: submission of the TUMR plugin (PLUG-008)

Portal: https://claude.ai/directory/manage → **Submit new** → **Plugin bundle**. The owner signs in,
gives the declarations and submits. Rules read 2026-12-24:
[submit](https://claude.com/docs/plugins/submit),
[checklist](https://claude.com/docs/plugins/pre-submission-checklist),
[policy](https://support.claude.com/en/articles/13145358-anthropic-software-directory-policy),
[terms](https://support.claude.com/en/articles/13145338-anthropic-software-directory-terms).

**Paused 2026-12-24.** The portal's validation of `4acc945` found 5 blocking issues with one cause: local
MCP servers, hooks and files in `bin/` are accepted only from organizations with Verified status, and
the owner's is not. Verified needs a paid plan and a proven domain of our own (portal → **Help and
appeals** → **Request verified**; Anthropic decides). Even then the start through `cmd` must change: the
portal wants `node`, `python`, `bash` or `sh` with a file of the plugin. Until then people install the
plugin from our own marketplace (`/plugin marketplace add Jishnu2608/TUMR`).

| Step | Field | Value |
|---|---|---|
| Source | Repository | `Jishnu2608/TUMR` |
| Source | Plugin path | `plugins/claude` |
| Source | Branch or tag | empty (`main`) |
| Listing details | Name, description | read from `plugins/claude/.claude-plugin/plugin.json` and its `README.md` |
| Data handling | Reads or stores personal data | See "Data" below; the owner answers |
| Data handling | Sends data to other services | No |
| Data handling | How long data is kept | On the user's PC only: logs until `tumr clean`, audit log and scans 90 days |
| Data handling | For people under 18 | No, a tool for developers |
| Compliance | Contact email | the owner's choice; not written here |
| Review and submit | Auto-publish passing versions | **Off**: `main` also holds unreleased work, so the owner publishes each version |
| Review and submit | How new versions arrive | Scheduled check only |

## Data

The plugin's tools give Claude the running app's screenshots, screen texts, problems and log lines.
If the user's own app shows personal data, it can be in them. TUMR masks tokens, keys, e-mail
addresses and user names in text, not in screenshots. Nothing goes to TUMR's makers.

## What a reviewer will ask about

The checks hold these for a person; each is described in the plugin's README.

- **The server starts through `cmd` and `bin/tumr.cmd`.** The plugin starts a program that is already
  installed (`tumr.exe`, a Windows app from GitHub Releases). Its place differs per PC, and Windows
  needs `cmd` to run a `.cmd` file.
- **`-ExecutionPolicy Bypass`** is used for one readable file, `bin/not-installed-mcp.ps1`, and only
  when TUMR is not installed. It says how to install TUMR and changes nothing.
- **Two hooks** (Stop, and PostToolUse after edits) hand build errors and crashes of the running app
  back to Claude. The user can switch this to "Ask me" or "Off".

To test: Windows 11 x64, install TUMR 0.1.40 or newer from the release page, open it once, then ask
Claude Code to run the sample project `sample-app/sample-kotlin` of this repository. No account is
needed. The emulator needs hardware virtualization.
