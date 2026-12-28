# Makes this PowerShell look like a PC that never had developer tools; dot-source it:
#     . ./tests/env-matrix/fresh.ps1
# GitHub's Windows machines bring a JDK, Node, Git and an Android SDK. TUMR finds them through
# PATH and these variables, and would reuse them instead of installing its own. Only this
# process and what it starts are changed; the machine's own settings stay as they are.
foreach ($v in 'JAVA_HOME', 'ANDROID_HOME', 'ANDROID_SDK_ROOT', 'ANDROID_NDK', 'ANDROID_NDK_HOME', 'ANDROID_NDK_ROOT', 'ANDROID_NDK_LATEST_HOME') {
    Remove-Item "Env:$v" -ErrorAction SilentlyContinue
}
Get-ChildItem Env: | Where-Object { $_.Name -like 'JAVA_HOME_*' } | ForEach-Object { Remove-Item "Env:$($_.Name)" }
$windows = $env:SystemRoot.TrimEnd('\')
$env:PATH = @($env:PATH -split ';' | Where-Object { $_ -eq $windows -or $_ -like "$windows\*" }) -join ';'
