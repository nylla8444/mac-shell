# Removes mac-shell and puts back everything install.ps1 changed. Your settings and pins stay unless you add -All.
param([switch]$All)
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\tools\common.ps1"
Stop-Shell
if (Test-Path $Exe) { & $Exe restore; Start-Sleep 1 }   # makes sure the Windows taskbar is back
Remove-ItemProperty $RunKey 'mac-shell' -ErrorAction SilentlyContinue
[void](& "$PSScriptRoot\tools\start-menu.ps1" -Remove)
if (Test-Path $Before) {
    $b = Get-Content $Before -Raw | ConvertFrom-Json
    foreach ($v in $b.values) {
        if ($null -eq $v.old) { Remove-ItemProperty $v.key $v.name -ErrorAction SilentlyContinue } else { Set-ItemProperty $v.key $v.name $v.old -Type DWord }
    }
    if ((Read-Value 'HKCU:\Control Panel\Desktop' 'WallPaper') -like "$Home2*") { Set-Wallpaper $b.wallpaper }
    Remove-Item $Before
}
foreach ($f in 'mac-shell.exe', 'dunes-dark.png', 'dunes-light.png', 'Inter.ttf', 'Inter-LICENSE.txt', 'hotkey.txt') { Remove-Item (Join-Path $Home2 $f) -ErrorAction SilentlyContinue }
if ($All) { foreach ($f in 'config.toml', 'pins.txt') { Remove-Item (Join-Path $Home2 $f) -ErrorAction SilentlyContinue } }
'Removed. Windows is back to how it was.'
