# Notes for certification (Submission options → Notes for certification)

TUMR is a developer tool for Android app development on Windows. Notes for the reviewers:

1. runFullTrust: TUMR is a desktop app (Tauri) with a command line (`tumr.exe`, App Execution
   Alias `tumr`) and a background service (`tumr-core.exe`) that starts the Android emulator and
   build tools as child processes. These need full trust.

2. Downloads: on the user's click, TUMR downloads the developer tools an Android project needs:
   the Eclipse Temurin JDK (adoptium.net), the Android SDK, emulator and system images (Google,
   dl.google.com), and when the project uses them Node.js (nodejs.org) and Flutter (Google). Each
   download is shown with its size and licence first; the user accepts each licence. TUMR checks
   checksums and the publishers' signatures before it unpacks or runs anything. These tools are
   separate programs for building the user's own apps; they do not change what TUMR itself does.

3. Administrator prompt: TUMR's helper `tumr-elevate.exe` asks Windows for admin rights only for
   two named settings, and only when one is off: Windows Hypervisor Platform (the emulator needs
   it) and long paths. Each one is a separate Windows prompt the user can decline.

4. Agent connections: with the user's click, TUMR writes its MCP server entry into the settings
   of coding agents the user has (Claude Code, Codex, Grok Build, VS Code, Antigravity, Claude
   Desktop), pointing at the App Execution Alias `tumr`.

5. Updates: the Store copy is updated only by the Store; TUMR's own updater is off in it.

To try it: open the app, create a project with "Create Project" (the Kotlin template), accept the
tool downloads and run it. The emulator needs hardware virtualization and Windows Hypervisor
Platform (TUMR offers to turn it on); an Android phone with USB debugging works as well.
