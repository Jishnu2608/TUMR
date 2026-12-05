# USB-301 phone preview measurement (throwaway): bridge + Tauri viewer on a real phone.
# Latency: taps alternate between the calculator sample's "7" and "AC" keys and the time until its
# display changes on the decoded frame is measured (no phone setting is changed).
# Needs: TUMR's adb server on 5137 with the phone attached, the Kotlin sample open on the phone.
param(
  [string[]]$Sizes = @('1280', '1920'),
  [string]$Query = 'tap=0.142,0.574;0.142,0.465&region=0.05,0.30,0.95,0.38',
  [switch]$Fallback
)
$p = $PSScriptRoot
$adb = "D:\UMR\android-sdk\platform-tools\adb.exe"
$serial = ((& $adb -P 5137 devices) | Select-Object -Skip 1 | Where-Object { $_ -match '\tdevice' } | Select-Object -First 1).Split("`t")[0]
if (-not $serial) { throw 'no phone online on adb port 5137' }
$env:ADB = $adb; $env:ADB_PORT = '5137'; $env:SERIAL = $serial
$env:SCRCPY_SERVER = 'D:\UMR\downloads\scrcpy-server-v5.0.1'
$env:WEB_DIR = "$p\web"
Remove-Item Env:\CLIENT_VERSION -ErrorAction SilentlyContinue
foreach ($s in $Sizes) {
  Get-Process viewer, bridge -ErrorAction SilentlyContinue | Stop-Process -Force
  Start-Sleep 2
  $env:MAX_SIZE = $s
  $env:BITRATE = '8000000'
  $env:VIEW_QUERY = $Query + $(if ($Fallback) { '&nowebcodecs=1' } else { '' })
  $tag = $s + $(if ($Fallback) { '-fallback' } else { '' })
  $log = "$p\target\phone-$tag.log"
  $b = Start-Process "$p\target\release\bridge.exe" -WorkingDirectory "$p\target" -PassThru -WindowStyle Hidden -RedirectStandardOutput $log
  $t = Get-Date; do { Start-Sleep 1 } until ((Get-Content $log -ErrorAction SilentlyContinue) -match 'ready|REFUSED' -or ((Get-Date) - $t).TotalSeconds -gt 40)
  $before = Get-Process msedgewebview2 -ErrorAction SilentlyContinue | ForEach-Object { $_.Id }
  $v = Start-Process "$p\target\release\viewer.exe" -ArgumentList '--auto' -PassThru
  Start-Sleep 5
  $wv = Get-Process msedgewebview2 -ErrorAction SilentlyContinue | Where-Object { $before -notcontains $_.Id }
  $c0 = @{ b = $b.CPU; v = (Get-Process -Id $v.Id).CPU; w = ($wv | Measure-Object CPU -Sum).Sum }
  $t = Get-Date; do { Start-Sleep 2; $c = Get-Content $log } until (($c -match 'AUTO done') -or ((Get-Date) - $t).TotalSeconds -gt 300)
  $secs = ((Get-Date) - $t).TotalSeconds
  $b.Refresh(); $vp = Get-Process -Id $v.Id; $wv = $wv | ForEach-Object { Get-Process -Id $_.Id -ErrorAction SilentlyContinue }
  "=== max_size=$tag"
  $c | Select-String 'session \d|path=|\[result\] (LAT|FPS)|REFUSED|verified' | ForEach-Object { $_.Line }
  "cores avg: bridge {0:N2}, viewer {1:N2}, webview {2:N2}" -f (($b.CPU - $c0.b) / $secs), (($vp.CPU - $c0.v) / $secs), ((($wv | Measure-Object CPU -Sum).Sum - $c0.w) / $secs)
  "RAM MB: bridge {0:N0}, viewer {1:N0}, webview {2:N0}" -f ($b.WorkingSet64 / 1MB), ($vp.WorkingSet64 / 1MB), (($wv | Measure-Object WorkingSet64 -Sum).Sum / 1MB)
  Get-Process viewer, bridge -ErrorAction SilentlyContinue | Stop-Process -Force
}
Remove-Item Env:\SERIAL -ErrorAction SilentlyContinue
