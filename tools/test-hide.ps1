# Checks the hiding dock: sliding away, coming back at the bottom edge, menus, screen space and the setting itself.
# With -Mouse it also moves the real mouse to the bottom edge for a second, but only when nobody is using the PC.
param([string]$Shots = '', [switch]$Mouse)
$ErrorActionPreference = 'Stop'
$exe = "$PSScriptRoot\..\target\release\mac-shell.exe"
if (Get-Process mac-shell -ErrorAction SilentlyContinue) { 'mac-shell is already running, quit it first'; exit 2 }
Add-Type -Namespace H -Name W -MemberDefinition @"
[DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr FindWindow(string c, string t);
[DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
[DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint p);
[DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
[DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out R r);
[DllImport("user32.dll")] public static extern bool SystemParametersInfo(uint a, uint b, out R r, uint d);
[DllImport("user32.dll")] public static extern bool SetProcessDpiAwarenessContext(IntPtr c);
[DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
[DllImport("user32.dll")] public static extern bool GetCursorPos(out P p);
[DllImport("user32.dll")] public static extern bool GetLastInputInfo(ref L l);
public struct R { public int Left, T, Rr, B; } public struct P { public int X, Y; } public struct L { public uint cb, t; }
"@
[void][H.W]::SetProcessDpiAwarenessContext([IntPtr]::new(-4))
$dir = Join-Path ([IO.Path]::GetTempPath()) "mac-shell-hide-$(Get-Date -Format yyyyMMddHHmmss)"
New-Item -ItemType Directory $dir | Out-Null; $env:MAC_SHELL_CONFIG = $dir
$script:bad = 0
function Check($name, $ok, $more = '') { if (-not $ok) { $script:bad++ }; "{0}  {1} {2}" -f ($(if ($ok) { 'PASS' } else { 'FAIL' })), $name, $more }
function Win($n) { [H.W]::FindWindow('MacShellWindow', "mac-shell $n") }
function Desk { $p = [uint32]0; [void][H.W]::GetWindowThreadProcessId((Win main), [ref]$p); $p }
function Shown { [H.W]::IsWindowVisible((Win dock)) }
function Bottom { $r = New-Object H.W+R; [void][H.W]::SystemParametersInfo(0x30, 0, [ref]$r, 0); $r.B }
function Wait($what, $want, $most = 2500) { $t = [Diagnostics.Stopwatch]::StartNew(); while ((& $what) -ne $want -and $t.ElapsedMilliseconds -lt $most) { Start-Sleep -Milliseconds 15 }; $t.ElapsedMilliseconds }
function Hiding { (Get-Content "$dir\config.toml" | Where-Object { $_ -match '^autohide ' }) -replace '\s*#.*' }
try {
    Start-Process $exe; Start-Sleep 4; $first = Desk
    $full = Bottom; Check 'normally the dock stays and keeps its space' ((Shown) -and -not [H.W]::IsWindowVisible((Win edge))) "windows end at $full"
    & $exe dock-hiding; Start-Sleep -Milliseconds 300; Check 'the menu switch is saved in the settings file' ((Hiding) -eq 'autohide = true') (Hiding)
    $ms = Wait { Shown } $false; Check 'the dock slides away by itself' (-not (Shown)) "after $($ms + 300) ms"
    Start-Sleep -Milliseconds 500; $r = New-Object H.W+R; [void][H.W]::GetWindowRect((Win edge), [ref]$r)
    Check 'windows may use the whole height' ((Bottom) -gt $full) "now $(Bottom)"
    Check 'one row at the bottom edge waits for the mouse' ([H.W]::IsWindowVisible((Win edge)) -and $r.B - $r.T -eq 1 -and $r.B -ge (Bottom)) "$($r.Rr - $r.Left) x $($r.B - $r.T) at y=$($r.T)"
    & $exe dock-edge 1; $ms = Wait { Shown } $true; Check 'the bottom edge brings it back' (Shown) "after $ms ms"
    Start-Sleep -Milliseconds 400; if ($Shots) { & "$PSScriptRoot\shot.ps1" -X 300 -Y 1020 -W 1320 -H 180 -Out "$Shots\hide-shown.png" }
    & $exe dock-hover 3; & $exe dock-edge 0; Start-Sleep -Milliseconds 1200; Check 'it stays while the mouse is on it' (Shown)
    & $exe dock-menu 1; & $exe dock-hover -1; Start-Sleep -Milliseconds 1200; Check 'it stays while its menu is open' ((Shown) -and [H.W]::IsWindowVisible((Win menu)))
    & $exe close; $ms = Wait { Shown } $false; Check 'it leaves after the menu closes' (-not (Shown)) "after $ms ms"
    & $exe menu 0; Start-Sleep -Milliseconds 700; Check 'a menu of the top bar does not bring it back' (-not (Shown)); & $exe close; Start-Sleep -Milliseconds 300
    if ($Mouse) {
        $l = New-Object H.W+L; $l.cb = 8; $idle = 0
        foreach ($i in 1..60) { [void][H.W]::GetLastInputInfo([ref]$l); $idle = [Environment]::TickCount - $l.t; if ($idle -gt 4000) { break }; Start-Sleep -Milliseconds 500 }
        if ($idle -gt 4000) {
            $p = New-Object H.W+P; [void][H.W]::GetCursorPos([ref]$p)
            [void][H.W]::SetCursorPos(960, 1199); $ms = Wait { Shown } $true; Check 'the real mouse at the bottom edge brings it back' (Shown) "after $ms ms"
            Start-Sleep -Milliseconds 700; Check 'and it stays there' (Shown)
            [void][H.W]::SetCursorPos(1100, 1150); Start-Sleep -Milliseconds 600; if ($Shots) { & "$PSScriptRoot\shot.ps1" -X 300 -Y 1020 -W 1320 -H 180 -Out "$Shots\hide-hover.png" }
            [void][H.W]::SetCursorPos(960, 700); $ms = Wait { Shown } $false; Check 'moving the real mouse away hides it' (-not (Shown)) "after $ms ms"
            [void][H.W]::SetCursorPos(200, 1199); $ms = Wait { Shown } $true; Check 'the far left of the edge works too' (Shown) "after $ms ms"
            [void][H.W]::SetCursorPos($p.X, $p.Y); [void](Wait { Shown } $false)
        } else { 'SKIP  real mouse: the PC is in use' }
    }
    & $exe dock-hiding; $ms = Wait { Shown } $true; Start-Sleep -Milliseconds 900
    Check 'switching it off brings the dock and its space back' ((Shown) -and (Bottom) -eq $full -and (Hiding) -eq 'autohide = false' -and -not [H.W]::IsWindowVisible((Win edge))) "windows end at $(Bottom)"
    Check 'the other settings are untouched' (-not (Compare-Object ((Get-Content "$PSScriptRoot\..\config.default.toml") -replace '\s+$') ((Get-Content "$dir\config.toml") -replace '\s+$')))
    Check 'no crash happened' ($first -and (Desk) -eq $first) "process $first"
} finally { & $exe quit; Start-Sleep 1 }
Check 'no process left behind' (-not (Get-Process mac-shell -ErrorAction SilentlyContinue))
if ($script:bad) { "$script:bad check(s) failed"; exit 1 } else { 'all checks passed' }
