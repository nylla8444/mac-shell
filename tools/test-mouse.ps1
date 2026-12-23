# Checks clicking and moving between menus, using mouse messages sent only to our own windows.
$ErrorActionPreference = 'Stop'
$exe = "$PSScriptRoot\..\target\release\mac-shell.exe"
if (Get-Process mac-shell -ErrorAction SilentlyContinue) { 'mac-shell is already running, quit it first'; exit 2 }
Add-Type -Namespace B -Name W -MemberDefinition @"
[DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr FindWindow(string c, string t);
[DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
[DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
[DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint p);
[DllImport("user32.dll")] public static extern bool SetProcessDpiAwarenessContext(IntPtr c);
[DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out R r);
[DllImport("user32.dll")] public static extern IntPtr SendMessageTimeout(IntPtr h, uint m, IntPtr w, IntPtr l, uint f, uint t, out IntPtr o);
public struct R { public int L, T, Rr, Bt; }
"@
[void][B.W]::SetProcessDpiAwarenessContext([IntPtr]::new(-4))
$dir = Join-Path ([IO.Path]::GetTempPath()) "mac-shell-mouse-$(Get-Date -Format yyyyMMddHHmmss)"
New-Item -ItemType Directory $dir | Out-Null
(Get-Content "$PSScriptRoot\..\config.default.toml" -Raw).Replace('hide_windows_taskbar = true', 'hide_windows_taskbar = false') | Set-Content "$dir\config.toml"
$env:MAC_SHELL_CONFIG = $dir
$script:bad = 0
function Check($name, $ok, $more = '') { if (-not $ok) { $script:bad++ }; "{0}  {1} {2}" -f ($(if ($ok) { 'PASS' } else { 'FAIL' })), $name, $more }
function Desk { $p = [uint32]0; [void][B.W]::GetWindowThreadProcessId([B.W]::FindWindow('MacShellWindow', 'mac-shell main'), [ref]$p); $p }
function At($x, $y) { [IntPtr](($y -shl 16) -bor $x) }
function Mouse($h, $m, $x, $y) { [void][B.W]::PostMessage($h, $m, [IntPtr]0, (At $x $y)); Start-Sleep -Milliseconds 350 }
function Left { $q = New-Object B.W+R; [void][B.W]::GetWindowRect($menu, [ref]$q); $q.L }
function Open { [B.W]::IsWindowVisible($menu) }
try {
    Start-Process $exe; Start-Sleep 4; $first = Desk
    $bar, $menu, $dock, $main = 'bar', 'menu', 'dock', 'main' | ForEach-Object { [B.W]::FindWindow('MacShellWindow', "mac-shell $_") }
    Mouse $bar 0x201 30 15; $a = Left; Check 'a click on the first title opens its menu' (Open) "left=$a"
    Mouse $bar 0x200 240 15; $b = Left; Check 'moving to another title switches menus' ((Open) -and $b -gt $a) "left=$b"
    Mouse $bar 0x201 240 15; Check 'a second click closes it' (-not (Open))
    Mouse $bar 0x200 30 15; Check 'moving alone opens nothing' (-not (Open))
    Mouse $bar 0x201 30 15; Mouse $bar 0x201 900 15; Check 'a click on the empty bar closes it' (-not (Open))
    $q = New-Object B.W+R; [void][B.W]::GetWindowRect($dock, [ref]$q); $x = 530 - $q.L; $y = $q.Bt - $q.T - 45
    Mouse $dock 0x200 $x $y; Start-Sleep -Milliseconds 300; Mouse $dock 0x205 $x $y; Check 'a right click on the dock opens a menu' (Open)
    Mouse $dock 0x202 $x $y; Check 'a left click on the dock closes it first' (-not (Open))
    $t = Get-Content "$dir\config.toml" -Raw; $t.Replace('height = 28', 'height = 40') | Set-Content "$dir\config.toml"; Start-Sleep 3
    $q = New-Object B.W+R; [void][B.W]::GetWindowRect($bar, [ref]$q); Check 'a saved setting applies by itself' ($q.Bt - $q.T -eq 50) "bar is $($q.Bt - $q.T) pixels high (40 at 125%)"
    'height = [[[ broken' | Set-Content "$dir\config.toml"; Start-Sleep 3
    $o = [IntPtr]0; Check 'a broken settings file does not break it' ([B.W]::SendMessageTimeout($main, 0, [IntPtr]0, [IntPtr]0, 2, 2000, [ref]$o) -ne 0)
    Check 'no crash happened' ($first -and (Desk) -eq $first)
} finally { & $exe quit; Start-Sleep 1 }
Check 'no process left behind' (-not (Get-Process mac-shell -ErrorAction SilentlyContinue))
if ($script:bad) { "$script:bad check(s) failed"; exit 1 } else { 'all checks passed' }
