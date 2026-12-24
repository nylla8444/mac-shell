# Keeps the tests away from the user's own windows: real clicks and keys only go to the copy of mac-shell under test,
# and pictures are only taken while nothing but our own wallpaper and windows can be in them.
Add-Type -Namespace GD -Name W -MemberDefinition @"
[DllImport("user32.dll")] public static extern IntPtr WindowFromPoint(P p);
[DllImport("user32.dll")] public static extern IntPtr GetAncestor(IntPtr h, uint f);
[DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint p);
[DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
[DllImport("user32.dll")] public static extern bool GetCursorPos(out P p);
[DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr FindWindow(string c, string t);
[DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
[DllImport("user32.dll")] public static extern IntPtr SetThreadDpiAwarenessContext(IntPtr c);
[DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr h, IntPtr a, int x, int y, int w, int t, uint f);
public struct P { public int X, Y; }
"@
function Test-Ours([IntPtr]$h, [int[]]$more = @()) {
    $p = [uint32]0; [void][GD.W]::GetWindowThreadProcessId([GD.W]::GetAncestor($h, 2), [ref]$p)
    if ($more -contains $p) { return $true }
    $q = Get-Process -Id $p -ErrorAction SilentlyContinue
    [bool]($q -and $q.Name -eq 'mac-shell' -and $q.Path -like '*\target\release\mac-shell.exe')
}
function Real-Pixels { [void][GD.W]::SetThreadDpiAwarenessContext([IntPtr]::new(-4)) }
function Assert-Ours([int[]]$more = @()) {
    Real-Pixels
    $p = New-Object GD.W+P; [void][GD.W]::GetCursorPos([ref]$p)
    if (-not (Test-Ours ([GD.W]::WindowFromPoint($p)) $more)) { throw 'the pointer is not over a window of this test, so nothing was clicked' }
}
function Assert-OurKeys([int[]]$more = @()) { if (-not (Test-Ours ([GD.W]::GetForegroundWindow()) $more)) { throw 'the window in front is not part of this test, so no key was pressed' } }
# Covers everything with our own wallpaper and waits until it is really on top.
function Start-Cover([string]$Picture = '', [int]$Seconds = 30) {
    $more = if ($Picture) { "-Picture `"$Picture`"" } else { '' }
    $b = Start-Process pwsh -ArgumentList "-NoProfile -WindowStyle Hidden -File `"$PSScriptRoot\backdrop.ps1`" -Seconds $Seconds $more" -PassThru -WindowStyle Hidden
    for ($i = 0; $i -lt 50; $i++) {
        $h = [GD.W]::FindWindow([NullString]::Value, 'mac-shell test backdrop')
        if ($h -ne [IntPtr]::Zero -and [GD.W]::IsWindowVisible($h)) {
            foreach ($top in -1, -2) { [void][GD.W]::SetWindowPos($h, [IntPtr]$top, 0, 0, 0, 0, 0x13) } # above all normal windows, without taking the keyboard
            Start-Sleep -Milliseconds 400; return $b
        }
        Start-Sleep -Milliseconds 200
    }
    Stop-Process $b -ErrorAction SilentlyContinue; throw 'the test wallpaper did not appear'
}
function Assert-Covered($x, $y, $w, $h, $cover) {
    Real-Pixels
    foreach ($i in 0..8) { foreach ($j in 0..8) {
        $p = New-Object GD.W+P; $p.X = $x + [int](($w - 1) * $i / 8); $p.Y = $y + [int](($h - 1) * $j / 8)
        if ($p.Y -ge 1196) { continue }
        $f = [GD.W]::WindowFromPoint($p); $o = [uint32]0; [void][GD.W]::GetWindowThreadProcessId($f, [ref]$o)
        if (-not (Test-Ours $f $cover.Id)) { throw "a window of $((Get-Process -Id $o -ErrorAction SilentlyContinue).Name) is in the way at $($p.X),$($p.Y), so no picture was taken" }
    } }
}
