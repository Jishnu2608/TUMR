<#
.SYNOPSIS
  STORE-007: builds the Microsoft Store package (MSIX) of TUMR from release binaries.

.DESCRIPTION
  Copies tumr.exe, tumr-core.exe, tumr-desktop.exe and tumr-elevate.exe with the notices into a
  package layout, fills packaging\msix\AppxManifest.xml, makes the icons from brand\app-icon-1024.png,
  adds those that follow the dark and light taskbar (packaging\msix\icons, listed in resources.pri)
  and packs it with makeappx.exe (Windows SDK). The Store signs what it publishes, so the package
  for the Store stays unsigned. -TestThumbprint signs it with a local test certificate instead,
  for a test install (the certificate's subject must equal -Publisher).

.PARAMETER Alias
  The command name in every terminal. Keep tumr.exe for the Store (STORE-003); a test install
  next to a normal TUMR can use another one (tumr-msix.exe).

.NOTES
  Run from the repository root. ASCII only (Windows PowerShell 5.1 reads scripts as ANSI).
#>
param(
  [Parameter(Mandatory)][string]$Version,
  [string]$BinDir = "target\release",
  [Parameter(Mandatory)][string]$OutFile,
  # from Partner Center (STORE-006); placeholders until then
  [string]$Name = "TUMR.ToolchainUniversalMobileRuntime",
  [string]$Publisher = "CN=TUMR",
  [string]$PublisherName = "TUMR",
  [string]$Alias = "tumr.exe",
  [string]$TestThumbprint = ""
)
$ErrorActionPreference = "Stop"
Set-StrictMode -Version Latest

function Find-KitTool([string]$exe) {
  $c = Get-Command $exe -ErrorAction SilentlyContinue
  if ($c) { return $c.Source }
  $kits = Join-Path ${env:ProgramFiles(x86)} "Windows Kits\10\bin"
  $hit = Get-ChildItem $kits -Recurse -Filter $exe -ErrorAction SilentlyContinue |
    Where-Object { $_.FullName -match "\\x64\\" } | Sort-Object FullName -Descending | Select-Object -First 1
  if ($hit) { return $hit.FullName }
  throw "$exe not found: install the Windows SDK"
}

# the Store wants four numbers, the last one 0
$parts = ($Version -split '[.+-]')[0..2]
$msixVersion = ($parts -join '.') + ".0"

$layout = Join-Path ([System.IO.Path]::GetTempPath()) ("tumr-msix-" + [guid]::NewGuid().ToString("N"))
New-Item -ItemType Directory -Force (Join-Path $layout "Assets") | Out-Null
try {
  foreach ($f in @("tumr.exe", "tumr-core.exe", "tumr-desktop.exe", "tumr-elevate.exe")) {
    Copy-Item (Join-Path $BinDir $f) $layout
  }
  Copy-Item LICENSE, NOTICE, TRADEMARKS.md, THIRD_PARTY_NOTICES.md $layout

  Add-Type -AssemblyName System.Drawing
  $logo = [System.Drawing.Image]::FromFile((Resolve-Path "brand\app-icon-1024.png"))
  try {
    foreach ($a in @(@("Square44x44Logo.png", 44), @("Square150x150Logo.png", 150), @("StoreLogo.png", 50))) {
      $bmp = New-Object System.Drawing.Bitmap $a[1], $a[1]
      $g = [System.Drawing.Graphics]::FromImage($bmp)
      $g.InterpolationMode = [System.Drawing.Drawing2D.InterpolationMode]::HighQualityBicubic
      $g.DrawImage($logo, 0, 0, $a[1], $a[1])
      $g.Dispose()
      $bmp.Save((Join-Path $layout "Assets\$($a[0])"), [System.Drawing.Imaging.ImageFormat]::Png)
      $bmp.Dispose()
    }
  } finally { $logo.Dispose() }
  Copy-Item packaging\msix\icons\*.png (Join-Path $layout "Assets")

  $manifest = Get-Content packaging\msix\AppxManifest.xml -Raw
  $manifest = $manifest.Replace("{{NAME}}", $Name).Replace("{{PUBLISHER}}", $Publisher).Replace("{{PUBLISHER_NAME}}", $PublisherName).Replace("{{VERSION}}", $msixVersion).Replace("{{ALIAS}}", $Alias)
  [System.IO.File]::WriteAllText((Join-Path $layout "AppxManifest.xml"), $manifest, [System.Text.UTF8Encoding]::new($false))

  # without this index Windows does not see the icons for a size or a theme
  $makepri = Find-KitTool "makepri.exe"
  $config = "$layout-pri.xml"
  & $makepri createconfig /cf $config /dq en-US /o | Out-Null
  if ($LASTEXITCODE -ne 0) { throw "makepri createconfig failed ($LASTEXITCODE)" }
  & $makepri new /pr $layout /cf $config /mn (Join-Path $layout "AppxManifest.xml") /of (Join-Path $layout "resources.pri") /o | Out-Null
  if ($LASTEXITCODE -ne 0) { throw "makepri new failed ($LASTEXITCODE)" }

  $makeappx = Find-KitTool "makeappx.exe"
  & $makeappx pack /d $layout /p $OutFile /o | Out-Null
  if ($LASTEXITCODE -ne 0) { throw "makeappx failed ($LASTEXITCODE)" }
  if ($TestThumbprint) {
    $signtool = Find-KitTool "signtool.exe"
    & $signtool sign /fd SHA256 /sha1 $TestThumbprint /s My $OutFile | Out-Null
    if ($LASTEXITCODE -ne 0) { throw "test signing failed ($LASTEXITCODE)" }
  }
  Write-Host "MSIX $msixVersion ($Name, alias $Alias): $OutFile"
} finally {
  Remove-Item $layout, "$layout-pri.xml" -Recurse -Force -ErrorAction SilentlyContinue
}
