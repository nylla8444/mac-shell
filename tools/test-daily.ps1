# Daily-life situations: fullscreen apps, a restart, Explorer restarting, and a very full dock.
$ErrorActionPreference = 'Stop'
$exe = "$PSScriptRoot\..\target\release\mac-shell.exe"
if (Get-Process mac-shell -ErrorAction SilentlyContinue) { 'mac-shell is already running, quit it first'; exit 2 }
Add-Type -AssemblyName System.Windows.Forms
Add-Type -Namespace E -Name W -MemberDefinition @"
[DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr FindWindow(string c, string t);
[DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern uint RegisterWindowMessage(string s);
[DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
[DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
[DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint p);
"@
$dir = Join-Path ([IO.Path]::GetTempPath()) "mac-shell-daily-$(Get-Date -Format yyyyMMddHHmmss)"
New-Item -ItemType Directory $dir | Out-Null
$env:MAC_SHELL_CONFIG = $dir
$script:bad = 0
function Check($name, $ok, $more = '') { if (-not $ok) { $script:bad++ }; "{0}  {1} {2}" -f ($(if ($ok) { 'PASS' } else { 'FAIL' })), $name, $more }
function Win($n) { [E.W]::FindWindow('MacShellWindow', "mac-shell $n") }
function Taskbar { [E.W]::IsWindowVisible([E.W]::FindWindow('Shell_TrayWnd', $null)) }
function Child { $p = [uint32]0; [void][E.W]::GetWindowThreadProcessId((Win main), [ref]$p); Get-Process -Id $p }
try {
    Start-Process $exe; Start-Sleep 4; $first = (Child).Id
    # a borderless window over the whole screen, like a game or a video
    $full = Start-Process pwsh -PassThru -WindowStyle Hidden -ArgumentList '-NoProfile', '-WindowStyle', 'Hidden', '-Command', "Add-Type -AssemblyName System.Windows.Forms; `$f = New-Object Windows.Forms.Form; `$f.FormBorderStyle = 'None'; `$f.WindowState = 'Maximized'; `$f.BackColor = 'Black'; `$f.TopMost = `$true; `$t = New-Object Windows.Forms.Timer; `$t.Interval = 4000; `$t.Add_Tick({ `$f.Close() }); `$f.Add_Shown({ `$f.Bounds = [Windows.Forms.Screen]::PrimaryScreen.Bounds; `$f.Activate(); `$t.Start() }); [Windows.Forms.Application]::Run(`$f)"
    Start-Sleep 3
    Check 'the dock leaves a fullscreen app alone' (-not [E.W]::IsWindowVisible((Win dock)))
    $full.WaitForExit(8000) | Out-Null; Start-Sleep 2
    Check 'and comes back afterwards' ([E.W]::IsWindowVisible((Win dock)))
    [void][E.W]::PostMessage((Win main), [E.W]::RegisterWindowMessage('TaskbarCreated'), [IntPtr]0, [IntPtr]0); Start-Sleep 2
    Check 'it survives Explorer restarting' (((Child).Id -eq $first) -and -not (Taskbar))
    & $exe restart; Start-Sleep 4
    Check 'restart gives a new copy at once' (((Child).Id -ne $first) -and (Get-Process mac-shell).Count -eq 2 -and -not (Taskbar))
    & $exe dock-list; Start-Sleep -Milliseconds 400
    & $exe quit; Start-Sleep 2; Check 'taskbar back after quitting' (Taskbar)
    # pin many apps, then make sure the dock still fits
    $ids = (Get-StartApps | Select-Object -First 45).AppID; Set-Content "$dir\pins.txt" $ids
    Start-Process $exe; Start-Sleep 6
    & $exe dock-list; Start-Sleep -Milliseconds 400
    $n = (Get-Content "$dir\dock.txt").Count; Check 'a very full dock works' ($n -gt 40) "$n icons"
    if ($args[0]) { & "$PSScriptRoot\shot.ps1" -X 0 -Y 1080 -W 1920 -H 120 -Out $args[0] }
} finally { & $exe quit; Start-Sleep 2 }
Check 'no process left behind' (-not (Get-Process mac-shell -ErrorAction SilentlyContinue))
Check 'taskbar visible at the end' (Taskbar)
if ($script:bad) { "$script:bad check(s) failed"; exit 1 } else { 'all checks passed' }
