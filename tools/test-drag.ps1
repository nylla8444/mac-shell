# Checks rearranging the dock by dragging: moving, pinning and removing icons, giving up, and that clicks still work.
# It uses mouse messages sent only to our own window. With -Mouse it also drags once with the real mouse, when nobody is using the PC.
param([string]$Shots = '', [switch]$Mouse)
$ErrorActionPreference = 'Stop'
$exe = "$PSScriptRoot\..\target\release\mac-shell.exe"
if (Get-Process mac-shell -ErrorAction SilentlyContinue) { 'mac-shell is already running, quit it first'; exit 2 }
if (Get-Process charmap -ErrorAction SilentlyContinue) { 'Character Map is open, close it first'; exit 2 }
if ($Mouse -or $Shots) { . "$PSScriptRoot\guard.ps1" }
Add-Type -Namespace G -Name W -MemberDefinition @"
[DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr FindWindow(string c, string t);
[DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
[DllImport("user32.dll")] public static extern bool IsIconic(IntPtr h);
[DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint p);
[DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
[DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out R r);
[DllImport("user32.dll")] public static extern bool SetProcessDpiAwarenessContext(IntPtr c);
[DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
[DllImport("user32.dll")] public static extern bool GetCursorPos(out P p);
[DllImport("user32.dll")] public static extern void mouse_event(uint f, uint x, uint y, uint d, UIntPtr e);
[DllImport("user32.dll")] public static extern bool GetLastInputInfo(ref L l);
public struct R { public int L, T, Rr, B; } public struct P { public int X, Y; } public struct L { public uint cb, t; }
"@
[void][G.W]::SetProcessDpiAwarenessContext([IntPtr]::new(-4))
$script:bad = 0; $script:down = $false; $clock = [Diagnostics.Stopwatch]::StartNew(); $began = Get-Date
function Check($name, $ok, $more = '') { if (-not $ok) { $script:bad++ }; "{0}  {1} {2}" -f ($(if ($ok) { 'PASS' } else { 'FAIL' })), $name, $more }
function Win($n) { [G.W]::FindWindow('MacShellWindow', "mac-shell $n") }
function Desk { $p = [uint32]0; [void][G.W]::GetWindowThreadProcessId((Win main), [ref]$p); $p }
function Ghost { [G.W]::IsWindowVisible((Win 'lifted icon')) }
function Dock { $r = New-Object G.W+R; [void][G.W]::GetWindowRect((Win dock), [ref]$r); $r }
function Wait($what, $most = 2500) { $t = [Diagnostics.Stopwatch]::StartNew(); while (-not (& $what) -and $t.ElapsedMilliseconds -lt $most) { Start-Sleep -Milliseconds 20 }; $t.ElapsedMilliseconds }
# One line for every icon, from "mac-shell dock-list".
function Tiles {
    Remove-Item "$dir\dock.txt" -ErrorAction SilentlyContinue; [void][G.W]::PostMessage((Win main), 0x8002, [IntPtr]5, [IntPtr]0)
    [void](Wait { (Test-Path "$dir\dock.txt") -and (Get-Item "$dir\dock.txt").Length })
    foreach ($l in @(Get-Content "$dir\dock.txt" -ErrorAction SilentlyContinue)) {
        $f = $l -split ' \| '; [pscustomobject]@{ Name = $f[0]; Id = $f[1]; Pinned = $l -match 'pinned=true'; X = [int]($l -replace '.*\| x=(-?\d+).*', '$1'); To = $(if ($l -match 'lands at ([^|]+?) \|') { $Matches[1] }); Open = [int]($l -replace '.*windows=') } } }
function Shown { (@(Tiles | Where-Object Pinned).Name | Select-Object -Skip 1 | Select-Object -SkipLast 1) -join ' ' }
function Saved { @(Get-Content "$dir\pins.txt" | Where-Object { $_ -and $_ -notlike '#*' } | ForEach-Object { if ($_ -match 'charmap') { 'charmap' } else { [IO.Path]::GetFileNameWithoutExtension($_) } }) -join ' ' }
function Map-At { $i = 0; foreach ($t in Tiles) { if ($t.Id -match 'charmap') { return $i }; $i++ }; -1 }
# A mouse message to the dock for this place on the screen. 0x201 is down, 0x200 a move with the button down, 0x202 up.
function Send($m, $x, $y) { $r = Dock; [void][G.W]::PostMessage((Win dock), $m, [IntPtr]$(if ($m -eq 0x202) { 0 } else { 1 }), [IntPtr]((([int64](($y - $r.T) -band 0xffff)) -shl 16) -bor (($x - $r.L) -band 0xffff))) }
function Way($x1, $y1, $x2, $y2) { foreach ($i in 1..20) { $p = (1 - [math]::Cos([math]::PI * $i / 20)) / 2; , @([int]($x1 + ($x2 - $x1) * $p), [int]($y1 + ($y2 - $y1) * $p)) } }
# Takes the icon at $from to $to, and $up pixels above the dock. Let-Go releases it.
function Take($from, $to, $up = 0) {
    $script:hx = $to; $script:hy = (Dock).B - 45; Send 0x201 $from $script:hy; Start-Sleep -Milliseconds 60
    foreach ($p in Way $from $script:hy $to ($script:hy - $up)) { Send 0x200 $p[0] $p[1]; Start-Sleep -Milliseconds 8 }
    $script:hy -= $up; Start-Sleep -Milliseconds 250 }
# Windows only says that the mouse has left when the real one does. Without that the dock would stay magnified.
function Leave { [void][G.W]::PostMessage((Win dock), 0x2A3, [IntPtr]0, [IntPtr]0); Start-Sleep -Milliseconds 350 }
function Let-Go { Send 0x202 $script:hx $script:hy; [void](Wait { -not (Ghost) } 1500); Leave }
function Idle { $l = New-Object G.W+L; $l.cb = 8; [void][G.W]::GetLastInputInfo([ref]$l); [Environment]::TickCount - $l.t }
function Shot($name) { if ($Shots) { Assert-Covered 300 800 1320 400 $cover; & "$PSScriptRoot\shot.ps1" -X 300 -Y 800 -W 1320 -H 400 -Out "$Shots\drag-$name.png" } }

$start = New-Object G.W+P; [void][G.W]::GetCursorPos([ref]$start); $map = $null; $cover = $null; $cfg0 = $env:MAC_SHELL_CONFIG
$dir = Join-Path ([IO.Path]::GetTempPath()) "mac-shell-drag-$(Get-Date -Format yyyyMMddHHmmss)"
New-Item -ItemType Directory $dir | Out-Null; $env:MAC_SHELL_CONFIG = $dir
(Get-Content "$PSScriptRoot\..\config.default.toml" -Raw).Replace('hide_windows_taskbar = true', 'hide_windows_taskbar = false') | Set-Content "$dir\config.toml"
$names = 'winver', 'msinfo32', 'dxdiag', 'mstsc'
Set-Content "$dir\pins.txt" (($names | ForEach-Object { "C:\Windows\System32\$_.exe" }) + 'NotInstalled!App')  # the last one cannot be shown but must stay in the list
try {
    Start-Process $exe; $map = Start-Process "$env:WINDIR\System32\charmap.exe" -WindowStyle Minimized -PassThru
    [void](Wait { (Win main) -ne 0 } 5000); [void](Wait { (Shown) -eq 'winver msinfo32 dxdiag mstsc' -and @(Tiles | Where-Object { -not $_.Pinned -and $_.Id -match 'charmap' }).Count } 7000); Start-Sleep 1
    if ($start.Y -ge (Dock).T) { throw 'the mouse is on the dock, move it away and start again' }
    if ($Shots) { $cover = Start-Cover "$PSScriptRoot\..\assets\dunes-dark.png" 60 }
    $first = Desk; $t = @(Tiles); $x = $t.X; $step = $x[1] - $x[0]; $n = $t.Count
    Check 'the dock starts with the saved order' ((Shown) -eq 'winver msinfo32 dxdiag mstsc') "$n icons, $step pixels apart"

    Take $x[1] $x[3]; $h = Tiles; Check 'a dragged icon is lifted and shows where it lands' ((Ghost) -and $h[1].To -eq 'Pin(2)') $h[1].To; Shot gap
    Check 'nothing is saved before it is let go' ((Saved) -eq 'winver msinfo32 dxdiag mstsc NotInstalled!App')
    $p = Get-Process -Id (Desk); $a = $p.TotalProcessorTime; Start-Sleep -Milliseconds 1000; $p.Refresh(); $ms = ($p.TotalProcessorTime - $a).TotalMilliseconds; Check 'holding it still costs nothing' ($ms -le 32) "$ms ms of processor time in one second"
    $all = 'msinfo32 dxdiag winver mstsc NotInstalled!App'; Let-Go; Check 'letting go saves the new order' ((Saved) -eq $all -and (Shown) -eq 'msinfo32 dxdiag winver mstsc') (Saved)
    $x2 = @(Tiles).X; Check 'every place is filled again' (-not (Ghost) -and -not (Compare-Object $x $x2)) "$x2"

    Take $x[2] ($x[2] + $step * 2); [void][G.W]::PostMessage((Win dock), 0x312, [IntPtr]1, [IntPtr]0); [void](Wait { -not (Ghost) }); Send 0x202 $script:hx $script:hy; Leave
    Check 'Escape puts it back' (-not (Ghost) -and (Saved) -eq $all -and (Shown) -eq 'msinfo32 dxdiag winver mstsc')
    Take $x[4] $x[1]; [void][G.W]::PostMessage((Win dock), 0x215, [IntPtr]0, [IntPtr]0); [void](Wait { -not (Ghost) }); Send 0x202 $script:hx $script:hy; Leave
    Check 'so does losing the mouse' (-not (Ghost) -and (Saved) -eq $all -and (Shown) -eq 'msinfo32 dxdiag winver mstsc')
    Take $x[0] $x[2]; $g = Ghost; Let-Go; Take $x[$n - 1] $x[1]; $g = $g -or (Ghost); Let-Go
    Check 'Apps and the Recycle Bin stay where they are' (-not $g -and (Saved) -eq $all -and @(Tiles)[0].Name -eq 'Apps' -and @(Tiles)[-1].Name -eq 'Recycle Bin')
    Take $x[2] ($x[0] - 200); Let-Go; Check 'nothing goes in front of Apps' ((Saved) -eq 'dxdiag msinfo32 winver mstsc NotInstalled!App' -and @(Tiles)[0].Name -eq 'Apps') (Saved)

    $i = Map-At; $map.Refresh(); $w = $map.MainWindowHandle
    $y = (Dock).B - 45; Send 0x201 $x[$i] $y; Send 0x200 ($x[$i] + 3) ($y + 2); Send 0x202 ($x[$i] + 3) ($y + 2); [void](Wait { -not [G.W]::IsIconic($w) } 1500)
    Check 'a click with a tremble of 3 pixels is still a click' (-not [G.W]::IsIconic($w) -and -not (Ghost)); Leave
    Take $x[$i] $x[2]; Let-Go; $c = Tiles | Where-Object { $_.Id -match 'charmap' }
    Check 'an open app dragged into the pinned part is pinned there' ((Saved) -eq 'dxdiag charmap msinfo32 winver mstsc NotInstalled!App' -and $c.Pinned -and $c.Open -eq 1) (Saved)
    $x = @(Tiles).X; Take $x[2] $x[2] ($step * 4); $h = @(Tiles)[2]; Check 'high above the dock it says that it will be removed' ($h.To -eq 'Gone' -and (Ghost)) $h.To; Shot remove
    Let-Go; $c = Tiles | Where-Object { $_.Id -match 'charmap' }; Check 'then it is no longer pinned, but still shown while it is open' ((Saved) -eq 'dxdiag msinfo32 winver mstsc NotInstalled!App' -and $c -and -not $c.Pinned) (Saved)
    $x = @(Tiles).X; Take $x[4] $x[4] ($step * 4); Let-Go; Check 'an icon that is not open disappears' ((Saved) -eq 'dxdiag msinfo32 winver NotInstalled!App' -and (Shown) -eq 'dxdiag msinfo32 winver') (Saved); Shot after

    $x = @(Tiles).X; Take $x[(Map-At)] $x[2]; $g = Ghost; $map.Kill(); [void](Wait { -not (Ghost) }); Send 0x202 $script:hx $script:hy; Leave
    Check 'an app may close while its icon is dragged' ($g -and -not (Ghost) -and (Saved) -eq 'dxdiag msinfo32 winver NotInstalled!App' -and (Map-At) -lt 0) (Saved)

    if ($Mouse) {
        $x = @(Tiles).X; $y = (Dock).B - 45; foreach ($k in 1..20) { if ((Idle) -gt 4000) { break }; Start-Sleep -Milliseconds 300 }
        if ((Idle) -gt 4000) {
            [void][G.W]::SetCursorPos($x[1], $y); Start-Sleep -Milliseconds 400; Assert-Ours; [G.W]::mouse_event(2, 0, 0, 0, [UIntPtr]::Zero); $script:down = $true; Start-Sleep -Milliseconds 80
            foreach ($p in Way $x[1] $y $x[3] $y) { [void][G.W]::SetCursorPos($p[0], $p[1]); Start-Sleep -Milliseconds 10 }
            Start-Sleep -Milliseconds 300; $g = Ghost; Assert-Ours; [G.W]::mouse_event(4, 0, 0, 0, [UIntPtr]::Zero); $script:down = $false; [void](Wait { -not (Ghost) }); Start-Sleep -Milliseconds 200
            Check 'the real mouse can do it too' ($g -and (Shown) -eq 'msinfo32 winver dxdiag' -and (Saved) -match 'NotInstalled') (Saved)
            [void][G.W]::SetCursorPos($start.X, $start.Y); Start-Sleep -Milliseconds 500
        } else { 'SKIP  real mouse: the PC is in use' }
    }

    & $exe dock-hiding; [void](Wait { -not [G.W]::IsWindowVisible((Win dock)) }); & $exe dock-edge 1; [void](Wait { [G.W]::IsWindowVisible((Win dock)) }); Start-Sleep -Milliseconds 500
    $x = @(Tiles).X; Take $x[1] $x[1] ($step * 4); & $exe dock-edge 0; Start-Sleep -Milliseconds 1200; Check 'a hiding dock stays while an icon is dragged' ([G.W]::IsWindowVisible((Win dock)) -and (Ghost))
    [void][G.W]::PostMessage((Win dock), 0x312, [IntPtr]1, [IntPtr]0); $ms = Wait { -not [G.W]::IsWindowVisible((Win dock)) }; $s = [G.W]::IsWindowVisible((Win dock)); $g = Ghost; $m = New-Object G.W+P; [void][G.W]::GetCursorPos([ref]$m); Check 'and leaves afterwards' (-not $s -and -not $g) "after $ms ms (dock $s, icon $g, mouse at $($m.X),$($m.Y))"
    Check 'no crash happened' ($first -and (Desk) -eq $first) "process $first"

    $want = Shown; $list = Saved; & $exe restart; Start-Sleep 1; [void](Wait { (Desk) -ne $first -and (Shown) -eq $want } 6000)
    Check 'the order survives a restart' ((Desk) -ne $first -and (Shown) -eq $want -and (Saved) -eq $list) $want
} catch { $script:bad++; "FAIL  stopped: $_" } finally {
    # Every step stands on its own, so one that fails does not keep the others from cleaning up.
    try { [void][G.W]::PostMessage((Win dock), 0x312, [IntPtr]1, [IntPtr]0) } catch { "could not end the drag: $_" }
    # A button that is still down comes up only above our own window, where the ended drag ignores it.
    foreach ($k in 1..30) {
        if (-not $script:down) { break }
        try { $r = Dock; [void][G.W]::SetCursorPos(($r.L + $r.Rr) / 2, $r.B - 45); Start-Sleep -Milliseconds 100; Assert-Ours; [G.W]::mouse_event(4, 0, 0, 0, [UIntPtr]::Zero); $script:down = $false } catch { }
    }
    if ($script:down) { $script:bad++; 'FAIL  the left mouse button is still held by this test: press it once' }
    try { if ($Mouse) { [void][G.W]::SetCursorPos($start.X, $start.Y) } } catch { "could not put the mouse back: $_" }
    try { if ($map -and -not $map.HasExited) { $map.Kill() } } catch { "could not close Character Map: $_" }
    try { if ($cover) { Stop-Process $cover -ErrorAction SilentlyContinue } } catch { }
    try { & $exe quit; [void](Wait { -not (Get-Process mac-shell -ErrorAction SilentlyContinue) } 4000) } catch { "could not quit: $_" }
    try { Get-Process mac-shell -ErrorAction SilentlyContinue | Sort-Object StartTime | Stop-Process -Force; & $exe restore } catch { "could not stop it: $_" }
    try { $env:MAC_SHELL_CONFIG = $cfg0; Remove-Item $dir -Recurse -Force } catch { "could not delete $dir" }
}
$opened = @(Get-Process $names -ErrorAction SilentlyContinue | Where-Object StartTime -gt $began); Check 'no drag opened an app' (-not $opened) "$($opened.Name)"
Check 'no process left behind' (-not (Get-Process mac-shell -ErrorAction SilentlyContinue)) ("after {0:n0} seconds" -f $clock.Elapsed.TotalSeconds)
if ($script:bad) { "$script:bad check(s) failed"; exit 1 } else { 'all checks passed' }
