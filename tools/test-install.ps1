# Runs a full install, uninstall and install, and writes the settings after each step so they can be compared.
param([Parameter(Mandatory)][string]$Out)
$root = Split-Path $PSScriptRoot
& "$PSScriptRoot\status.ps1" > "$Out\1-before.txt"
& "$root\install.ps1"; Start-Sleep 5; & "$PSScriptRoot\status.ps1" > "$Out\2-installed.txt"
"running after install: $(@(Get-Process mac-shell -ErrorAction SilentlyContinue).Count)" >> "$Out\2-installed.txt"
& "$root\uninstall.ps1"; Start-Sleep 2; & "$PSScriptRoot\status.ps1" > "$Out\3-removed.txt"
"running after uninstall: $(@(Get-Process mac-shell -ErrorAction SilentlyContinue).Count)" > "$Out\3-extra.txt"
Get-ChildItem (Join-Path $env:USERPROFILE '.config\mac-shell') | ForEach-Object Name >> "$Out\3-extra.txt"
'cycle finished'
