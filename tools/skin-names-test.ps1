<#
.SYNOPSIS
  Lists the visible skin controls of the running Mixxx with the names a screen
  reader gets, and flags suspicious ones: no name, a name made from an object
  name (no spaces, CamelCase), or several controls sharing one name. Works
  with any skin, so it checks skins the other tests don't know.

.EXAMPLE
  tools\start-mixxx-with-plugin.ps1 -Skin Tango
  tools\skin-names-test.ps1
#>
param([string]$Token = "testtoken0123456789abcdef", [switch]$ShowAll)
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
[void](Bridge @{ cmd = "hello"; token = $Token })

# Interactive skin widgets; labels and containers are left out.
$interactive = "^W(PushButton|HotcueButton|EffectPushButton|KnobComposed|EffectParameterKnobComposed|EffectKnobComposed|SliderComposed|EffectSelector|EffectChainPresetSelector|BeatSpinBox|SearchLineEdit|TrackTableView|LibrarySidebar|Overview|ColorPicker)"
# Only what Tab reaches; tooltip-less decoration (indicators, underlays) isn't.
$widgets = @((Bridge @{ cmd = "findwidgets"; name = "" }).widgets | Where-Object { $_.mainWindow -and $_.visible -and $_.navigable -and $_.class -match $interactive })
$problems = @()
foreach ($w in $widgets) {
    $why = @()
    if (-not $w.name.Trim()) { $why += "no name" }
    # Case-sensitive: "PlayIndicator", "GuiToggleButton" (no spaces, CamelCase).
    elseif ($w.name -cmatch "(^|\s)[A-Z][a-z]+[A-Z][A-Za-z]*$") { $why += "object name?" }
    if ($why) { $problems += [pscustomobject]@{ Class = $w.class; Name = $w.name; Problem = $why -join ", " } }
}
$duplicates = $widgets | Group-Object name | Where-Object { $_.Count -gt 1 -and $_.Name.Trim() }
foreach ($d in $duplicates) { $problems += [pscustomobject]@{ Class = ($d.Group | Select-Object -First 1).class; Name = $d.Name; Problem = "shared by $($d.Count) controls" } }

if ($ShowAll) { $widgets | Sort-Object name | ForEach-Object { "   {0,-30} {1}" -f $_.class, $_.name } }
$problems | Sort-Object Problem, Name | Format-Table -AutoSize | Out-String -Width 220
"{0} visible controls, {1} flagged" -f $widgets.Count, $problems.Count
$tcp.Close()
