# Adds, removes and adds the Start menu entry again, then quits mac-shell and starts it from that entry.
# Run it in a normal terminal: programs from the Store only see a private copy of the Start menu folder.
param([string]$Out = '')
. "$PSScriptRoot\common.ps1"
Add-Type -Namespace SM -Name W -MemberDefinition '[DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr FindWindow(string c, string t); [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);'
function Taskbar { [SM.W]::IsWindowVisible([SM.W]::FindWindow('Shell_TrayWnd', $null)) }
function Listed($want) { foreach ($i in 1..40) { $a = Get-StartApps | Where-Object Name -eq 'mac-shell'; if ([bool]$a -eq $want) { return $true }; Start-Sleep -Milliseconds 250 }; $false }
$log = & {
    function Check($name, $ok, $more = '') { "{0}  {1} {2}" -f ($(if ($ok) { 'PASS' } else { 'FAIL' })), $name, $more }
    [void](& "$PSScriptRoot\start-menu.ps1"); Check 'the entry is there and Windows lists it' ((Test-Path $Link) -and (Listed $true)) $Link
    [void](& "$PSScriptRoot\start-menu.ps1" -Remove); Check 'removing it leaves nothing behind' (-not (Test-Path $Link) -and -not (Test-Path "$Home2\mac-shell.ico") -and (Listed $false))
    [void](& "$PSScriptRoot\start-menu.ps1"); $s = (New-Object -ComObject WScript.Shell).CreateShortcut($Link)
    Check 'added again, it points to the installed copy' ($s.TargetPath -eq $Exe -and (Test-Path $s.IconLocation.Split(',')[0]) -and (Listed $true)) $s.TargetPath
    Stop-Shell; Start-Sleep 1; Check 'quitting brings the Windows taskbar back' ((Taskbar) -and -not (Get-Process mac-shell -ErrorAction SilentlyContinue))
    $id = (Get-StartApps | Where-Object Name -eq 'mac-shell').AppID; explorer.exe "shell:AppsFolder\$id"; Start-Sleep 5
    Check 'the Start menu entry starts it' (@(Get-Process mac-shell -ErrorAction SilentlyContinue | Where-Object Path -eq $Exe).Count -ge 2 -and -not (Taskbar))
    explorer.exe "shell:AppsFolder\$id"; Start-Sleep 3; Check 'choosing it again changes nothing' (-not (Taskbar))
}
$log; if ($Out) { $log | Set-Content $Out }
