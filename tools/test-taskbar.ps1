# Proves the Windows taskbar always comes back: after a normal quit, after a crash, and with "restore".
$ErrorActionPreference = 'Stop'
$exe = "$PSScriptRoot\..\target\release\mac-shell.exe"
Add-Type -Namespace T -Name W -MemberDefinition @"
[DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr FindWindow(string c, string t);
[DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
[DllImport("shell32.dll")] public static extern IntPtr SHAppBarMessage(uint m, ref ABD d);
[StructLayout(LayoutKind.Sequential)] public struct ABD { public int cb; public IntPtr h; public uint cbm; public uint edge; public int l,t,r,b; public IntPtr lp; }
"@
function Bar { [T.W]::IsWindowVisible([T.W]::FindWindow('Shell_TrayWnd', $null)) }
function Auto { $d = New-Object T.W+ABD; $d.cb = [Runtime.InteropServices.Marshal]::SizeOf($d); [T.W]::SHAppBarMessage(4, [ref]$d).ToInt64() -band 1 }
$script:bad = 0
function Check($name, $ok) { if (-not $ok) { $script:bad++ }; "{0}  {1}" -f ($(if ($ok) { 'PASS' } else { 'FAIL' })), $name }
$env:MAC_SHELL_CONFIG = Join-Path ([IO.Path]::GetTempPath()) "mac-shell-test-$(Get-Date -Format yyyyMMddHHmmss)"
$auto0 = Auto
Check 'taskbar visible before the test' (Bar)
Start-Process $exe; Start-Sleep 4
Check 'taskbar hidden while running' (-not (Bar))
Start-Process $exe; Start-Sleep 2
Check 'starting it a second time changes nothing' ((Get-Process mac-shell).Count -eq 2 -and -not (Bar))
& $exe quit; Start-Sleep 2
Check 'taskbar back after quit' ((Bar) -and (Auto) -eq $auto0)
Start-Process $exe; Start-Sleep 4
$kid = Get-CimInstance Win32_Process -Filter "Name='mac-shell.exe'" | Where-Object { $_.CommandLine -notmatch 'icons' -and (Get-Process -Id $_.ParentProcessId -ErrorAction SilentlyContinue).ProcessName -eq 'mac-shell' }
Stop-Process -Id $kid.ProcessId -Force; Start-Sleep -Milliseconds 500
Check 'taskbar back right after a crash' (Bar)
Start-Sleep 4
Check 'restarted by itself after the crash' ((Get-Process mac-shell).Count -eq 2 -and -not (Bar))
Get-Process mac-shell | Sort-Object Id | Stop-Process -Force; Start-Sleep 1
& $exe restore; Start-Sleep 1
Check 'the restore command works with nothing running' ((Bar) -and (Auto) -eq $auto0)
Check 'no process left behind' (-not (Get-Process mac-shell -ErrorAction SilentlyContinue))
if ($script:bad) { "$script:bad check(s) failed"; exit 1 } else { 'all checks passed' }

