<#
.SYNOPSIS
  Writes the winget manifests of a published release (DIST-003) from its releases.json, so the
  address, the SHA-256 and the date are the published ones, and checks them with `winget validate`.

.DESCRIPTION
  Output: dist\winget\<version>\ with the three files winget-pkgs expects (version, installer,
  default locale). It submits nothing. The winget workflow (.github\workflows\winget.yml) runs
  this script for each published release; by hand:

    powershell -File scripts\winget-manifest.ps1 -Version 0.1.39

.PARAMETER Version
  The released version, without "v". Default: the version in Cargo.toml.
.PARAMETER ReleasesJson
  A local releases.json. Default: the one attached to the GitHub release.
.PARAMETER NoValidate
  Do not run `winget validate` (a machine without winget).

.NOTES
  Run from the repository root. ASCII only (Windows PowerShell 5.1 reads scripts as ANSI).
#>
param(
  [string]$Version,
  [string]$ReleasesJson,
  [string]$OutDir,
  [switch]$NoValidate
)
$ErrorActionPreference = "Stop"
Set-StrictMode -Version Latest
[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12

# The identifier never changes once the package is in winget-pkgs.
$id = "TUMR.TUMR"
# not newer than the winget on GitHub's runner knows (1.11 knows 1.10.0): an unknown one gives a warning, and `winget validate` fails on it
$schema = "1.10.0"
$repo = "https://github.com/Jishnu2608/TUMR"
$product = "Toolchain Universal Mobile Runtime"

if (-not $Version) {
  $Version = (Select-String -Path Cargo.toml -Pattern '^version = "([^"]+)"' | Select-Object -First 1).Matches[0].Groups[1].Value
}
if ($Version -notmatch '^\d+\.\d+\.\d+$') { throw "version '$Version': expected x.y.z" }
if (-not $OutDir) { $OutDir = "dist\winget\$Version" }

if ($ReleasesJson) {
  $json = Get-Content $ReleasesJson -Raw -Encoding UTF8
} else {
  $r = Invoke-WebRequest "$repo/releases/download/v$Version/releases.json" -UseBasicParsing
  $json = if ($r.Content -is [byte[]]) { [Text.Encoding]::UTF8.GetString($r.Content) } else { $r.Content }
}
$release = ($json.TrimStart([char]0xFEFF) | ConvertFrom-Json).releases | Where-Object { $_.version -eq $Version } | Select-Object -First 1
if (-not $release) { throw "releases.json has no version $Version" }
if ($release.channel -ne "stable") { throw "$Version is a $($release.channel) release: winget gets stable ones only" }
$setup = @($release.files | Where-Object { $_.kind -eq "installer" })
if ($setup.Count -ne 1) { throw "expected one installer in releases.json, found $($setup.Count)" }
$setup = $setup[0]
$want = "$repo/releases/download/v$Version/"
if (-not $setup.url.StartsWith($want)) { throw "the installer's address is $($setup.url), expected $want..." }
if ($setup.sha256 -notmatch '^[0-9a-f]{64}$') { throw "the installer's SHA-256 is not valid: $($setup.sha256)" }

$head = {
  param($kind)
  "# yaml-language-server: `$schema=https://aka.ms/winget-manifest.$kind.$schema.schema.json`n`nPackageIdentifier: $id`nPackageVersion: $Version`n"
}
$foot = { param($kind) "ManifestType: $kind`nManifestVersion: $schema`n" }

# Tauri's NSIS installer: per user, `/S` is silent (winget's default switch for nullsoft).
# ProductCode is the key under HKCU\...\Uninstall; winget finds an installed copy by it.
$installer = (& $head "installer") + @"
InstallerType: nullsoft
Scope: user
InstallModes:
- interactive
- silent
UpgradeBehavior: install
MinimumOSVersion: 10.0.$($release.min_windows_build).0
ReleaseDate: $($release.date)
ProductCode: $product
AppsAndFeaturesEntries:
- DisplayName: $product
  Publisher: tumr
  ProductCode: $product
Installers:
- Architecture: x64
  InstallerUrl: $($setup.url)
  InstallerSha256: $($setup.sha256.ToUpper())

"@ + (& $foot "installer")

$locale = (& $head "defaultLocale") + @"
PackageLocale: en-US
Publisher: tumr
PublisherUrl: $repo
PublisherSupportUrl: $repo/issues
PackageName: $product
PackageUrl: $repo
License: Apache-2.0
LicenseUrl: $repo/blob/v$Version/LICENSE
ShortDescription: See and test your Android app beside your AI coding agent.
Description: |-
  Toolchain Universal Mobile Runtime prepares the Android toolchain, runs an emulator, shows the
  running app beside your coding agent and gives the agent the screen, the errors and the
  controls (command line and MCP). It runs Kotlin, Java, Flutter, React Native, Expo and web
  projects, on an emulator or a USB phone.
Moniker: tumr
Tags:
- ai-agent
- android
- android-emulator
- developer-tools
- expo
- flutter
- kotlin
- mcp
- mobile-development
- react-native
ReleaseNotesUrl: $repo/releases/tag/v$Version
Documentations:
- DocumentLabel: Getting started
  DocumentUrl: $repo/blob/main/docs/user/getting-started.md

"@ + (& $foot "defaultLocale")

$main = (& $head "version") + "DefaultLocale: en-US`n" + (& $foot "version")

# a folder of its own: `winget validate` reads every file in it
if (Test-Path $OutDir) { Get-ChildItem $OutDir -Filter "$id*.yaml" | Remove-Item -Confirm:$false }
New-Item -ItemType Directory -Force $OutDir | Out-Null
$OutDir = (Resolve-Path $OutDir).Path
$files = [ordered]@{ "$id.yaml" = $main; "$id.installer.yaml" = $installer; "$id.locale.en-US.yaml" = $locale }
foreach ($f in $files.Keys) {
  [IO.File]::WriteAllText((Join-Path $OutDir $f), ($files[$f] -replace "`r`n", "`n"), [Text.UTF8Encoding]::new($false))
}
Write-Host "winget manifests for $id $Version in $OutDir"

if (-not $NoValidate) {
  winget validate --manifest $OutDir --disable-interactivity
  if ($LASTEXITCODE -ne 0) { throw "winget validate failed ($LASTEXITCODE)" }
}
