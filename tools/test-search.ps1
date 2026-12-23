# Drives the search window with messages sent only to that window, and checks what it finds.
param([string]$Shots = '')
$ErrorActionPreference = 'Stop'
$exe = "$PSScriptRoot\..\target\release\mac-shell.exe"
if (Get-Process mac-shell -ErrorAction SilentlyContinue) { 'mac-shell is already running, quit it first'; exit 2 }
Add-Type -Namespace S -Name W -MemberDefinition @"
[DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr FindWindow(string c, string t);
[DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
[DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
[DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
[DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint p);
[DllImport("user32.dll")] public static extern void keybd_event(byte k, byte s, uint f, UIntPtr e);
"@
$dir = Join-Path ([IO.Path]::GetTempPath()) "mac-shell-search-$(Get-Date -Format yyyyMMddHHmmss)"
New-Item -ItemType Directory $dir | Out-Null
(Get-Content "$PSScriptRoot\..\config.default.toml" -Raw).Replace('hide_windows_taskbar = true', 'hide_windows_taskbar = false') | Set-Content "$dir\config.toml"
$env:MAC_SHELL_CONFIG = $dir
$script:bad = 0
function Check($name, $ok, $more = '') { if (-not $ok) { $script:bad++ }; "{0}  {1} {2}" -f ($(if ($ok) { 'PASS' } else { 'FAIL' })), $name, $more }
function Desk { $p = [uint32]0; [void][S.W]::GetWindowThreadProcessId([S.W]::FindWindow('MacShellWindow', 'mac-shell main'), [ref]$p); $p }
function Enter-Text($t) { foreach ($c in $t.ToCharArray()) { [void][S.W]::PostMessage($w, 0x102, [IntPtr][int]$c, [IntPtr]0) } }
function Key($k) { [void][S.W]::PostMessage($w, 0x100, [IntPtr]$k, [IntPtr]0) }
function List { & $exe search-list; Start-Sleep -Milliseconds 350; Get-Content "$dir\search.txt" }
function Shot($n) { if ($Shots) { & "$PSScriptRoot\shot.ps1" -X 440 -Y 190 -W 1040 -H 760 -Out "$Shots\$n.png" } }
$back = Start-Process pwsh -ArgumentList "-NoProfile -WindowStyle Hidden -File `"$PSScriptRoot\backdrop.ps1`" -Seconds 36" -PassThru -WindowStyle Hidden
Start-Sleep 3
try {
    Start-Process $exe; Start-Sleep 4; $first = Desk
    $w = [S.W]::FindWindow('MacShellWindow', 'mac-shell search')
    $hk = @(Get-Content "$dir\hotkey.txt"); Check 'both shortcuts registered' (@($hk -match 'ready').Count -eq 2) ($hk -join ', ')
    # the real shortcut, Alt+Space
    foreach ($e in @(0x12, 0), @(0x20, 0), @(0x20, 2), @(0x12, 2)) { [S.W]::keybd_event($e[0], 0, $e[1], [UIntPtr]::Zero) }
    Start-Sleep -Milliseconds 700
    Check 'Alt+Space opens it' ([S.W]::IsWindowVisible($w))
    Check 'it has the keyboard' ([S.W]::GetForegroundWindow() -eq $w)
    if (-not [S.W]::IsWindowVisible($w)) { & $exe search; Start-Sleep -Milliseconds 500 }
    Shot 'search0'
    Enter-Text 'visu'; Start-Sleep 1; $l = List; Check 'finds an app' ($l[1] -like 'Visual Studio Code*') $l[1]; Shot 'search1'
    Key 0x1B; Enter-Text '12*(3+4)'; Start-Sleep -Milliseconds 500; $l = List; Check 'works out a sum' ($l[1] -like '84 |*') $l[1]
    Key 0x1B; Enter-Text 'bluet'; Start-Sleep -Milliseconds 500; $l = List; Check 'finds a settings page' (($l -join "`n") -match 'ms-settings:bluetooth')
    Key 0x1B; Enter-Text 'readme'; Start-Sleep 2; $n = @(List | Where-Object { $_ -like '*Open("?:\\*' }).Count; Check 'finds files' ($n -gt 0) "files: $n"
    Key 0x1B; Enter-Text "a b&c"; Start-Sleep -Milliseconds 500; $l = List; Check 'web search is last and encoded' ($l[-1] -match 'a%20b%26c')
    Key 0x1B; Key 0x1B; Start-Sleep -Milliseconds 400; Check 'Esc closes it' (-not [S.W]::IsWindowVisible($w))
    # the real shortcut, Alt+A, also from the search box
    function Alt($k) { foreach ($e in @(0x12, 0), @($k, 0), @($k, 2), @(0x12, 2)) { [S.W]::keybd_event($e[0], 0, $e[1], [UIntPtr]::Zero) }; Start-Sleep -Milliseconds 600 }
    Alt 0x41; $l = List; Check 'Alt+A shows all apps' ([S.W]::IsWindowVisible($w) -and [S.W]::GetForegroundWindow() -eq $w -and $l[0] -match 'grid=true typed=""') $l[0]
    Alt 0x41; Check 'Alt+A again closes them' (-not [S.W]::IsWindowVisible($w))
    Alt 0x20; Alt 0x41; $l = List; Check 'Alt+A switches from search to the apps' ($l[0] -match 'open=true grid=true') $l[0]
    Alt 0x20; $l = @(List); Check 'and Alt+Space switches back' ($l[0] -match 'open=true grid=false') $l[0]
    Alt 0x20
    & $exe apps; Start-Sleep 3; $l = List; Check 'the app grid fills' ($l[0] -match 'grid=true.*results=(\d+)' -and [int]$Matches[1] -gt 20) $l[0]; Shot 'search2'
    & $exe apps; Start-Sleep -Milliseconds 400; Check 'closes again' (-not [S.W]::IsWindowVisible($w))
    Check 'no crash happened' ($first -and (Desk) -eq $first)
    Get-Process mac-shell | ForEach-Object { "      memory: private $([math]::Round($_.PrivateMemorySize64/1MB,1)) MB, working set $([math]::Round($_.WorkingSet64/1MB,1)) MB" }
} finally { & $exe quit; Start-Sleep 1; if (-not $back.HasExited) { Stop-Process $back -ErrorAction SilentlyContinue } }
Check 'no process left behind' (-not (Get-Process mac-shell -ErrorAction SilentlyContinue))
if ($script:bad) { "$script:bad check(s) failed"; exit 1 } else { 'all checks passed' }
