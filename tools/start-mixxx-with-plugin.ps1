<#
.SYNOPSIS
  Starts Mixxx with the development plugin and a known bridge token, without
  the companion app, for bridge and UI Automation tests. Optionally loads a
  track into deck 1 (Mixxx loads a file given on its command line).
  Mixxx's console output goes to %TEMP%\mixxx-test-output.txt, so this script
  returns right away even when its own output is piped.

  -Skin runs Mixxx with another skin (Tango, Deere...) from a copy of the
  Mixxx settings in %TEMP%, so the user's own settings keep their skin.

.EXAMPLE
  tools\start-mixxx-with-plugin.ps1 -Track $env:TEMP\MixxxAccessTestTone.wav
  tools\start-mixxx-with-plugin.ps1 -Skin Tango
#>
param(
    [string]$Track = "",
    [string]$Token = "testtoken0123456789abcdef",
    [string]$Mixxx = "C:\Program Files\Mixxx\mixxx.exe",
    [int]$WaitSec = 14,
    [string]$Skin = ""
)
$root = Split-Path -Parent $PSScriptRoot
if (Get-Process mixxx -ErrorAction SilentlyContinue) { throw "Mixxx is already running; close it first." }
# Start-Process has no per-process environment: set it here, the child inherits it.
$saved = @{}
$vars = @{
    QT_PLUGIN_PATH = Join-Path $root "plugin\build\plugins"
    QT_QPA_GENERIC_PLUGINS = "mixxxaccess"
    MIXXXACCESS_TOKEN = $Token
}
foreach ($name in $vars.Keys) { $saved[$name] = [Environment]::GetEnvironmentVariable($name); [Environment]::SetEnvironmentVariable($name, $vars[$name]) }
try {
    $output = Join-Path $env:TEMP "mixxx-test-output.txt"
    $start = @{
        FilePath = $Mixxx; WorkingDirectory = (Split-Path $Mixxx); PassThru = $true
        RedirectStandardOutput = $output; RedirectStandardError = "$output.err"
    }
    $arguments = @()
    if ($Skin) {
        $settings = Join-Path $env:TEMP "MixxxAccessSkinTest"
        Remove-Item $settings -Recurse -Force -ErrorAction SilentlyContinue
        Copy-Item "$env:LOCALAPPDATA\Mixxx" $settings -Recurse -Exclude "mixxx.log*"
        $cfg = Join-Path $settings "mixxx.cfg"
        # UTF-8 without BOM, as Mixxx writes it (paths may hold non-ASCII).
        $text = [IO.File]::ReadAllText($cfg) -replace "(?m)^ResizableSkin .*$", "ResizableSkin $Skin"
        [IO.File]::WriteAllText($cfg, $text, (New-Object Text.UTF8Encoding($false)))
        $arguments += "--settings-path", "`"$settings`""
    }
    if ($Track) { $arguments += "`"$Track`"" }
    if ($arguments) { $start.ArgumentList = $arguments }
    $process = Start-Process @start
} finally {
    foreach ($name in $vars.Keys) { [Environment]::SetEnvironmentVariable($name, $saved[$name]) }
}
Start-Sleep $WaitSec   # skin loading; the bridge listens once the skin exists
"Mixxx started (pid $($process.Id)), bridge token: $Token"
