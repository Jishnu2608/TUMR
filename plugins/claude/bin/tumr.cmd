@echo off
rem Toolchain Universal Mobile Runtime: finds tumr.exe without PATH and runs it with the given arguments.
rem Order: TUMR_EXE, the default install folder, then tumr.exe on PATH.
setlocal
if defined TUMR_EXE if exist "%TUMR_EXE%" (set "TUMR=%TUMR_EXE%" & goto run)
set "TUMR=%LOCALAPPDATA%\Toolchain Universal Mobile Runtime\tumr.exe"
if exist "%TUMR%" goto run
for /f "delims=" %%i in ('where tumr.exe 2^>nul') do (set "TUMR=%%i" & goto run)
rem P-01: an agent hides stderr; for its MCP server answer with a stand-in that tells it how to install
if /i "%~1"=="mcp" (powershell -NoProfile -NonInteractive -ExecutionPolicy Bypass -File "%~dp0not-installed-mcp.ps1" & exit /b 0)
rem the stop hook: nothing to check without TUMR, so the agent stops as usual
if /i "%~1 %~2"=="agent hook" exit /b 0
echo Toolchain Universal Mobile Runtime is not installed on this PC. Install it from https://github.com/Jishnu2608/TUMR/releases/latest, open it once, then restart this agent. 1>&2
exit /b 9009
:run
"%TUMR%" %*
exit /b %ERRORLEVEL%
