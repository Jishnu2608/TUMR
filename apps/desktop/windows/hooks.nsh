; NSIS hooks for the per-user installer (REL-001).
; The Runtime Core (tumr-core.exe) runs in the background and the preview window reconnects to
; it (starting it again if it is gone). Before files are replaced or removed: close the desktop
; app first, then stop the Core cleanly (`tumr stop` also stops its emulators), then end any Core
; that is still running, or its file stays locked and the update is only half applied.

; DIST-004: the texts of the pages a person sees. Tauri's template includes this file before it adds
; its pages, so these are set in time. A silent install (/S, updates, winget) shows no page.
!define MUI_WELCOMEPAGE_TITLE "Welcome to TUMR"
!define MUI_WELCOMEPAGE_TEXT "Setup installs Toolchain Universal Mobile Runtime ${VERSION} for your Windows account. It needs no administrator rights.$\r$\n$\r$\nThe Android tools come later: open TUMR after the setup, and it shows you what your project needs before it downloads anything.$\r$\n$\r$\nIf TUMR is open, setup closes it for you.$\r$\n$\r$\nClick Next to continue."
!define MUI_LICENSEPAGE_TEXT_TOP "TUMR is open source under the Apache License 2.0."
!define MUI_DIRECTORYPAGE_TEXT_TOP "This folder holds the TUMR app, about 30 MB. The Android tools go to a folder you choose later, inside the app."
!define MUI_FINISHPAGE_TITLE "TUMR is installed"
!define MUI_FINISHPAGE_TEXT "Open TUMR to set up the Android tools and connect your coding agent."
!define MUI_FINISHPAGE_LINK "Getting started guide"
!define MUI_FINISHPAGE_LINK_LOCATION "${HOMEPAGE}/docs/getting-started/"

!macro TUMR_STOP_ALL
  nsExec::Exec 'taskkill /F /IM tumr-desktop.exe'
  IfFileExists "$INSTDIR\tumr.exe" 0 +2
    nsExec::Exec '"$INSTDIR\tumr.exe" stop'
  nsExec::Exec 'taskkill /F /IM tumr-core.exe'
  ; UPD-003: other tumr.exe processes from this folder (the VS Code extension's `tumr rpc` bridge,
  ; agents' `tumr mcp` servers) keep tumr.exe locked, and the silent installer would leave the old
  ; one in place. Claude Desktop starts the one behind its chats again only when the app itself is
  ; started again; TUMR tells the person (TB-72, `agent_restart.rs`). Only this folder's copy is ended;
  ; the updater itself has exited by now (it starts the installer and returns).
  ; The installer is 32-bit, so plain `powershell` is the 32-bit one, which cannot read the path
  ; of a 64-bit process (`Path` is empty): the filter never matched and tumr.exe stayed locked
  ; (live update to 0.1.29, 2026-11-19). Sysnative reaches the 64-bit PowerShell.
  Sleep 1000
  IfFileExists "$WINDIR\Sysnative\WindowsPowerShell\v1.0\powershell.exe" 0 tumr_ps_plain
    nsExec::Exec `"$WINDIR\Sysnative\WindowsPowerShell\v1.0\powershell.exe" -NoProfile -NonInteractive -Command "Get-Process tumr -ErrorAction SilentlyContinue | Where-Object { $$_.Path -eq '$INSTDIR\tumr.exe' } | Stop-Process -Force"`
    Goto tumr_ps_done
  tumr_ps_plain:
    nsExec::Exec `powershell -NoProfile -NonInteractive -Command "Get-Process tumr -ErrorAction SilentlyContinue | Where-Object { $$_.Path -eq '$INSTDIR\tumr.exe' } | Stop-Process -Force"`
  tumr_ps_done:
  Sleep 500
!macroend

!macro NSIS_HOOK_PREINSTALL
  ; UX-AUDIT-01 D-12: Windows 11 (build 22000) or newer, checked before anything is copied
  ; (the same minimum as `min_windows_build` in releases.json). A silent install (/S, updates)
  ; stops without the box; updates are not offered below that build anyway.
  ReadRegStr $0 HKLM "SOFTWARE\Microsoft\Windows NT\CurrentVersion" "CurrentBuildNumber"
  StrCmp $0 "" tumr_build_ok
  IntCmp $0 22000 tumr_build_ok 0 tumr_build_ok
    IfSilent +2
      MessageBox MB_ICONSTOP|MB_OK "Toolchain Universal Mobile Runtime needs Windows 11 (build 22000 or newer). This PC runs Windows build $0, so nothing was installed."
    Abort
  tumr_build_ok:
  !insertmacro TUMR_STOP_ALL
!macroend

!macro NSIS_HOOK_POSTINSTALL
  ; RENAME-001 (2026-11-20): the product was installed as "AI Mobile Runtime" before. Its own
  ; uninstaller runs silently and in place (`_?=`, so this waits for it): it stops the old Core and
  ; emulators, takes its folder off the PATH and removes its files, Start menu entry and registry
  ; entry. The data folder (.umr) and the toolchains stay; the first `tumr` run below takes the
  ; data folder over (.tumr) and the agents are moved to the new name (`agent repoint`).
  StrCmp "$INSTDIR" "$LOCALAPPDATA\AI Mobile Runtime" tumr_no_legacy
  IfFileExists "$LOCALAPPDATA\AI Mobile Runtime\uninstall.exe" 0 tumr_no_legacy
    ExecWait '"$LOCALAPPDATA\AI Mobile Runtime\uninstall.exe" /S _?=$LOCALAPPDATA\AI Mobile Runtime'
    Delete "$LOCALAPPDATA\AI Mobile Runtime\uninstall.exe"
    RMDir "$LOCALAPPDATA\AI Mobile Runtime"
  tumr_no_legacy:
  ; W9 / DEC-042: the install folder goes on the user PATH only if the user chose it earlier
  ; (`tumr path add` or the app's checkbox); off by default. An update that ran the uninstaller
  ; took it out; this puts it back.
  nsExec::Exec '"$INSTDIR\tumr.exe" path restore'
  ; DEC-055: agent configs hold tumr.exe's absolute path; point all-projects entries here
  nsExec::Exec '"$INSTDIR\tumr.exe" agent repoint'
  ; TB-71: the silent form of the uninstaller. Tauri registers only UninstallString, so
  ; `winget uninstall` opened the uninstaller's window and reported success before it was answered.
  WriteRegStr SHCTX "${UNINSTKEY}" "QuietUninstallString" '"$INSTDIR\uninstall.exe" /S'
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  !insertmacro TUMR_STOP_ALL
  ; W9: take the folder off the PATH while tumr.exe still exists; the choice is kept, so a
  ; reinstall or update puts it back (`path restore` above)
  IfFileExists "$INSTDIR\tumr.exe" 0 +2
    nsExec::Exec '"$INSTDIR\tumr.exe" path remove --keep-choice'
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  ; DEV-003b: the emulator always writes its console token to %USERPROFILE% (it cannot be moved).
  ; The Core leaves a marker in its data folder when its own emulator start created that file;
  ; only then is the token removed (Android Studio shares it otherwise). TUMR_HOME moves the data
  ; folder, so both places are checked.
  ReadEnvStr $0 TUMR_HOME
  StrCmp $0 "" 0 +2
    StrCpy $0 "$PROFILE\.tumr"
  IfFileExists "$0\emulator-console-token.created" 0 tumr_token_done
    Delete "$PROFILE\.emulator_console_auth_token"
    Delete "$0\emulator-console-token.created"
  tumr_token_done:
  ; User data is kept on purpose: emulator images, AVDs and toolchains can be many GB and
  ; may be shared with other projects. Say where they are (silent uninstalls skip this).
  IfSilent +2
    MessageBox MB_OK|MB_ICONINFORMATION "Toolchain Universal Mobile Runtime was removed.$\r$\n$\r$\nYour data was kept: settings and logs in %USERPROFILE%\.tumr, and the toolchains / emulator images in the folder you chose (by default also inside %USERPROFILE%\.tumr). Delete those folders yourself if you no longer need them."
!macroend
