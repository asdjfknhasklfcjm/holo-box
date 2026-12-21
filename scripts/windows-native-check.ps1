# Exercise only the clean installation on the disposable runner. Avoid
# relying on a developer endpoint being enabled in the packaged WebView2.
param([long]$AppWindow, [string]$Phase)
$ErrorActionPreference = 'Stop'
if ($env:GITHUB_ACTIONS -ne 'true' -or $env:RUNNER_OS -ne 'Windows' -or !$env:RUNNER_TEMP) {
    throw 'The desktop UI verification only runs in Windows CI.'
}
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes, System.Drawing, System.Windows.Forms
Add-Type @'
using System;
using System.Runtime.InteropServices;
public static class HoloWindow {
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
  [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr hwnd, IntPtr hdc, uint flags);
  [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr hwnd, int command);
  [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
}
'@
$null = [HoloWindow]::SetProcessDPIAware()
$handle = [IntPtr]$AppWindow
$null = [HoloWindow]::ShowWindow($handle, 3)
$null = [HoloWindow]::SetForegroundWindow($handle)
$root = [System.Windows.Automation.AutomationElement]::FromHandle($handle)
if ($root.Current.Name -notlike '*Holo Box*') { throw 'Unexpected window' }
$script:scope = [System.Windows.Automation.TreeScope]::Descendants
$script:names = [System.Windows.Automation.AutomationElement]::NameProperty
function Save-TestWindow([string]$name) {
    $rect = $root.Current.BoundingRectangle
    $img = New-Object System.Drawing.Bitmap ([int]$rect.Width), ([int]$rect.Height)
    $g = [System.Drawing.Graphics]::FromImage($img)
    try {
        $dc = $g.GetHdc()
        try { $null = [HoloWindow]::PrintWindow($handle, $dc, 2) }
        finally { $g.ReleaseHdc($dc) }
        $img.Save((Join-Path $pwd "output/native/Windows-$name.png"),[System.Drawing.Imaging.ImageFormat]::Png)
    } finally { $g.Dispose(); $img.Dispose() }
}
function Get-TestControl([string]$name) {
    $condition = New-Object System.Windows.Automation.PropertyCondition($script:names, $name)
    for ($i=0; $i -lt 18; $i++) {
        $item = $root.FindFirst($script:scope, $condition)
        if ($null -ne $item) { return $item }
        Start-Sleep -Milliseconds 600
    }
    Save-TestWindow "missing-$Phase"
    $root.FindAll($script:scope,[System.Windows.Automation.Condition]::TrueCondition) |
        Group-Object -Property { $_.Current.ControlType.ProgrammaticName } |
        ForEach-Object { Write-Host $_.Name $_.Count }
    throw "Control not found: $name"
}
function Press-TestControl($item) {
    $pattern=$null
    if ($item.TryGetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern, [ref]$pattern)) {
        $pattern.Invoke()
    } else {
        $item.SetFocus()
        if ([HoloWindow]::GetForegroundWindow() -ne $handle) { throw 'Test window lost focus' }
        [System.Windows.Forms.SendKeys]::SendWait('{ENTER}')
    }
    Start-Sleep -Milliseconds 800
}
function Select-Language([string]$key,[string]$expected) {
    # Focus once. Successive arrow keys must stay in the same control
    # across the asynchronous locale save and the subsequent re-render.
    $combobox = New-Object System.Windows.Automation.PropertyCondition([System.Windows.Automation.AutomationElement]::ControlTypeProperty, [System.Windows.Automation.ControlType]::ComboBox)
    $item = $root.FindFirst($script:scope,$combobox)
    if (!$item -or !$item.Current.IsEnabled) { throw "Language selector unavailable" }
    if ($key -eq '{HOME}') { $item.SetFocus() }
    if ([HoloWindow]::GetForegroundWindow() -ne $handle) { throw 'Test window lost focus' }
    [System.Windows.Forms.SendKeys]::SendWait($key)
    Start-Sleep -Milliseconds 950
    $null = Get-TestControl $expected
    Write-Output "Setting confirmed: $expected"
}
if ($Phase -eq 'recovery') {
    $null = Get-TestControl 'Collector configuration unavailable'
    $null = Get-TestControl 'Try again'
    Save-TestWindow $Phase
} elseif ($Phase -eq 'language') {
    $button = Get-TestControl 'Explore all activities'
    Save-TestWindow 'first-run'
    Press-TestControl $button
    Press-TestControl (Get-TestControl 'Settings')
    $null = Get-TestControl 'Language'
    Select-Language '{HOME}' (-join ([char]0x8bbe,[char]0x7f6e))
    Save-TestWindow 'zh-CN'
    Select-Language '{DOWN}' (-join ([char]0x8a2d,[char]0x5b9a))
    Save-TestWindow 'zh-TW'
    Select-Language '{DOWN}' 'Settings'
    Save-TestWindow 'en'
    Select-Language '{DOWN}' (-join ([char]0x8a2d,[char]0x5b9a))
    Save-TestWindow $Phase
} elseif ($Phase -eq 'restart') {
    $jp = -join ([char]0x8a2d,[char]0x5b9a)
    $null = Get-TestControl $jp
    $null = Get-TestControl (-join ([char]0x6d3b,[char]0x52d5,[char]0x4e00,[char]0x89a7))
    Save-TestWindow $Phase
} else { throw 'Unknown phase' }
Write-Output "Verified installed Holo Box with UI Automation: $Phase"
