<#
.SYNOPSIS
  Operates Mixxx's on-screen controls through UI Automation, as a screen
  reader does (Invoke, RangeValue), and checks through the plugin bridge that
  the Mixxx control really changed; restores each control afterwards.
  Needs no keyboard focus.

.EXAMPLE
  python tools\make-test-tone.py
  tools\start-mixxx-with-plugin.ps1 -Track $env:TEMP\MixxxAccessTestTone.wav
  tools\gui-controls-test.ps1
#>
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
$AE = [System.Windows.Automation.AutomationElement]
$TOKEN = "testtoken0123456789abcdef"

# --- bridge client ---------------------------------------------------------
$tcp = New-Object Net.Sockets.TcpClient("127.0.0.1", 52764)
$stream = $tcp.GetStream()
$writer = New-Object IO.StreamWriter($stream); $writer.AutoFlush = $true
$reader = New-Object IO.StreamReader($stream)
$script:id = 0
function Bridge($obj) {
    $script:id++; $obj["id"] = $script:id
    $writer.WriteLine(($obj | ConvertTo-Json -Compress))
    while ($true) { $m = $reader.ReadLine() | ConvertFrom-Json; if ($m.id -eq $script:id) { return $m } }
}
function Get-Co($group, $key, $prop = "value") {
    $r = Bridge @{ cmd = "get"; group = $group; key = $key; prop = $prop }
    if ($r.ok) { return [double]$r.value } else { return $null }
}
[void](Bridge @{ cmd = "hello"; token = $TOKEN })

# --- UI Automation ---------------------------------------------------------
$m = Get-Process mixxx
$c1 = New-Object System.Windows.Automation.PropertyCondition($AE::ProcessIdProperty, $m.Id)
foreach ($w in $AE::RootElement.FindAll([System.Windows.Automation.TreeScope]::Children, $c1)) {
    if ($w.Current.ClassName -eq "QMessageBox") {
        $b = $w.FindFirst([System.Windows.Automation.TreeScope]::Descendants, (New-Object System.Windows.Automation.PropertyCondition($AE::NameProperty, "Always show")))
        if ($b) { $b.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke(); Start-Sleep 1 }
    }
}
$c2 = New-Object System.Windows.Automation.PropertyCondition($AE::ClassNameProperty, "MixxxMainWindow")
$win = $AE::RootElement.FindFirst([System.Windows.Automation.TreeScope]::Children, (New-Object System.Windows.Automation.AndCondition($c1, $c2)))
function Find($name) {
    $win.FindFirst([System.Windows.Automation.TreeScope]::Descendants, (New-Object System.Windows.Automation.PropertyCondition($AE::NameProperty, $name)))
}
function Invoke-El($el) { $el.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke(); Start-Sleep -Milliseconds 300 }
function Range-El($el) { $el.GetCurrentPattern([System.Windows.Automation.RangeValuePattern]::Pattern) }

$results = @()
function Report($name, $ok, $detail) {
    $script:results += [pscustomobject]@{ Result = $(if ($ok) { "PASS" } else { "FAIL" }); Control = $name; Detail = $detail }
}

# Toggle buttons: press, the control must flip; press again, it must be back.
function Test-Toggle($name, $group, $key) {
    $el = Find $name
    if (-not $el) { Report $name $false "not found in the UIA tree"; return }
    $before = Get-Co $group $key
    Invoke-El $el
    $after = Get-Co $group $key
    Invoke-El $el
    $restored = Get-Co $group $key
    Report $name (($after -ne $before) -and ($restored -eq $before)) "$group,$key $before -> $after -> $restored"
}

# Knobs and sliders: set to 0.25 through RangeValue, the control parameter must follow.
function Test-Range($name, $group, $key) {
    $el = Find $name
    if (-not $el) { Report $name $false "not found in the UIA tree"; return }
    $range = Range-El $el
    $before = Get-Co $group $key "parameter"
    $range.SetValue(0.25); Start-Sleep -Milliseconds 300
    $after = Get-Co $group $key "parameter"
    $uia = [math]::Round($range.Current.Value, 3)
    $range.SetValue($before); Start-Sleep -Milliseconds 300
    $restored = Get-Co $group $key "parameter"
    $ok = ([math]::Abs($after - 0.25) -le 0.03) -and ([math]::Abs($restored - $before) -le 0.03)
    Report $name $ok ("{0},{1} param {2:N3} -> {3:N3} (UIA {4}) -> {5:N3}" -f $group, $key, $before, $after, $uia, $restored)
}

# Momentary buttons: press, a related control must change.
function Test-Press($name, $group, $watchKey, $restoreScript = $null) {
    $el = Find $name
    if (-not $el) { Report $name $false "not found in the UIA tree"; return }
    $before = Get-Co $group $watchKey
    Invoke-El $el
    $after = Get-Co $group $watchKey
    if ($restoreScript) { & $restoreScript }
    Report $name ($after -ne $before) "$group,$watchKey $before -> $after"
}

$D1 = "[Channel1]"
$EQ1 = "[EqualizerRack1_[Channel1]_Effect1]"
Test-Toggle "Deck 1 Play/Pause" $D1 "play"
Test-Toggle "Deck 1 Keylock" $D1 "keylock"
Test-Toggle "Deck 1 Quantize" $D1 "quantize"
Test-Toggle "Deck 1 Slip Mode" $D1 "slip_enabled"
Test-Toggle "Deck 1 Repeat" $D1 "repeat"
# Sync: tap = sync once, hold = sync lock. Long press through the plugin's
# accessible action (what Shift+Enter does from the keyboard).
$before = Get-Co $D1 "sync_enabled"
$r = Bridge @{ cmd = "doaction"; name = "Deck 1 Enable Sync Lock"; action = "Long press" }
Start-Sleep -Milliseconds 1700
$after = Get-Co $D1 "sync_enabled"
[void](Bridge @{ cmd = "set"; group = $D1; key = "sync_enabled"; value = 0 })
Report "Deck 1 Enable Sync Lock (long press)" ($r.ok -and $before -eq 0 -and $after -eq 1) "sync_enabled $before -> $after (action ok: $($r.ok))"
Test-Toggle "Deck 1 Headphone" $D1 "pfl"
Test-Toggle "Deck 1 Assign Effect Unit 1" "[EffectRack1_EffectUnit1]" "group_[Channel1]_enable"
Test-Toggle "Deck 1 Kill High" $EQ1 "button_parameter3"
Test-Toggle "Deck 1 Kill Mid" $EQ1 "button_parameter2"
Test-Toggle "Deck 1 Kill Low" $EQ1 "button_parameter1"
Test-Toggle "Deck 1 Beatloop" $D1 "loop_enabled"
Test-Press "Deck 1 Beatjump Forward" $D1 "playposition" { [void](Bridge @{ cmd = "set"; group = "[Channel1]"; key = "playposition"; value = 0 }) }
Test-Press "Deck 1 Hotcue 1" $D1 "hotcue_1_status" { [void](Bridge @{ cmd = "set"; group = "[Channel1]"; key = "hotcue_1_clear"; value = 1 }); [void](Bridge @{ cmd = "set"; group = "[Channel1]"; key = "hotcue_1_clear"; value = 0 }) }
Test-Press "Deck 1 Pitch Control up" $D1 "pitch" { [void](Bridge @{ cmd = "set"; group = "[Channel1]"; key = "pitch"; value = 0 }) }
Test-Range "Deck 1 Volume Control" $D1 "volume"
Test-Range "Deck 1 Gain" $D1 "pregain"
Test-Range "Deck 1 Speed Control" $D1 "rate"
Test-Range "Deck 1 High" $EQ1 "parameter3"
Test-Range "Deck 1 Mid" $EQ1 "parameter2"
Test-Range "Deck 1 Low" $EQ1 "parameter1"
Test-Range "Deck 1 Quick Effect Super Knob" "[QuickEffectRack1_[Channel1]]" "super1"
Test-Range "Main Output Gain" "[Master]" "gain"
Test-Range "Main Balance" "[Master]" "balance"
Test-Range "Headphone Gain" "[Master]" "headGain"
Test-Range "Headphone Mix" "[Master]" "headMix"
Test-Range "Effect unit 1 Mix" "[EffectRack1_EffectUnit1]" "mix"
# The crossfader's tooltip is translated (Lithuanian here); find it via its class.
$xf = $win.FindAll([System.Windows.Automation.TreeScope]::Descendants, (New-Object System.Windows.Automation.PropertyCondition($AE::ClassNameProperty, "WSliderComposed"))) | Where-Object { -not $_.Current.Name.StartsWith("Deck") -and -not $_.Current.Name.StartsWith("Preview") } | Select-Object -First 1
if ($xf) { $script:xfName = $xf.Current.Name; Test-Range $xf.Current.Name "[Master]" "crossfader" } else { Report "crossfader" $false "not found" }
# 3-state orientation: each press moves left -> center -> right.
# The "right" icon must set the orientation to right (2).
$icon = Find "Deck 1 Crossfader Orientation right"
if ($icon) { $o0 = Get-Co $D1 "orientation"; Invoke-El $icon; $o1 = Get-Co $D1 "orientation"; [void](Bridge @{ cmd = "set"; group = $D1; key = "orientation"; value = $o0 }); Report "Deck 1 Crossfader Orientation right (icon)" ($o1 -eq 2) "orientation $o0 -> $o1" } else { Report "Deck 1 Crossfader Orientation right (icon)" $false "not found" }
$el = Find "Deck 1 Crossfader Orientation"
if ($el) {
    $before = Get-Co $D1 "orientation"; $vp = $el.GetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern)
    $t0 = $vp.Current.Value; Invoke-El $el; $after = Get-Co $D1 "orientation"; $t1 = $vp.Current.Value
    while ((Get-Co $D1 "orientation") -ne $before) { Invoke-El $el }
    Report "Deck 1 Crossfader Orientation" ($after -ne $before) "orientation $before ('$t0') -> $after ('$t1'), restored"
} else { Report "Deck 1 Crossfader Orientation" $false "not found" }

# Text read by the screen reader must match Mixxx's state.
# The test tone has no title tag; Mixxx then shows the file name.
$title = $win.FindAll([System.Windows.Automation.TreeScope]::Descendants, [System.Windows.Automation.Condition]::TrueCondition) | Where-Object { $_.Current.Name -like "Deck 1 Track Title:*" } | Select-Object -First 1
Report "Deck 1 Track Title label" ($title -and $title.Current.Name -match "Deck 1 Track Title: \S") "name: $(if ($title) { $title.Current.Name } else { 'missing' })"
$tempo = $win.FindAll([System.Windows.Automation.TreeScope]::Descendants, [System.Windows.Automation.Condition]::TrueCondition) | Where-Object { $_.Current.Name -like "Deck 1 Tempo:*" } | Select-Object -First 1
Report "Deck 1 Tempo label" ($tempo -and $tempo.Current.Name -like "*120*") "name: $(if ($tempo) { $tempo.Current.Name } else { 'missing' }), file_bpm=$(Get-Co $D1 'file_bpm')"

$results | Format-Table -AutoSize | Out-String -Width 220
"{0} passed, {1} failed" -f @($results | Where-Object Result -eq PASS).Count, @($results | Where-Object Result -eq FAIL).Count
$tcp.Close()
