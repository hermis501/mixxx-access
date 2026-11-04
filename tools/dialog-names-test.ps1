<#
.SYNOPSIS
  Opens Mixxx dialogs from the menu bar through UIA and lists every focusable
  control a screen reader would announce without a name, using the bridge's
  "auditnames" hook (all pages, also those not shown yet). Nothing is
  changed: the dialogs are closed with Cancel/Escape.

.EXAMPLE
  tools\start-mixxx-with-plugin.ps1
  tools\dialog-names-test.ps1
#>
param([string]$Token = "testtoken0123456789abcdef", [switch]$ShowAll)
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
$AE = [System.Windows.Automation.AutomationElement]
$Scope = [System.Windows.Automation.TreeScope]
$CT = [System.Windows.Automation.ControlType]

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

$mixxx = Get-Process mixxx
function Windows { $AE::RootElement.FindAll($Scope::Children, (New-Object System.Windows.Automation.PropertyCondition($AE::ProcessIdProperty, $mixxx.Id))) }
foreach ($w in Windows) {
    if ($w.Current.ClassName -eq "QMessageBox") {
        $b = $w.FindFirst($Scope::Descendants, (New-Object System.Windows.Automation.PropertyCondition($AE::NameProperty, "Always show")))
        if ($b) { $b.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke(); Start-Sleep 1 }
    }
}
$main = Windows | Where-Object { $_.Current.Name -like "Mixxx*" } | Select-Object -First 1

function Open-FromMenu($menu, $item) {
    $menuItems = $main.FindAll($Scope::Descendants, (New-Object System.Windows.Automation.PropertyCondition($AE::ControlTypeProperty, $CT::MenuItem)))
    $m = $menuItems | Where-Object { $_.Current.Name -eq $menu } | Select-Object -First 1
    if (-not $m) { return $false }
    $m.GetCurrentPattern([System.Windows.Automation.ExpandCollapsePattern]::Pattern).Expand()
    Start-Sleep -Milliseconds 700
    $i = $AE::RootElement.FindAll($Scope::Descendants, (New-Object System.Windows.Automation.PropertyCondition($AE::ControlTypeProperty, $CT::MenuItem))) |
        Where-Object { $_.Current.Name -eq $item } | Select-Object -First 1
    if (-not $i) { return $false }
    $i.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke()
    Start-Sleep 2
    return $true
}

function Close-Dialog($title) {
    $d = Windows | Where-Object { $_.Current.Name -eq $title } | Select-Object -First 1
    if (-not $d) { return }
    $cancel = $d.FindAll($Scope::Descendants, (New-Object System.Windows.Automation.PropertyCondition($AE::ControlTypeProperty, $CT::Button))) |
        Where-Object { $_.Current.Name -match "^(Cancel|Close|Atšaukti|Užverti)$" } | Select-Object -First 1
    if ($cancel) { $cancel.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke() }
    else { $d.GetCurrentPattern([System.Windows.Automation.WindowPattern]::Pattern).Close() }
    Start-Sleep 1
}

$total = 0; $unnamedTotal = 0
foreach ($dialog in @(@{ Menu = "Options"; Item = "Preferences"; Title = "Preferences" }, @{ Menu = "Help"; Item = "About"; Title = "About Mixxx" })) {
    if (-not (Open-FromMenu $dialog.Menu $dialog.Item)) { "could not open $($dialog.Menu) > $($dialog.Item)"; continue }
    $widgets = @((Bridge @{ cmd = "auditnames"; window = $dialog.Title }).widgets)
    $unnamed = @($widgets | Where-Object { -not $_.name.Trim() })
    $total += $widgets.Count; $unnamedTotal += $unnamed.Count
    "== $($dialog.Title): $($widgets.Count) controls, $($unnamed.Count) unnamed"
    $list = if ($ShowAll) { $widgets } else { $unnamed }
    $list | ForEach-Object { "   {0,-22} {1,-34} {2,-34} [{3}]" -f $_.class, $_.object, ("'" + $_.name + "'"), $_.path }
    Close-Dialog $dialog.Title
}
"{0} controls, {1} unnamed" -f $total, $unnamedTotal
$tcp.Close()
