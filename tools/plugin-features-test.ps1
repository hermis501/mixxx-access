<#
.SYNOPSIS
  Tests keyboard navigation and the library/effect features of the plugin
  through its bridge test hooks ("key", "focusinfo"), so no OS keyboard focus
  is needed. Every control that is changed is restored.

.EXAMPLE
  tools\start-mixxx-with-plugin.ps1 -Track $env:TEMP\MixxxAccessTestTone.wav
  tools\plugin-features-test.ps1
#>
param([string]$Token = "testtoken0123456789abcdef")
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
Add-Type @"
using System; using System.Runtime.InteropServices;
public static class TestForeground { [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow(); }
"@
$AE = [System.Windows.Automation.AutomationElement]
# The library part needs Mixxx in front; give the foreground back at the end.
$previousForeground = [TestForeground]::GetForegroundWindow()

$tcp = New-Object Net.Sockets.TcpClient("127.0.0.1", 52764)
$stream = $tcp.GetStream()
$writer = New-Object IO.StreamWriter($stream); $writer.AutoFlush = $true
$reader = New-Object IO.StreamReader($stream)
$script:id = 0
function Bridge($obj) {
    $script:id++; $obj["id"] = $script:id
    $writer.WriteLine(($obj | ConvertTo-Json -Compress))
    while ($true) { $line = $reader.ReadLine(); if ($null -eq $line) { throw "bridge connection closed" }; $m = $line | ConvertFrom-Json; if ($m.id -eq $script:id) { return $m } }
}
function Get-Co($group, $key, $prop = "value") {
    $r = Bridge @{ cmd = "get"; group = $group; key = $key; prop = $prop }
    if ($r.ok) { [double]$r.value } else { $null }
}
function Set-Co($group, $key, $value) { [void](Bridge @{ cmd = "set"; group = $group; key = $key; value = $value }) }
function Key($target, $key, [switch]$Shift, [switch]$Ctrl) {
    $r = Bridge @{ cmd = "key"; target = $target; key = $key; shift = [bool]$Shift; ctrl = [bool]$Ctrl }
    Start-Sleep -Milliseconds 250
    $r.ok
}
function Focus { (Bridge @{ cmd = "focusinfo" }).focus }
[void](Bridge @{ cmd = "hello"; token = $Token })

# Mixxx's start-up question "Allow Mixxx to hide the menu bar?" is modal and
# blocks keys to the main window; answer it like a user would.
$mixxx = Get-Process mixxx
foreach ($w in $AE::RootElement.FindAll([System.Windows.Automation.TreeScope]::Children, (New-Object System.Windows.Automation.PropertyCondition($AE::ProcessIdProperty, $mixxx.Id)))) {
    if ($w.Current.ClassName -eq "QMessageBox") {
        $b = $w.FindFirst([System.Windows.Automation.TreeScope]::Descendants, (New-Object System.Windows.Automation.PropertyCondition($AE::NameProperty, "Always show")))
        if ($b) { $b.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke(); Start-Sleep 1 }
    }
}

$results = @()
function Report($name, $ok, $detail) {
    $script:results += [pscustomobject]@{ Result = $(if ($ok) { "PASS" } else { "FAIL" }); Test = $name; Detail = $detail }
}
$D1 = "[Channel1]"

# --- Tab and Shift+Tab move between named controls --------------------------
$sent = Key "Deck 1 Play/Pause" "Tab"
$next = Focus
$back = $(if (Key "" "Tab" -Shift) { Focus })
Report "Tab / Shift+Tab" ($sent -and $next.name -and $next.name -ne "Deck 1 Play/Pause" -and $back.name -eq "Deck 1 Play/Pause") "Play/Pause -> '$($next.name)' -> back '$($back.name)'"

# --- Space presses a button, Shift+Space long-presses ----------------------
$before = Get-Co $D1 "keylock"
[void](Key "Deck 1 Keylock" "Space"); $after = Get-Co $D1 "keylock"
Set-Co $D1 "keylock" $before
Report "Space on a button" ($after -ne $before) "keylock $before -> $after"
[void](Key "Deck 1 Enable Sync Lock" "Space" -Shift); Start-Sleep -Milliseconds 1500
$sync = Get-Co $D1 "sync_enabled"; Set-Co $D1 "sync_enabled" 0
Report "Shift+Space long press (sync lock)" ($sync -eq 1) "sync_enabled -> $sync"

# --- Arrow keys move a fader ------------------------------------------------
$before = Get-Co $D1 "volume" "parameter"
[void](Key "Deck 1 Volume Control" "Down"); [void](Key "" "Down")
$after = Get-Co $D1 "volume" "parameter"
[void](Key "" "Home")
$restored = Get-Co $D1 "volume" "parameter"
Report "Arrow keys on a fader" (($after -lt $before) -and ([math]::Abs($restored - 1) -lt 0.01)) ("volume {0:N3} -> {1:N3}, Home -> {2:N3}" -f $before, $after, $restored)

# --- Ctrl+Tab jumps to the next area, Ctrl+Shift+Tab back --------------------
[void](Key "Deck 1 Play/Pause" "Tab"); $tabNext = Focus
[void](Key "Deck 1 Play/Pause" "Tab" -Ctrl); $jump = Focus
[void](Key "" "Tab" -Ctrl -Shift); $jumpBack = Focus
Report "Ctrl+Tab / Ctrl+Shift+Tab region jumps" ($jump.name -and $jump.name -ne $tabNext.name -and $jumpBack.name -like "Deck 1 *") "Deck 1 Play/Pause -> '$($jump.name)' (Tab gives '$($tabNext.name)') -> back '$($jumpBack.name)'"

# --- Effect choosers: named, reachable, arrow keys change the effect -------
$m = Get-Process mixxx
$c1 = New-Object System.Windows.Automation.PropertyCondition($AE::ProcessIdProperty, $m.Id)
$c2 = New-Object System.Windows.Automation.PropertyCondition($AE::ClassNameProperty, "MixxxMainWindow")
$win = $AE::RootElement.FindFirst([System.Windows.Automation.TreeScope]::Children, (New-Object System.Windows.Automation.AndCondition($c1, $c2)))
$names = @{}
foreach ($cls in "WEffectSelector", "WEffectChainPresetSelector", "WSearchLineEdit", "WLibrarySidebar", "WTrackTableView") {
    $names[$cls] = @($win.FindAll([System.Windows.Automation.TreeScope]::Descendants, (New-Object System.Windows.Automation.PropertyCondition($AE::ClassNameProperty, $cls))) | ForEach-Object { $_.Current.Name })
}
$unnamed = ($names.GetEnumerator() | ForEach-Object { $_.Value | Where-Object { -not $_ } }).Count
Report "Names of choosers and library widgets" ($unnamed -eq 0) (($names.GetEnumerator() | Sort-Object Name | ForEach-Object { "$($_.Name): " + (($_.Value | Select-Object -First 2) -join ' / ') }) -join "; ")
$slot = "[EffectRack1_EffectUnit1_Effect1]"
$before = Get-Co $slot "loaded_effect"
$reached = Key "Effect unit 1 slot 1 effect" "Down"
$after = Get-Co $slot "loaded_effect"
$name = (Bridge @{ cmd = "effectname"; index = [int]$after }).name
# loaded_effect 0 means "no effect" but can't be set; unloading needs "clear".
if ($before -eq 0) { Set-Co $slot "clear" 1; Set-Co $slot "clear" 0 } else { Set-Co $slot "loaded_effect" $before }
Start-Sleep -Milliseconds 300
$restored = Get-Co $slot "loaded_effect"
Report "Choose an effect with the keyboard" ($reached -and $after -ne $before -and $restored -eq $before) "slot 1 effect #$before -> #$after ($name), restored #$restored"

# --- Library: focus control and selected track ------------------------------
# Mixxx ignores focused_widget unless one of its windows has the system focus
# (librarycontrol.cpp), so bring it to the front like a user working in it.
$active = (Focus).active
if (-not $active) {
    $windowPattern = $win.GetCurrentPattern([System.Windows.Automation.WindowPattern]::Pattern)
    if ($windowPattern.Current.WindowVisualState -eq [System.Windows.Automation.WindowVisualState]::Minimized) {
        $windowPattern.SetWindowVisualState([System.Windows.Automation.WindowVisualState]::Normal)
    }
    # A control takes the focus more reliably than the window itself.
    $search = $win.FindFirst([System.Windows.Automation.TreeScope]::Descendants, (New-Object System.Windows.Automation.PropertyCondition($AE::ClassNameProperty, "WSearchLineEdit")))
    if ($search) { $search.SetFocus() } else { $win.SetFocus() }
    Start-Sleep -Milliseconds 500
    $active = (Focus).active
    # Leave the search box, so focusing it below is a real change.
    [void](Key "Deck 1 Play/Pause" "Tab")
}
Set-Co "[Library]" "focused_widget" 1; Start-Sleep -Milliseconds 300
$search = Focus
Set-Co "[Library]" "focused_widget" 3; Start-Sleep -Milliseconds 300
$list = Focus
Report "Library focus: search box, track list" (($search.name -like "Library search*") -and ($list.name -eq "Track list")) "Mixxx active: $active; search: '$($search.name)', list: '$($list.name)'"
Set-Co "[Library]" "MoveDown" 1; Set-Co "[Library]" "MoveDown" 0; Start-Sleep -Milliseconds 300
$track = Bridge @{ cmd = "selectedtrack" }
Report "Selected track fields" ($track.ok -and $track.fields.title) "row $($track.row) of $($track.rows): $(($track.fields | ConvertTo-Json -Compress))"

$results | Format-Table -AutoSize | Out-String -Width 250
"{0} passed, {1} failed" -f ($results | Where-Object Result -eq PASS).Count, ($results | Where-Object Result -eq FAIL).Count
$tcp.Close()
try { $AE::FromHandle($previousForeground).SetFocus() } catch {}
