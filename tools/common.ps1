# Settings shared by install.ps1 and uninstall.ps1. All of them belong to this user only and need no admin rights.
$Home2 = Join-Path $env:USERPROFILE '.config\mac-shell'
$Exe = Join-Path $Home2 'mac-shell.exe'
$Before = Join-Path $Home2 'before.json'
$Link = Join-Path ([Environment]::GetFolderPath('Programs')) 'mac-shell.lnk'
$RunKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
$cdm = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\ContentDeliveryManager'
$adv = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced'
# Silent app installs, tips, suggestions and ads. 0 means off.
$Quiet = @(
    foreach ($n in 'SilentInstalledAppsEnabled', 'OemPreInstalledAppsEnabled', 'PreInstalledAppsEnabled', 'SoftLandingEnabled', 'SystemPaneSuggestionsEnabled',
        'SubscribedContent-310093Enabled', 'SubscribedContent-338388Enabled', 'SubscribedContent-338389Enabled', 'SubscribedContent-338393Enabled', 'SubscribedContent-353694Enabled', 'SubscribedContent-353696Enabled') { , @($cdm, $n) }
    , @($adv, 'Start_IrisRecommendations')
    , @($adv, 'ShowSyncProviderNotifications')
    , @('HKCU:\Software\Microsoft\Windows\CurrentVersion\UserProfileEngagement', 'ScoobeSystemSettingEnabled')
    , @('HKCU:\Software\Microsoft\Windows\CurrentVersion\AdvertisingInfo', 'Enabled')
)
Add-Type -Namespace MacShell -Name Desk -MemberDefinition '[DllImport("user32.dll", CharSet=CharSet.Unicode, SetLastError=true)] public static extern bool SystemParametersInfo(uint a, uint b, string c, uint d);'
function Read-Value($key, $name) { $i = Get-ItemProperty -Path $key -ErrorAction SilentlyContinue; if ($i -and $i.PSObject.Properties[$name]) { $i.$name } }
function Set-Wallpaper($path) { [void][MacShell.Desk]::SystemParametersInfo(20, 0, $path, 3) }
function Stop-Shell {
    if (Get-Process mac-shell -ErrorAction SilentlyContinue) {
        & $Exe quit
        for ($i = 0; $i -lt 30 -and (Get-Process mac-shell -ErrorAction SilentlyContinue); $i++) { Start-Sleep -Milliseconds 200 }
    }
}
