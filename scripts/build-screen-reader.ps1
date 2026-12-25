# Builds crates/tumr-device/screen/screen.dex, the small reader TUMR runs on the device (TB-86).
# Needed only after a change of Screen.java; the built file is in the repository.
param([Parameter(Mandatory)][string]$Sdk, [Parameter(Mandatory)][string]$Jdk)
$ErrorActionPreference = 'Stop'
$from = Join-Path $PSScriptRoot '..\crates\tumr-device\screen'
$android = Get-ChildItem (Join-Path $Sdk 'platforms\android-*\android.jar') | Sort-Object { [double]($_.Directory.Name -replace '^android-', '') } | Select-Object -Last 1
$d8 = Get-ChildItem (Join-Path $Sdk 'build-tools\*\lib\d8.jar') | Sort-Object { [version]($_.Directory.Parent.Name -replace '-.*') } | Select-Object -Last 1
$work = Join-Path ([IO.Path]::GetTempPath()) "tumr-screen-$PID"
New-Item -ItemType Directory $work | Out-Null
try {
    & "$Jdk\bin\javac.exe" -nowarn -g:none --release 8 -cp $android.FullName -d $work (Join-Path $from 'Screen.java')
    if ($LASTEXITCODE) { throw 'javac failed' }
    & "$Jdk\bin\java.exe" -cp $d8.FullName com.android.tools.r8.D8 --release --min-api 26 --lib $android.FullName --output $work "$work\com\tumr\device\Screen.class"
    if ($LASTEXITCODE) { throw 'd8 failed' }
    Copy-Item "$work\classes.dex" (Join-Path $from 'screen.dex') -Force
    "screen.dex: $((Get-Item (Join-Path $from 'screen.dex')).Length) bytes"
} finally { Remove-Item $work -Recurse -Force }
