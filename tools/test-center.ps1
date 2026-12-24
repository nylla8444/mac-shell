# Checks Notification Center with messages to our own windows. Most checks use made-up notifications. For the real list it
# only compares numbers, and adds and clears one notification of its own.
param([string]$Out = '')
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\guard.ps1"
$exe = "$(Split-Path $PSScriptRoot)\target\release\mac-shell.exe"
if (Get-Process mac-shell -ErrorAction SilentlyContinue) { 'mac-shell is already running, quit it first'; exit 2 }
Add-Type -Namespace NC -Name W -MemberDefinition @"
[DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr FindWindow(string c, string t);
[DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
[DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
[DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
[DllImport("user32.dll")] public static extern bool SetProcessDpiAwarenessContext(IntPtr c);
[DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
[DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out R r);
public struct R { public int L, T, R2, B; }
"@
[void][NC.W]::SetProcessDpiAwarenessContext([IntPtr]::new(-4))
$dir = Join-Path ([IO.Path]::GetTempPath()) "mac-shell-center-$(Get-Date -Format yyyyMMddHHmmss)"
New-Item -ItemType Directory $dir | Out-Null
(Get-Content "$PSScriptRoot\..\config.default.toml" -Raw).Replace('hide_windows_taskbar = true', 'hide_windows_taskbar = false') | Set-Content "$dir\config.toml"
Copy-Item "$PSScriptRoot\sample-notes.txt" $dir
$env:MAC_SHELL_CONFIG = $dir
$log = [Collections.Generic.List[string]]::new()
function Check($name, $ok, $more = '') { $log.Add(("{0}  {1} {2}" -f ($(if ($ok) { 'PASS' } else { 'FAIL' })), $name, $more)); $log[-1] }
function Win($n) { [NC.W]::FindWindow('MacShellWindow', "mac-shell $n") }
function List { Remove-Item "$dir\center.txt" -ErrorAction SilentlyContinue; & $exe notifications-list; for ($i = 0; $i -lt 30 -and -not (Test-Path "$dir\center.txt"); $i++) { Start-Sleep -Milliseconds 40 }; Start-Sleep -Milliseconds 40; @(Get-Content "$dir\center.txt") }
function Fact($n, $l = (List)) { if ($l[0] -match "$n=(\S+)") { $Matches[1] } }
function Count($what, $l = (List)) { @($l -match "^$what").Count }
# A click at a place on the screen, sent to our own window that is there.
function Click($name) {
    $l = @((List) -match "^$name( |$)"); if (-not $l.Count) { return $false }
    $r = $l[0].Split(' '); $k = if ($r[1] -match '^\d+$' -and $r.Count -gt 6) { 1 } else { 0 }
    $x = [int](([int]$r[1 + $k] + [int]$r[3 + $k]) / 2); $y = [int](([int]$r[2 + $k] + [int]$r[4 + $k]) / 2)
    $h = Win $(if ($y -lt 34) { 'bar' } else { 'center' }); $q = New-Object NC.W+R; [void][NC.W]::GetWindowRect($h, [ref]$q)
    foreach ($m in 0x200, 0x201, 0x202) { [void][NC.W]::PostMessage($h, $m, [IntPtr]0, [IntPtr]((($y - $q.T) -shl 16) -bor (($x - $q.L) -band 0xffff))) }
    Start-Sleep -Milliseconds 250; $true
}
function Key($k) { [void][NC.W]::PostMessage((Win 'center'), 0x100, [IntPtr]$k, [IntPtr]0); Start-Sleep -Milliseconds 120 }
function Seen { [NC.W]::IsWindowVisible((Win 'center')) }
function Left { (Get-Content "$dir\sample-notes.txt" | Where-Object { $_ }).Count }
function Toast($do) { powershell.exe -NoProfile -ExecutionPolicy Bypass -File "$PSScriptRoot\toast.ps1" -Do $do }
function Wait-Count($want) { for ($i = 0; $i -lt 30; $i++) { if ((Fact 'notes') -eq "$want") { return $true }; Start-Sleep -Milliseconds 200 }; $false }
$front = [NC.W]::GetForegroundWindow(); $added = $false
try {
    Start-Process $exe; Start-Sleep 3
    [void](Click 'Clock'); Start-Sleep -Milliseconds 700; $l = List
    Check 'a click on the clock opens it, with the keyboard' ((Seen) -and [NC.W]::GetForegroundWindow() -eq (Win 'center')) $l[0]
    Check 'it has slid in and shows all notifications' ((Fact 'slide' $l) -eq '1.00' -and (Fact 'notes' $l) -eq '9')
    Check 'only a few stacks at first, so the calendar is in sight' ((Count 'More' $l) -eq 1 -and (Count '(Go|Spread) ' $l) -eq 4 -and (Count 'Next' $l) -eq 1)
    [void](Click 'Spread 0'); $l = List; Check 'a stack opens' ((Count 'Less' $l) -eq 1 -and (Count 'Go [012] ' $l) -eq 3)
    [void](Click 'Drop 1'); $l = List; Check 'the cross clears one notification' ((Fact 'notes' $l) -eq '8' -and (Left) -eq 8)
    [void](Click 'Less'); $l = List; Check 'the stack closes again' ((Count 'Spread 0' $l) -eq 1 -and (Count 'Less' $l) -eq 0)
    [void](Click 'DropAll 0'); $l = List; Check 'the cross on a stack clears all of it' ((Fact 'notes' $l) -eq '6' -and (Left) -eq 6 -and (Count '\S+ \d+ .*MSEdge' $l) -eq 0)
    [void](Click 'More'); $l = List; Check 'the other apps can be shown' ((Count 'More' $l) -eq 0 -and (Count 'Go ' $l) -eq 6) "$(Count 'Go ' $l) cards"
    [void](Click 'Go 5'); Check 'a notification without a program stays' ((Seen) -and (Fact 'notes') -eq '6')
    [void](Click 'Next'); [void](Click 'Next'); $a = Fact 'month'; Key 0x25; $b = Fact 'month'; [void](Click 'Today'); Check 'the calendar turns pages' ($a -eq '2' -and $b -eq '1' -and (Fact 'month') -eq '0')
    [void](Click 'Clear'); $a = Fact 'notes'; $s = Fact 'sure'; [void](Click 'Clear'); Check 'Clear All asks first' ($a -eq '6' -and $s -eq 'true' -and (Fact 'notes') -eq '0' -and (Left) -eq 0)
    Key 0x1B; Start-Sleep -Milliseconds 400; Check 'Esc closes it' (-not (Seen) -and (Fact 'open') -eq 'false')
    [void](Click 'Clock'); Start-Sleep -Milliseconds 500; $o = Seen; [void](Click 'Clock'); Start-Sleep -Milliseconds 400; Check 'a second click on the clock closes it' ($o -and -not (Seen))
    [void](Click 'Clock'); Start-Sleep -Milliseconds 500; $o = Seen; [void](Click 'Icon'); Start-Sleep -Milliseconds 500; Check 'Control Center takes its place' ($o -and -not (Seen) -and [NC.W]::IsWindowVisible((Win 'control'))); & $exe control
    # the real list
    Remove-Item "$dir\sample-notes.txt"; Start-Sleep -Milliseconds 300; $n = [int](Toast count)
    [void](Click 'Clock'); Check 'it reads the real list' (Wait-Count $n) "$n in Windows, $(Fact 'notes') here"
    Toast add; $added = $true; Check 'a new notification appears by itself' (Wait-Count ($n + 1)) "$(Fact 'notes')"
    $mine = @((List) -match '^Drop \d+ .*powershell\.exe$')
    if ($mine.Count -eq 1) { [void](Click ($mine[0].Split(' ')[0..1] -join ' ')); Check 'clearing it here clears it in Windows, and only it' ((Wait-Count $n) -and [int](Toast count) -eq $n) "$(Toast count) in Windows" } else { Check 'found our own notification' $false "$($mine.Count)" }
    Key 0x1B; Start-Sleep -Milliseconds 400
} catch { Check "stopped: $_" $false } finally {
    if ($added) { try { Toast remove } catch { } }
    & $exe quit; try { [void][NC.W]::SetForegroundWindow($front) } catch { }
    Start-Sleep 1; Check 'no process left behind' (-not (Get-Process mac-shell -ErrorAction SilentlyContinue))
    if ($Out) { $log | Set-Content $Out }
}
