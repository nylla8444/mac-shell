# Read only: shows the settings the installer may change, and what starts with Windows.
$cdm = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\ContentDeliveryManager'
$adv = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced'
'-- suggestions and ads'
foreach ($n in 'SilentInstalledAppsEnabled','ContentDeliveryAllowed','OemPreInstalledAppsEnabled','PreInstalledAppsEnabled','SoftLandingEnabled','SystemPaneSuggestionsEnabled','RotatingLockScreenOverlayEnabled','SubscribedContent-310093Enabled','SubscribedContent-338387Enabled','SubscribedContent-338388Enabled','SubscribedContent-338389Enabled','SubscribedContent-338393Enabled','SubscribedContent-353694Enabled','SubscribedContent-353696Enabled') { "$n = $((Get-ItemProperty $cdm -ErrorAction SilentlyContinue).$n)" }
foreach ($n in 'Start_IrisRecommendations','ShowSyncProviderNotifications','Start_AccountNotifications','TaskbarDa','ShowCopilotButton','TaskbarAl') { "$n = $((Get-ItemProperty $adv -ErrorAction SilentlyContinue).$n)" }
"ScoobeSystemSettingEnabled = $((Get-ItemProperty 'HKCU:\Software\Microsoft\Windows\CurrentVersion\UserProfileEngagement' -ErrorAction SilentlyContinue).ScoobeSystemSettingEnabled)"
"Advertising id = $((Get-ItemProperty 'HKCU:\Software\Microsoft\Windows\CurrentVersion\AdvertisingInfo' -ErrorAction SilentlyContinue).Enabled)"
"GameDVR_Enabled = $((Get-ItemProperty 'HKCU:\System\GameConfigStore' -ErrorAction SilentlyContinue).GameDVR_Enabled)  AppCaptureEnabled = $((Get-ItemProperty 'HKCU:\Software\Microsoft\Windows\CurrentVersion\GameDVR' -ErrorAction SilentlyContinue).AppCaptureEnabled)  HistoricalCapture = $((Get-ItemProperty 'HKCU:\Software\Microsoft\Windows\CurrentVersion\GameDVR' -ErrorAction SilentlyContinue).HistoricalCaptureEnabled)"
'-- desktop'
Get-ItemProperty 'HKCU:\Control Panel\Desktop' | Select-Object WallPaper, WallpaperStyle, TileWallpaper | Format-List | Out-String | ForEach-Object Trim
"background type = $((Get-ItemProperty 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\Wallpapers' -ErrorAction SilentlyContinue).BackgroundType)"
'-- starts with Windows (this user)'
$ok = Get-ItemProperty 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run' -ErrorAction SilentlyContinue
(Get-Item 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run').Property | ForEach-Object { $s = $ok.$_; "{0,-42} {1}" -f $_, $(if ($s -and ($s[0] -band 1)) { 'off' } else { 'ON' }) }
"start menu entry = $(Test-Path (Join-Path ([Environment]::GetFolderPath('Programs')) 'mac-shell.lnk'))"
'-- startup folder'; Get-ChildItem ([Environment]::GetFolderPath('Startup')) | ForEach-Object Name
"policy = $(Get-ExecutionPolicy)  shell = $($PSVersionTable.PSVersion)"
'-- end'
