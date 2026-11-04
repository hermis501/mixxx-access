<#
.SYNOPSIS
  Builds a Mixxx Access release: release builds of the app and the plugin,
  the assembled dist\MixxxAccess folder, a portable zip and the installer.

.EXAMPLE
  powershell -ExecutionPolicy Bypass -File tools\build-release.ps1
  powershell -ExecutionPolicy Bypass -File tools\build-release.ps1 -SkipInstaller

  Output in dist\:
    MixxxAccess\                          the release folder
    MixxxAccess-<version>-portable.zip
    MixxxAccess-<version>-setup.exe
#>
param(
    # Must match the Qt that Mixxx ships (see CLAUDE.md, "Qt version lock").
    [string]$QtDir = "C:\Qt\6.5.3\msvc2019_64",
    [string]$Iscc = "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe",
    [switch]$SkipInstaller
)

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
$dist = Join-Path $root "dist"
$stage = Join-Path $dist "MixxxAccess"

function Step($message) { Write-Host "==> $message" -ForegroundColor Cyan }
function Run($exe, [string[]]$arguments) {
    & $exe @arguments
    if ($LASTEXITCODE -ne 0) { throw "$exe failed with exit code $LASTEXITCODE" }
}

$fullVersion = (Select-String -Path (Join-Path $root "app\Cargo.toml") -Pattern '^version\s*=\s*"([^"]+)"').Matches[0].Groups[1].Value
# Shown to users (installer, file names): "1.0" for 1.0.0.
$version = if ($fullVersion -match '^(\d+\.\d+)\.0$') { $Matches[1] } else { $fullVersion }
Step "Mixxx Access $version ($fullVersion)"

# The plugin carries its own version (Windows file properties).
$pluginVersion = (Select-String -Path (Join-Path $root "plugin\CMakeLists.txt") -Pattern 'project\(mixxxaccess VERSION ([\d.]+)').Matches[0].Groups[1].Value
if ($pluginVersion -ne $fullVersion) {
    throw "Version mismatch: app\Cargo.toml has $fullVersion, plugin\CMakeLists.txt has $pluginVersion"
}

# The app refuses Mixxx versions whose Qt can't load the plugin, using
# PLUGIN_QT_VERSION; it must match the Qt the plugin is built with.
$qtVersion = (Split-Path (Split-Path $QtDir -Parent) -Leaf)   # C:\Qt\6.5.3\msvc2019_64 -> 6.5.3
$declared = (Select-String -Path (Join-Path $root "app\src\mixxxcheck.rs") -Pattern 'PLUGIN_QT_VERSION: \(u16, u16\) = \((\d+), (\d+)\)').Matches[0]
$declaredVersion = "$($declared.Groups[1].Value).$($declared.Groups[2].Value)"
if (-not $qtVersion.StartsWith("$declaredVersion.")) {
    throw "PLUGIN_QT_VERSION in app\src\mixxxcheck.rs is $declaredVersion but the plugin is built with Qt $qtVersion"
}

Step "Testing the app"
Push-Location (Join-Path $root "app")
try {
    Run cargo @("test", "--quiet")
    Step "Building the app (release)"
    Run cargo @("build", "--release")
} finally { Pop-Location }

Step "Building the plugin (Release, Qt from $QtDir)"
$pluginBuild = Join-Path $root "plugin\build"
Run cmake @("-S", (Join-Path $root "plugin"), "-B", $pluginBuild, "-G", "Visual Studio 18 2026", "-A", "x64", "-DCMAKE_PREFIX_PATH=$QtDir")
Run cmake @("--build", $pluginBuild, "--config", "Release")
$pluginDll = Join-Path $pluginBuild "plugins\generic\mixxxaccess.dll"

# The plugin runs inside Mixxx with Mixxx's runtime: it must depend on Qt and
# KERNEL32 only (static CRT). Catch a changed build setup before shipping.
$vswhere = "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe"
$vsPath = & $vswhere -latest -products * -property installationPath
$dumpbin = Get-ChildItem "$vsPath\VC\Tools\MSVC\*\bin\Hostx64\x64\dumpbin.exe" | Select-Object -Last 1
if ($dumpbin) {
    $deps = & $dumpbin.FullName /dependents $pluginDll | Select-String '^\s+(\S+\.dll)\s*$' | ForEach-Object { $_.Matches[0].Groups[1].Value }
    $unexpected = $deps | Where-Object { $_ -notmatch '^(Qt6\w+|KERNEL32)\.dll$' }
    if ($unexpected) { throw "Plugin depends on unexpected DLLs: $($unexpected -join ', ')" }
    Write-Host "    plugin dependencies OK: $($deps -join ', ')"
} else {
    Write-Warning "dumpbin not found, skipping the plugin dependency check"
}

Step "Assembling $stage"
if (Test-Path $stage) { Remove-Item $stage -Recurse -Force }
New-Item -ItemType Directory -Force "$stage\plugins\generic", "$stage\licenses" | Out-Null
$exe = Join-Path $root "app\target\release\mixxxaccess.exe"
Copy-Item $exe $stage
Copy-Item $pluginDll "$stage\plugins\generic\"
Copy-Item (Join-Path $root "app\vendor\nvda\nvdaControllerClient.dll") $stage
Copy-Item (Join-Path $root "app\vendor\nvda\license.txt") "$stage\licenses\nvdaControllerClient-LGPL-2.1.txt"
Copy-Item (Join-Path $root "docs\README.txt") $stage
Copy-Item (Join-Path $root "docs\changes.txt") $stage
Copy-Item (Join-Path $root "LICENSE") "$stage\LICENSE.txt"
# Release builds are GUI-subsystem programs: PowerShell doesn't wait for them with &.
$keys = Start-Process -FilePath "$stage\mixxxaccess.exe" -ArgumentList "--write-keys", "`"$stage\KEYS.txt`"" -Wait -PassThru -NoNewWindow
if ($keys.ExitCode -ne 0 -or -not (Test-Path "$stage\KEYS.txt")) { throw "KEYS.txt was not generated" }

Step "Creating the portable zip"
# Releases of other versions would otherwise pile up next to the new one.
Get-ChildItem $dist -File -Filter "MixxxAccess-*" | Where-Object { $_.Name -notlike "MixxxAccess-$version-*" } | Remove-Item
$zip = Join-Path $dist "MixxxAccess-$version-portable.zip"
if (Test-Path $zip) { Remove-Item $zip -Force }
Compress-Archive -Path $stage -DestinationPath $zip

if (-not $SkipInstaller) {
    Step "Creating the installer"
    if (-not (Test-Path $Iscc)) { throw "Inno Setup compiler not found at $Iscc (install Inno Setup 6 or pass -Iscc)" }
    Run $Iscc @("/Q", "/DAppVersion=$version", "/DSourceDir=$stage", "/DOutputDir=$dist", (Join-Path $root "installer\mixxxaccess.iss"))

    # Install the result silently for the current user into a temp folder and
    # check what it leaves: the Mixxx location in the registry (read back by
    # the installed app), no setup.toml, and nothing after uninstalling.
    # A silent uninstall never removes user data.
    Step "Checking the installer"
    # A real installation shares the uninstall entry and registry key (same
    # AppId); a test install/uninstall would break it, so skip the check then.
    # /CURRENTUSER is ignored when this shell runs elevated (setup then
    # installs for all users), so look at both HKCU and HKLM.
    $uninstallKeys = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\{6F0C2A3E-8B41-4D7A-9E15-3C2B7A9D4E61}_is1",
                     "HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\{6F0C2A3E-8B41-4D7A-9E15-3C2B7A9D4E61}_is1"
    $appKeys = "HKCU:\Software\Mixxx Access", "HKLM:\Software\Mixxx Access"
    if ($uninstallKeys | Where-Object { Test-Path $_ }) {
        Write-Warning "Mixxx Access is installed on this PC; skipping the installer check."
    } else {
        $setupExe = Join-Path $dist "MixxxAccess-$version-setup.exe"
        $testDir = Join-Path $env:TEMP "MixxxAccess-installer-check"
        if (Test-Path $testDir) { Remove-Item $testDir -Recurse -Force }
        $install = Start-Process $setupExe -ArgumentList "/VERYSILENT", "/SUPPRESSMSGBOXES", "/CURRENTUSER", "/NOICONS", "/DIR=`"$testDir`"" -Wait -PassThru
        if ($install.ExitCode -ne 0) { throw "test install failed ($($install.ExitCode))" }
        try {
            $recorded = $appKeys | ForEach-Object { (Get-ItemProperty $_ -ErrorAction SilentlyContinue).MixxxPath } | Where-Object { $_ } | Select-Object -First 1
            if (-not $recorded) { throw "the installer did not record the Mixxx location in $($appKeys -join ' or ')" }
            if (Test-Path "$testDir\setup.toml") { throw "the installer still writes setup.toml" }
            $foundFile = Join-Path $env:TEMP "mixxxaccess-find-mixxx.txt"
            $check = Start-Process "$testDir\mixxxaccess.exe" -ArgumentList "--find-mixxx" -Wait -PassThru -NoNewWindow -RedirectStandardOutput $foundFile
            $found = (Get-Content $foundFile -Raw).Trim()
            if ($check.ExitCode -ne 0 -or $found -ne $recorded) { throw "the installed app finds '$found', the installer recorded '$recorded'" }
            Write-Host "    Mixxx location recorded and found: $recorded"
            Write-Host "    installed version: $((Get-Item "$testDir\mixxxaccess.exe").VersionInfo.ProductVersion)"
        } finally {
            $uninstall = Start-Process "$testDir\unins000.exe" -ArgumentList "/VERYSILENT", "/SUPPRESSMSGBOXES" -Wait -PassThru
            if ($uninstall.ExitCode -ne 0) { Write-Warning "test uninstall failed ($($uninstall.ExitCode)), remove $testDir manually" }
        }
        Start-Sleep 2
        $left = $appKeys + $uninstallKeys | Where-Object { Test-Path $_ }
        if ($left) { throw "the uninstaller left registry keys behind: $($left -join ', ')" }
        if (Test-Path "$testDir\mixxxaccess.exe") { throw "the uninstaller left files in $testDir" }
        Write-Host "    uninstalled: program and registry entry removed"
    }
}

Step "Done"
Get-ChildItem $dist -File | ForEach-Object { "    {0}  ({1:N1} MB)" -f $_.Name, ($_.Length / 1MB) }
Get-ChildItem $stage -Recurse -File | ForEach-Object { "    MixxxAccess\" + $_.FullName.Substring($stage.Length + 1) }
