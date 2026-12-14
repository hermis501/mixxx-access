<#
.SYNOPSIS
  Builds a Mixxx Access release: release builds of the app and the plugin,
  the assembled dist\MixxxAccess folder and the installer; on request a
  portable zip, and the GitHub release with both.

.EXAMPLE
  powershell -ExecutionPolicy Bypass -File tools\build-release.ps1
  powershell -ExecutionPolicy Bypass -File tools\build-release.ps1 -SkipInstaller
  powershell -ExecutionPolicy Bypass -File tools\build-release.ps1 -Portable
  powershell -ExecutionPolicy Bypass -File tools\build-release.ps1 -Publish

  Output in dist\:
    MixxxAccess\                          the release folder
    MixxxAccess-<version>-setup.exe
    MixxxAccess-<version>-portable.zip    with -Portable or -Publish

  -Publish creates the GitHub release v<version> (gh CLI, logged in) with the
  installer and the zip, the notes of this version from docs\changes.txt and
  SHA-256 checksums. The work tree must be committed and pushed, and the
  release must not exist yet.
#>
param(
    # Must match the Qt that Mixxx ships (see CLAUDE.md, "Qt version lock").
    [string]$QtDir = "C:\Qt\6.5.3\msvc2019_64",
    [string]$Iscc = "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe",
    [switch]$SkipInstaller,
    [switch]$Portable,
    [switch]$Publish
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

$tag = "v$version"
if ($Publish) {
    if ($SkipInstaller) { throw "-Publish needs the installer; leave out -SkipInstaller" }
    # The release points at the current commit, so it must be what GitHub has.
    $dirty = git -C $root status --porcelain
    if ($dirty) { throw "Commit your changes before publishing:`n$($dirty -join "`n")" }
    git -C $root fetch --quiet origin
    if (-not (git -C $root branch -r --contains HEAD)) { throw "Push the current commit before publishing (git push)" }
    Push-Location $root
    try { $repo = gh repo view --json nameWithOwner --jq .nameWithOwner } finally { Pop-Location }
    if (-not $repo) { throw "gh can't see the GitHub repository (gh auth login?)" }
    # "release not found" goes to stderr, which "Stop" would turn into an error.
    $ErrorActionPreference = "Continue"
    gh release view $tag --repo $repo 2>&1 | Out-Null
    $exists = $LASTEXITCODE -eq 0
    $ErrorActionPreference = "Stop"
    if ($exists) { throw "The GitHub release $tag exists already" }
    $Portable = $true
}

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

# Earlier builds (other versions, a zip from an earlier -Portable run) would
# otherwise pile up next to the new ones.
Get-ChildItem $dist -File -Filter "MixxxAccess-*" | Remove-Item
$zip = Join-Path $dist "MixxxAccess-$version-portable.zip"
$setupExe = Join-Path $dist "MixxxAccess-$version-setup.exe"
if ($Portable) {
    Step "Creating the portable zip"
    # An empty portable.dat makes mixxxaccess.exe keep config.toml and its logs
    # in its own folder (config::portable_dir). Only the zip has it, not the
    # installer.
    $marker = Join-Path $stage "portable.dat"
    New-Item -ItemType File -Path $marker -Force | Out-Null
    try {
        Compress-Archive -Path $stage -DestinationPath $zip
    } finally {
        Remove-Item $marker
    }
}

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

# The section "Version <version>" of changes.txt, as Markdown: subheadings
# become headings, indented key tables become code blocks (Markdown would
# join their lines), bullets stay bullets.
function ReleaseNotes($changesFile, $version) {
    $lines = (Get-Content $changesFile -Encoding UTF8) + ""
    $start = [array]::IndexOf($lines, "Version $version")
    if ($start -lt 0) { throw "docs\changes.txt has no section 'Version $version'" }
    $end = $start + 2
    while ($end -lt $lines.Count -and -not ($lines[$end] -match '^Version ' -and $lines[$end + 1] -match '^-+$')) { $end++ }
    $section = $lines[($start + 2)..($end - 1)]
    $out = New-Object System.Collections.Generic.List[string]
    $inCode = $false; $inBullet = $false; $previousBlank = $true
    for ($i = 0; $i -lt $section.Count; $i++) {
        $line = $section[$i]
        $nextBlank = ($i + 1 -ge $section.Count) -or -not $section[$i + 1].Trim()
        if (-not $line.Trim()) {
            if ($inCode) { $out.Add('```'); $inCode = $false }
            $inBullet = $false; $previousBlank = $true
            $out.Add(""); continue
        }
        if ($line -match '^- ') { $inBullet = $true }
        if (-not $inCode -and $previousBlank -and -not $inBullet -and $line -match '^  \S') { $out.Add('```'); $inCode = $true }
        if (-not $inCode -and $previousBlank -and $nextBlank -and $line -match '^\S' -and $line -notmatch '^- ') {
            $out.Add("### $line")
        } else {
            $out.Add($line)
        }
        $previousBlank = $false
    }
    if ($inCode) { $out.Add('```') }
    ($out -join "`n").Trim()
}

if ($Publish) {
    Step "Publishing the GitHub release $tag"
    $assets = @($setupExe, $zip)
    $sums = $assets | ForEach-Object { "{0}  {1}" -f (Get-FileHash $_ -Algorithm SHA256).Hash.ToLower(), (Split-Path $_ -Leaf) }
    $notes = (ReleaseNotes (Join-Path $root "docs\changes.txt") $version) +
        "`n`n### Downloads`n`n" +
        "- ``MixxxAccess-$version-setup.exe``: the installer (recommended).`n" +
        "- ``MixxxAccess-$version-portable.zip``: unpack anywhere and run mixxxaccess.exe.`n`n" +
        "SHA-256:`n`n" + '```' + "`n$($sums -join "`n")`n" + '```' + "`n"
    $notesFile = Join-Path $env:TEMP "mixxxaccess-release-notes.md"
    [IO.File]::WriteAllText($notesFile, $notes, (New-Object Text.UTF8Encoding $false))
    Run gh (@("release", "create", $tag) + $assets + @("--repo", $repo, "--target", (git -C $root rev-parse HEAD), "--title", "Mixxx Access $version", "--notes-file", $notesFile))
}

Step "Done"
Get-ChildItem $dist -File | ForEach-Object { "    {0}  ({1:N1} MB)" -f $_.Name, ($_.Length / 1MB) }
Get-ChildItem $stage -Recurse -File | ForEach-Object { "    MixxxAccess\" + $_.FullName.Substring($stage.Length + 1) }
