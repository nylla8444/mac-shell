# Used by test-center with Windows PowerShell 5: counts notifications, or adds and removes one of our own, silently.
param([ValidateSet('count', 'add', 'remove')][string]$Do = 'count')
$me = '{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\WindowsPowerShell\v1.0\powershell.exe'
[void][Windows.UI.Notifications.ToastNotificationManager, Windows.UI.Notifications, ContentType = WindowsRuntime]
[void][Windows.Data.Xml.Dom.XmlDocument, Windows.Data.Xml.Dom, ContentType = WindowsRuntime]
if ($Do -eq 'add') {
    $x = New-Object Windows.Data.Xml.Dom.XmlDocument
    $x.LoadXml('<toast><visual><binding template="ToastGeneric"><text>mac-shell test</text><text>This goes away by itself.</text></binding></visual><audio silent="true"/></toast>')
    $t = New-Object Windows.UI.Notifications.ToastNotification $x; $t.Tag = 'macshell'; $t.Group = 'macshell'; $t.SuppressPopup = $true
    [Windows.UI.Notifications.ToastNotificationManager]::CreateToastNotifier($me).Show($t); return
}
if ($Do -eq 'remove') { [Windows.UI.Notifications.ToastNotificationManager]::History.Remove('macshell', 'macshell', $me); return }
Add-Type -AssemblyName System.Runtime.WindowsRuntime
$as = ([System.WindowsRuntimeSystemExtensions].GetMethods() | Where-Object { $_.Name -eq 'AsTask' -and $_.GetParameters().Count -eq 1 -and $_.GetParameters()[0].ParameterType.Name -eq 'IAsyncOperation`1' })[0]
[void][Windows.UI.Notifications.Management.UserNotificationListener, Windows.UI.Notifications.Management, ContentType = WindowsRuntime]
$k = $as.MakeGenericMethod([Collections.Generic.IReadOnlyList[Windows.UI.Notifications.UserNotification]]).Invoke($null, @([Windows.UI.Notifications.Management.UserNotificationListener]::Current.GetNotificationsAsync([Windows.UI.Notifications.NotificationKinds]::Toast)))
[void]$k.Wait(8000); @($k.Result | ForEach-Object { 1 }).Count
