# Checks every control in Control Center and puts all settings back afterwards. Clicks and keys are messages to our own
# windows. With -Mouse the real mouse and keyboard are used, and the test stops as soon as another window is in the way.
# Run it in a normal terminal: programs from the Store only change a private copy of the dark mode setting.
# Wi-Fi is only switched when the internet does not go through it.
param([string]$Out = '', [switch]$Mouse)
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\guard.ps1"
$root = Split-Path $PSScriptRoot; $exe = "$root\target\release\mac-shell.exe"
if (Get-Process mac-shell -ErrorAction SilentlyContinue) { 'mac-shell is already running, quit it first'; exit 2 }
Add-Type -Namespace CC -Name W -MemberDefinition @"
[DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr FindWindow(string c, string t);
[DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
[DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
[DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
[DllImport("user32.dll")] public static extern bool SetProcessDpiAwarenessContext(IntPtr c);
[DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
[DllImport("user32.dll")] public static extern bool GetCursorPos(out P p);
[DllImport("user32.dll")] public static extern void mouse_event(uint f, int x, int y, int d, UIntPtr e);
[DllImport("user32.dll")] public static extern void keybd_event(byte k, byte s, uint f, UIntPtr e);
[DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
[DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out R r);
public struct P { public int X, Y; }
public struct R { public int L, T, R2, B; }
"@
# The volume, asked from Windows itself.
Add-Type @"
using System; using System.Runtime.InteropServices;
[ComImport, Guid("5CDF2C82-841E-4546-9722-0CF74078229A"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)] interface IVol { int a(); int b(); int c(); int d();
 int SetScalar(float v, IntPtr g); int e(); int GetScalar(out float v); int f(); int g(); int h(); int i(); int SetMute([MarshalAs(UnmanagedType.Bool)] bool m, IntPtr g); int GetMute([MarshalAs(UnmanagedType.Bool)] out bool m); }
[ComImport, Guid("D666063F-1587-4E43-81F1-B948E807363F"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)] interface IDev { int Activate(ref Guid i, int c, IntPtr p, [MarshalAs(UnmanagedType.IUnknown)] out object o); }
[ComImport, Guid("A95664D2-9614-4F35-A746-DE8DB63617E6"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)] interface IEnum { int a(); int GetDefault(int f, int r, out IDev d); }
[ComImport, Guid("BCDE0395-E52F-467C-8E3D-C4579291692E")] class Enumerator { }
public static class Vol {
 static IVol Get() { IDev d; ((IEnum)(object)new Enumerator()).GetDefault(0, 0, out d); object o; var g = typeof(IVol).GUID; d.Activate(ref g, 23, IntPtr.Zero, out o); return (IVol)o; }
 public static int Level { get { float v; Get().GetScalar(out v); return (int)Math.Round(v * 100); } }
 public static bool Muted { get { bool m; Get().GetMute(out m); return m; } }
 public static void Set(int p, bool m) { var v = Get(); v.SetScalar(p / 100f, IntPtr.Zero); v.SetMute(m, IntPtr.Zero); }
}
"@
[void][CC.W]::SetProcessDpiAwarenessContext([IntPtr]::new(-4))
$dir = Join-Path ([IO.Path]::GetTempPath()) "mac-shell-control-$(Get-Date -Format yyyyMMddHHmmss)"
New-Item -ItemType Directory $dir | Out-Null
(Get-Content "$root\config.default.toml" -Raw).Replace('hide_windows_taskbar = true', 'hide_windows_taskbar = false') | Set-Content "$dir\config.toml"
$env:MAC_SHELL_CONFIG = $dir
$key = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize'
$log = [Collections.Generic.List[string]]::new()
function Check($name, $ok, $more = '') { $log.Add(("{0}  {1} {2}" -f ($(if ($ok) { 'PASS' } else { 'FAIL' })), $name, $more)); $log[-1] }
function List { Remove-Item "$dir\control.txt" -ErrorAction SilentlyContinue; & $exe control-list; for ($i = 0; $i -lt 30 -and -not (Test-Path "$dir\control.txt"); $i++) { Start-Sleep -Milliseconds 50 }; Start-Sleep -Milliseconds 50; @(Get-Content "$dir\control.txt") }
function Fact($n) { if ((List)[0] -match "$n=(Some\(\{?\(?)?([^)\s,]+)") { $Matches[2] } }
function Radio($n) { if ((List)[0] -match "$n`: (Some\((true|false)\)|None)") { $Matches[2] } }
function Spot($part, $fx = 0.5, $fy = 0.5) { $r = ((List) -match "^$part ")[0].Split(' '); , @([int]([int]$r[1] + ([int]$r[3] - [int]$r[1]) * $fx), [int]([int]$r[2] + ([int]$r[4] - [int]$r[2]) * $fy)) }
function Win($n) { [CC.W]::FindWindow('MacShellWindow', "mac-shell $n") }
# A message to our own window, at a place on the screen.
function Send($m, $w = 0) {
    $h = if ($script:spot[1] -lt 34) { Win 'bar' } else { Win 'control' }
    $r = New-Object CC.W+R; [void][CC.W]::GetWindowRect($h, [ref]$r)
    [void][CC.W]::PostMessage($h, $m, [IntPtr]$w, [IntPtr]((($script:spot[1] - $r.T) -shl 16) -bor (($script:spot[0] - $r.L) -band 0xffff)))
}
$spot = @(0, 0)
function Move-To($p) { $script:spot = $p; if ($Mouse) { [void][CC.W]::SetCursorPos($p[0], $p[1]) } else { Send 0x200 }; Start-Sleep -Milliseconds 60 }
function Down { if ($Mouse) { Assert-Ours; [CC.W]::mouse_event(2, 0, 0, 0, [UIntPtr]::Zero) } else { Send 0x201 }; Start-Sleep -Milliseconds 60 }
function Up { if ($Mouse) { [CC.W]::mouse_event(4, 0, 0, 0, [UIntPtr]::Zero) } else { Send 0x202 }; Start-Sleep -Milliseconds 60 }
function Wheel { if ($Mouse) { Assert-Ours; [CC.W]::mouse_event(0x800, 0, 0, 120, [UIntPtr]::Zero) } else { [void][CC.W]::PostMessage((Win 'control'), 0x20A, [IntPtr](120 -shl 16), [IntPtr](($script:spot[1] -shl 16) -bor $script:spot[0])) }; Start-Sleep -Milliseconds 200 }
function Click($p) { Move-To $p; Down; Up; Start-Sleep -Milliseconds 150 }
function Key($k) {
    if ($Mouse) { Assert-OurKeys; [CC.W]::keybd_event($k, 0, 0, [UIntPtr]::Zero); [CC.W]::keybd_event($k, 0, 2, [UIntPtr]::Zero) }
    else { [void][CC.W]::PostMessage((Win 'control'), 0x100, [IntPtr]$k, [IntPtr]0) }
    Start-Sleep -Milliseconds 120
}
function Screen { (Get-CimInstance -Namespace root/wmi WmiMonitorBrightness).CurrentBrightness }
function Theme { $t = Get-ItemProperty $key; "$($t.AppsUseLightTheme)$($t.SystemUsesLightTheme)" }
function Seen { [CC.W]::IsWindowVisible($panel) }
function Wait-Radio($n, $want) { for ($i = 0; $i -lt 24; $i++) { if ((Radio $n) -eq $want -and (Fact 'waiting') -eq 'false') { return $true }; Start-Sleep -Milliseconds 250 }; $false }
$front = [CC.W]::GetForegroundWindow(); $place = New-Object CC.W+P; [void][CC.W]::GetCursorPos([ref]$place)
$was = $null
try {
    Start-Process $exe; Start-Sleep 3
    $was = @{ theme = Theme; screen = Screen; sound = [Vol]::Level; muted = [Vol]::Muted }
    Click (Spot 'Icon'); Start-Sleep -Milliseconds 500; $panel = [CC.W]::FindWindow('MacShellWindow', 'mac-shell control')
    Check 'a click on the icon opens it, with the keyboard' ((Seen) -and [CC.W]::GetForegroundWindow() -eq $panel)
    for ($i = 0; $i -lt 24 -and (Fact 'waiting') -ne 'false'; $i++) { Start-Sleep -Milliseconds 200 }; $was.wifi = Radio 'wifi'; $was.bluetooth = Radio 'bluetooth'
    Check 'shows the real state' ((Fact 'screen') -eq $was.screen -and (Fact 'sound') -eq $was.sound -and $was.wifi -and $was.bluetooth) (List)[0]
    # sliders, dragged with the button held down
    Move-To (Spot 'Display' 0.5 0.68); Down; Move-To (Spot 'Display' 0.7 0.68); Up; $v = [int](Fact 'screen'); Start-Sleep -Milliseconds 300
    Check 'dragging changes the brightness' ($v -gt 60 -and $v -lt 90 -and [Math]::Abs((Screen) - $v) -le 1) "panel $v%, Windows says $(Screen)%"
    Move-To (Spot 'Sound' 0.5 0.68); Down; Move-To (Spot 'Sound' 0.35 0.68); Move-To (Spot 'Sound' 0.35 3); $v = [int](Fact 'sound'); Up
    Check 'dragging changes the volume, also outside the slider' ($v -gt 15 -and $v -lt 40 -and [Vol]::Level -eq $v) "panel $v%, Windows says $([Vol]::Level)%"
    Move-To (Spot 'Sound' 0.5 0.68); Wheel; Check 'the wheel changes it too' ([int](Fact 'sound') -eq $v + 4) "$(Fact 'sound')%"
    Click (Spot 'Dark' 0.5 0.35); Start-Sleep -Milliseconds 900; $t = Theme; Check 'dark mode switches Windows and its apps' ($t -ne $was.theme) "$($was.theme) to $t"
    Check 'the panel follows and stays open' ((Seen) -and (Fact 'dark') -eq $(if ($t -eq '11') { 'false' } else { 'true' }))
    Click (Spot 'Dark' 0.5 0.35); Start-Sleep -Milliseconds 600; Check 'and back' ((Theme) -eq $was.theme) (Theme)
    $other = if ($was.bluetooth -eq 'true') { 'false' } else { 'true' }
    Click (Spot 'Bluetooth'); Check 'Bluetooth switches' (Wait-Radio 'bluetooth' $other) "$($was.bluetooth) to $(Radio 'bluetooth')"
    Click (Spot 'Bluetooth'); Check 'and back' (Wait-Radio 'bluetooth' $was.bluetooth)
    $viaWifi = Get-NetRoute -DestinationPrefix 0.0.0.0/0 -ErrorAction SilentlyContinue | Get-NetAdapter -ErrorAction SilentlyContinue | Where-Object { $_.PhysicalMediaType -match '802.11' -and $_.Status -eq 'Up' }
    if ($viaWifi) { 'SKIP  Wi-Fi: the internet goes through it' } else {
        $other = if ($was.wifi -eq 'true') { 'false' } else { 'true' }
        Click (Spot 'Wifi'); Check 'Wi-Fi switches' (Wait-Radio 'wifi' $other) "$($was.wifi) to $(Radio 'wifi')"
        Click (Spot 'Wifi'); Check 'and back' (Wait-Radio 'wifi' $was.wifi)
    }
    Key 0x09; Key 0x09; Check 'Tab moves through the controls' ((Fact 'focus') -match 'WifiMore')
    foreach ($i in 1..4) { Key 0x28 }; $a = [int](Fact 'screen'); Key 0x25; Check 'arrow keys move a slider' ((Fact 'focus') -match 'Display' -and [int](Fact 'screen') -eq $a - 5) "$a% to $(Fact 'screen')%"
    Key 0x1B; Check 'Esc closes it' (-not (Seen))
    $i = Spot 'Icon'; Click $i; Start-Sleep -Milliseconds 300; $o = Seen; Click $i; Start-Sleep -Milliseconds 300; Check 'a second click on the icon closes it' ($o -and -not (Seen))
    Click $i; Start-Sleep -Milliseconds 300; $o = Seen; Click @(30, 15); Start-Sleep -Milliseconds 300; Check 'clicking a menu title swaps it for the menu' ($o -and -not (Seen) -and [CC.W]::IsWindowVisible([CC.W]::FindWindow('MacShellWindow', 'mac-shell menu')))
    if (-not $Mouse) { [void][CC.W]::PostMessage((Win 'menu'), 0x100, [IntPtr]0x1B, [IntPtr]0) } else { Key 0x1B }
    Click $i; Start-Sleep -Milliseconds 300; $o = Seen; & $exe search; Start-Sleep -Milliseconds 500; Check 'it closes when something else comes to the front' ($o -and -not (Seen)); & $exe search
} catch { Check "stopped: $_" $false } finally {
    function Safely($what) { try { & $what } catch { "could not undo: $_" } }
    if ($Mouse) { [CC.W]::mouse_event(4, 0, 0, 0, [UIntPtr]::Zero) }
    if ($was) {
        Safely { if ((Theme) -ne $was.theme) { if (-not (Seen)) { & $exe control; Start-Sleep -Milliseconds 500 }; $Mouse = $false; Click (Spot 'Dark' 0.5 0.35); Start-Sleep -Milliseconds 600 } }
        Safely { $m = Get-CimInstance -Namespace root/wmi WmiMonitorBrightnessMethods; [void](Invoke-CimMethod -InputObject $m -MethodName WmiSetBrightness -Arguments @{ Timeout = [uint32]0; Brightness = [byte]$was.screen }) }
        Safely { [Vol]::Set($was.sound, $was.muted) }
        Safely {
            if (-not (Seen)) { & $exe control; Start-Sleep -Milliseconds 600 }
            foreach ($r in 'Wifi', 'Bluetooth') { $n = $r.ToLower(); if ($was[$n] -and (Radio $n) -ne $was[$n]) { $Mouse = $false; Click (Spot $r); [void](Wait-Radio $n $was[$n]) } }
            for ($i = 0; $i -lt 24 -and (Fact 'waiting') -ne 'false'; $i++) { Start-Sleep -Milliseconds 200 }
            Check 'everything is back as it was' ((Theme) -eq $was.theme -and (Screen) -eq $was.screen -and [Vol]::Level -eq $was.sound -and [Vol]::Muted -eq $was.muted -and (Radio 'wifi') -eq $was.wifi -and (Radio 'bluetooth') -eq $was.bluetooth) (List)[0]
        }
    }
    & $exe quit; Safely { [void][CC.W]::SetCursorPos($place.X, $place.Y); [void][CC.W]::SetForegroundWindow($front) }
    Start-Sleep 1; Check 'no process left behind' (-not (Get-Process mac-shell -ErrorAction SilentlyContinue))
    if ($Out) { $log | Set-Content $Out }
}
