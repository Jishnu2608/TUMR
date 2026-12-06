# USB-701: what TUMR leaves running on the PC and on the phone. Run after each reliability case.
# Prints the counts and exits 1 when something is left that should not be.
#   -Idle    nothing of TUMR may run (after stop): no tumr-core, no TUMR adb server (port 5137)
#   default  a session may run: at most one TUMR adb server, one log stream per device, no stale
#            adb forwards, no stale scrcpy server on the phone
# A preview is one server on the phone (shown with its `sh` wrapper and scrcpy's CleanUp helper;
# only the server is counted). Never touches the user's own adb (port 5037) and never prints phone serials.
param([switch]$Idle, [string]$Adb = 'D:\UMR\android-sdk\platform-tools\adb.exe', [int]$Port = 5137)

$problems = @()
$procs = Get-CimInstance Win32_Process -Filter "Name='adb.exe' OR Name='tumr-core.exe' OR Name='tumr.exe' OR Name='tumr-desktop.exe'"
$core = @($procs | Where-Object Name -eq 'tumr-core.exe')
$adbs = @($procs | Where-Object Name -eq 'adb.exe')
$server = @($adbs | Where-Object { $_.CommandLine -match "fork-server" -or ($_.CommandLine -match "-P $Port" -and $_.CommandLine -match 'server') })
$logcat = @($adbs | Where-Object { $_.CommandLine -match 'logcat' })
$shells = @($adbs | Where-Object { $_.CommandLine -match ' shell ' -and $_.CommandLine -notmatch 'logcat' })
"tumr-core: $($core.Count) | adb processes: $($adbs.Count) (server $($server.Count), logcat $($logcat.Count), shell $($shells.Count)) | window: $(@($procs | Where-Object Name -eq 'tumr-desktop.exe').Count)"

$listening = Get-NetTCPConnection -LocalPort $Port -State Listen -ErrorAction SilentlyContinue
if ($Idle) {
    if ($core.Count) { $problems += "tumr-core still running" }
    if ($listening) { $problems += "TUMR's adb server (port $Port) still running" }
    if ($logcat.Count) { $problems += "$($logcat.Count) adb logcat process(es) left" }
} else {
    if ($core.Count -gt 1) { $problems += "$($core.Count) tumr-core processes" }
    # one log stream per device at most
    $byDevice = $logcat | Group-Object { if ($_.CommandLine -match '-s (\S+)') { $Matches[1] } else { '?' } }
    foreach ($g in $byDevice) { if ($g.Count -gt 1) { $problems += "$($g.Count) log streams for one device" } }
    if ($listening) {
        $fwd = & $Adb -P $Port forward --list 2>$null
        $n = @($fwd | Where-Object { $_ -match 'scrcpy' }).Count
        "adb forwards (scrcpy): $n"
        if ($n -gt 1) { $problems += "$n scrcpy forwards (expected at most 1)" }
        $devs = & $Adb -P $Port devices 2>$null | Select-Object -Skip 1 | Where-Object { $_ -match '\tdevice$' } | ForEach-Object { ($_ -split "`t")[0] }
        $i = 0
        foreach ($d in $devs) {
            $i++
            $srv = & $Adb -P $Port -s $d shell "ps -A -o NAME,ARGS 2>/dev/null | grep '^app_process' | grep -c '[s]crcpy.Server'" 2>$null
            "device $i scrcpy servers: $srv"
            if ([int]$srv -gt 1) { $problems += "device $i has $srv scrcpy servers" }
        }
    }
}
if ($problems.Count) { $problems | ForEach-Object { "LEFT: $_" }; exit 1 }
"OK: nothing left behind"
exit 0
