<#
.SYNOPSIS
  RD-3: TUMR Mate's own release key. Run by the owner, once, in a terminal of their own.

  Without a parameter: makes the key in %USERPROFILE%\.tumr-maintainer\keys\mate-release.p12 (it
  asks for a password, which is not shown and not stored anywhere) and writes the
  certificate's public fingerprint to apps\tumr-mate\release-key.sha256, which is committed.
  An existing key is never replaced: an update signed with another key cannot be installed, and
  people would lose the projects in Mate.

.PARAMETER CheckBackup
  A copy of the key file, for example on a USB stick: says whether it is the same key.
.PARAMETER CopySecret
  Puts the key file as text on the clipboard, for the GitHub secret MATE_KEYSTORE_BASE64.

.NOTES
  Run from the repository root. ASCII only (Windows PowerShell 5.1 reads scripts as ANSI).
#>
param([string]$CheckBackup, [switch]$CopySecret, [string]$Folder = "$env:USERPROFILE\.tumr-maintainer\keys")
$ErrorActionPreference = "Stop"

$key = Join-Path $Folder "mate-release.p12"
$print = "apps\tumr-mate\release-key.sha256"

if ($CheckBackup) {
  if (-not (Test-Path $CheckBackup -PathType Leaf)) { throw "$CheckBackup does not exist" }
  if ((Resolve-Path $CheckBackup).Path -eq (Resolve-Path $key).Path) { throw "that is the key itself, not a copy" }
  if ((Get-FileHash $CheckBackup).Hash -ne (Get-FileHash $key).Hash) { throw "$CheckBackup is NOT the same key" }
  Write-Host "The copy is complete: $CheckBackup"
  exit 0
}
if ($CopySecret) {
  Set-Clipboard ([Convert]::ToBase64String([IO.File]::ReadAllBytes($key)))
  Write-Host "Copied. Paste it as the secret MATE_KEYSTORE_BASE64, then copy something else."
  exit 0
}

if (Test-Path $key) { throw "$key exists already and is kept: Mate's key never changes" }
if (-not (Test-Path "apps\tumr-mate")) { throw "run this from the repository root" }
$java = @($env:JAVA_HOME) + @(Get-ChildItem "D:\UMR\jdks", "$env:USERPROFILE\.tumr\jdks" -Directory -ErrorAction SilentlyContinue | ForEach-Object { $_.FullName })
$keytool = $java | Where-Object { $_ } | ForEach-Object { Join-Path $_ "bin\keytool.exe" } | Where-Object { Test-Path $_ } | Select-Object -First 1
if (-not $keytool) { throw "no JDK found: set JAVA_HOME to one (TUMR's are under <toolchains>\jdks)" }

function Ask([string]$what) {
  if ([Console]::IsInputRedirected) { return [Console]::In.ReadLine() }
  $hidden = Read-Host $what -AsSecureString
  return (New-Object System.Net.NetworkCredential("", $hidden)).Password
}

Write-Host "Choose a long password (letters, digits and signs of an English keyboard, 12 or more) and keep it in your password manager."
$password = Ask "Password"
if ($password -notmatch '^[\x21-\x7e]{12,}$') { throw "use 12 or more letters, digits and signs, without spaces" }
if ((Ask "The same again") -cne $password) { throw "the two passwords differ; nothing was made" }

New-Item -ItemType Directory -Force $Folder | Out-Null
$cert = Join-Path $env:TEMP "mate-release-$PID.cer"
$common = @("-keystore", $key, "-storetype", "PKCS12", "-alias", "mate", "-storepass:env", "MATE_KEY_PASSWORD")
# keytool writes notes to stderr, which PowerShell 5.1 would take for errors
$ErrorActionPreference = "Continue"
$env:MATE_KEY_PASSWORD = $password
try {
  & $keytool -genkeypair @common -keyalg RSA -keysize 4096 -validity 18250 -dname "CN=TUMR Mate"
  $made = $LASTEXITCODE -eq 0 -and (Test-Path $key)
  if ($made) { & $keytool -exportcert @common -file $cert }
} finally {
  Remove-Item Env:MATE_KEY_PASSWORD
  $password = $null
}
$ErrorActionPreference = "Stop"
if (-not $made) { throw "keytool made no key" }
if (-not (Test-Path $cert)) { throw "the key is made ($key), but its certificate could not be read" }
$sha = (Get-FileHash $cert -Algorithm SHA256).Hash.ToLower()
Remove-Item $cert
[IO.File]::WriteAllText((Join-Path (Get-Location) $print), "$sha`n")
Write-Host "`nThe key: $key"
Write-Host "Its public fingerprint (SHA-256): $sha, written to $print"
Write-Host ""
Write-Host "Next:"
Write-Host "  1. Copy the key to a second place, such as a USB stick, and check the copy:  scripts\mate-key.ps1 -CheckBackup <copy>"
Write-Host "  2. GitHub, Settings, Secrets and variables, Actions: MATE_KEYSTORE_BASE64 (scripts\mate-key.ps1 -CopySecret) and MATE_KEYSTORE_PASSWORD"
