<#
.SYNOPSIS
  Runs Mixxx Access (debug build) with MIXXXACCESS_TEST_ACTIONS: hotkey actions
  without pressing keys, so no keyboard focus is needed. Loads the test track
  into deck 1, waits for "test: done", prints app.log (spoken text and logged
  control values), closes Mixxx and restores the user's config.toml.

.EXAMPLE
  tools\run-test-actions.ps1 -Steps "ctrl+alt+g;sleep:500;log:[Channel1],file_bpm;ctrl+alt+g"
  Steps: a key of the current key map, "run:<function id>" (any catalog
  function, also "id@deckN"), "sleep:<ms>", "set:<group>,<key>=<value>", or
  "log:<group>,<key>|<group>,<key>".
#>
param([Parameter(Mandatory)][string]$Steps, [int]$TimeoutSec = 180, [string]$Track = "")
$cfg = "$env:APPDATA\MixxxAccess\config.toml"
$exe = Join-Path (Split-Path -Parent $PSScriptRoot) "app\target\debug\mixxxaccess.exe"
$log = "$env:LOCALAPPDATA\MixxxAccess\logs\app.log"
if (-not $Track) {
    $Track = Join-Path $env:TEMP "MixxxAccessTestTone.wav"
    if (-not (Test-Path $Track)) { python -I (Join-Path $PSScriptRoot "make-test-tone.py") $Track | Out-Null }
}
Stop-Process -Name mixxx, mixxxaccess -Force -ErrorAction SilentlyContinue
Start-Sleep 1
# Without a config.toml (first start), test with the defaults and remove the
# file again afterwards, so the user's state is unchanged.
$hadConfig = Test-Path $cfg
$hadDir = Test-Path (Split-Path $cfg)
if (-not $hadConfig) {
    New-Item -ItemType Directory -Force (Split-Path $cfg) | Out-Null
    Copy-Item (Join-Path (Split-Path -Parent $PSScriptRoot) "app\src\default_config.toml") $cfg
}
Copy-Item $cfg "$cfg.testbak" -Force
try {
    (Get-Content $cfg -Raw -Encoding UTF8).Replace("mixxx_args = []", "mixxx_args = ['$Track']") | Set-Content $cfg -Encoding UTF8 -NoNewline
    # A stale log from the previous run would end the wait immediately.
    Remove-Item $log -ErrorAction SilentlyContinue
    $env:MIXXXACCESS_TEST_ACTIONS = $Steps
    $env:MIXXXACCESS_TEST_TOKEN = "testtoken0123456789abcdef"
    $p = Start-Process -FilePath $exe -PassThru -WindowStyle Hidden -RedirectStandardOutput (Join-Path $env:TEMP "mixxxaccess-test-stdout.txt")
    $t = 0
    # Case-sensitive: spoken text "Error: ..." must not end the wait.
    while ($t -lt $TimeoutSec -and -not ((Get-Content $log -ErrorAction SilentlyContinue) -cmatch "\] (test: done|error:|stopped:)") -and -not $p.HasExited) { Start-Sleep 1; $t++ }
    Start-Sleep 2
    Get-Content $log | Where-Object { $_ -notmatch "^\[\s*[\d.]+\] (Configuration|Mixxx:|Mixxx \d)" } | ForEach-Object { $_ -replace '^\[\s*[\d.]+\] ', '' }
} finally {
    Remove-Item Env:\MIXXXACCESS_TEST_ACTIONS, Env:\MIXXXACCESS_TEST_TOKEN -ErrorAction SilentlyContinue
    Stop-Process -Name mixxx -Force -ErrorAction SilentlyContinue
    Start-Sleep 2
    Stop-Process -Name mixxxaccess -Force -ErrorAction SilentlyContinue
    if ($hadConfig) {
        Copy-Item "$cfg.testbak" $cfg -Force
        "config restored: " + (Select-String -Path $cfg -Pattern "^mixxx_args").Line
    } else {
        Remove-Item $cfg
        "config restored: (none, as before)"
    }
    Remove-Item "$cfg.testbak"
    if (-not $hadDir) { Remove-Item (Split-Path $cfg) -Recurse -Force }
}
