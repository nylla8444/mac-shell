# Tests Alt+Tab with the real keys, on small windows of its own. No key is pressed while a window of another program is in front.
# -Shots <folder> also photographs the strip over our own wallpaper.
param([string]$Shots = '', [ValidateSet('dark', 'light')][string]$Mode = 'dark')
$ErrorActionPreference = 'Stop'
$exe = (Resolve-Path "$PSScriptRoot\..\target\release\mac-shell.exe").Path
if (Get-Process mac-shell -ErrorAction SilentlyContinue) { 'mac-shell is already running, quit it first'; exit 2 }
. "$PSScriptRoot\guard.ps1"
Add-Type -Namespace T -Name W -MemberDefinition @"
[DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr FindWindow(string c, string t);
[DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetWindowText(IntPtr h, System.Text.StringBuilder s, int n);
[DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
[DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
[DllImport("user32.dll")] public static extern bool IsIconic(IntPtr h);
[DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int n);
[DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
[DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
[DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint p);
[DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out R r);
[DllImport("user32.dll")] public static extern short GetAsyncKeyState(int k);
[DllImport("user32.dll")] public static extern void keybd_event(byte k, byte s, uint f, UIntPtr e);
[DllImport("user32.dll")] public static extern void mouse_event(uint f, uint x, uint y, uint d, UIntPtr e);
public struct R { public int L, T, Rr, B; }
"@
# A small window with a real menu bar. It writes into its title when it gets a Tab or when its menu opens, and closes itself after a minute.
$code = @'
using System; using System.Drawing; using System.Windows.Forms; using System.Runtime.InteropServices;
class Test : Form, IMessageFilter {
  [DllImport("user32.dll")] static extern bool SetForegroundWindow(IntPtr h);
  [DllImport("user32.dll")] static extern void mouse_event(uint f, uint x, uint y, uint d, UIntPtr e);
  bool full; Rectangle old; Timer end = new Timer();
  Test(int x) {
    Text = "mac-shell switch test"; StartPosition = FormStartPosition.Manual; Bounds = new Rectangle(x, 160, 300, 200);
    Menu = new MainMenu(new[] { new MenuItem("&File", new[] { new MenuItem("&Nothing") }) });
    end.Interval = 60000; end.Tick += delegate { Close(); }; end.Start(); Application.AddMessageFilter(this);
  }
  public bool PreFilterMessage(ref Message m) { if ((m.Msg == 0x100 || m.Msg == 0x104) && (int)m.WParam == 9) Text += " TAB"; return false; }
  protected override void WndProc(ref Message m) {
    if (m.Msg == 0x211) Text += " MENU";
    if (m.Msg == 0x8001) { WindowState = FormWindowState.Normal; mouse_event(0, 0, 0, 0, UIntPtr.Zero); SetForegroundWindow(Handle); }
    if (m.Msg == 0x8002) {
      full = !full; if (full) old = Bounds;
      FormBorderStyle = full ? FormBorderStyle.None : FormBorderStyle.Sizable; TopMost = full; Bounds = full ? Screen.PrimaryScreen.Bounds : old;
    }
    base.WndProc(ref m);
  }
  [STAThread] static void Main(string[] a) { Application.Run(new Test(int.Parse(a[0]))); }
}
'@
$dir = Join-Path ([IO.Path]::GetTempPath()) "mac-shell-switch-$(Get-Date -Format yyyyMMddHHmmss)"
New-Item -ItemType Directory $dir | Out-Null
$config = (Get-Content "$PSScriptRoot\..\config.default.toml" -Raw).Replace('hide_windows_taskbar = true', 'hide_windows_taskbar = false').Replace('theme = "auto"', "theme = `"$Mode`"")
$config | Set-Content "$dir\config.toml"; $env:MAC_SHELL_CONFIG = $dir
$script:bad = 0; $script:stray = ''; $script:t = @(); $mine = @(); $ids = @(); $all = @(); $first = 0; $clock = [Diagnostics.Stopwatch]::StartNew(); $before = [T.W]::GetForegroundWindow()
$ALT = 0x12; $SHIFT = 0x10; $TAB = 9; $ESC = 0x1B; $LEFT = 0x25; $RIGHT = 0x27; $NOTHING = 0xE8
# Titles tell when a window got a Tab or opened its menu. The first step after which one did is remembered.
function Look($after) { if (-not $script:stray) { $n = 0; $script:stray = @($all | ForEach-Object { $n++; $t = Title $_; if ($t -match 'TAB|MENU') { "window $n after '$after':$($t -replace 'mac-shell switch test')" } }) -join '; ' } }
function Check($name, $ok, $more = '') { Look $name; if (-not $ok) { $script:bad++ }; "{0}  {1} {2}" -f ($(if ($ok) { 'PASS' } else { 'FAIL' })), $name, $more }
function Wait-For($what, $ms = 1500) { $t = [Diagnostics.Stopwatch]::StartNew(); while (-not (& $what)) { if ($t.ElapsedMilliseconds -gt $ms) { return $false }; Start-Sleep -Milliseconds 20 }; $true }
function Desk { $p = [uint32]0; [void][T.W]::GetWindowThreadProcessId([T.W]::FindWindow('MacShellWindow', 'mac-shell main'), [ref]$p); $p }
function Front { [T.W]::GetForegroundWindow() }
function Strip { [T.W]::FindWindow('MacShellWindow', 'mac-shell switcher') }
function Shown { [T.W]::IsWindowVisible((Strip)) }
function Title($h) { $s = [Text.StringBuilder]::new(200); [void][T.W]::GetWindowText($h, $s, 200); "$s" }
function Send($k, $up) { [T.W]::keybd_event($k, 0, [uint32]([int]($k -in $LEFT, $RIGHT) + 2 * [int]$up), [UIntPtr]::Zero); Start-Sleep -Milliseconds 15 }
function State {
    Remove-Item "$dir\switch.txt" -ErrorAction SilentlyContinue; & $exe switch-list
    [void](Wait-For { $script:t = try { @(Get-Content "$dir\switch.txt" -ErrorAction Stop) } catch { @() }; $script:t.Count -and $script:t[0] -match 'icon=' })
    if (-not $script:t.Count) { throw 'mac-shell does not answer' }
    $s = @{ rows = @($script:t | Select-Object -Skip 1 | Where-Object { $_ -match '^(.*) \| .* \| windows=([\d,]+) \| at=(-?\d+),(-?\d+)$' } | ForEach-Object {
        @{ name = $Matches[1]; wins = @($Matches[2] -split ',' | ForEach-Object { [IntPtr][int64]$_ }); x = [int]$Matches[3]; y = [int]$Matches[4] } }) }
    foreach ($m in [regex]::Matches($script:t[0], '(\w+)=(\S+)')) { $s[$m.Groups[1].Value] = $m.Groups[2].Value }
    $s
}
# The safety rules. All of them stop the test instead of touching something that belongs to somebody else.
function Assert-Front { $p = [uint32]0; [void][T.W]::GetWindowThreadProcessId((Front), [ref]$p); if ($ids -notcontains $p) { throw 'the window in front is not one of this test, so Alt+Tab was not pressed' } }
function Test-Mine($row) { $row -and -not @($row.wins | Where-Object { $all -notcontains $_ }) }
function Press($k) { Assert-OurKeys $ids; Send $k $false; Send $k $true; Start-Sleep -Milliseconds 40 }
function Tab { Assert-Front; Send $TAB $false; Send $TAB $true }
function Selected { $s = State; if ($s.open -ne 'true' -or -not (Test-Mine $s.rows[[int]$s.selected])) { throw 'the selected app is not one of this test' }; $s }
function Ready {
    Press $NOTHING # shows that the hook is alive
    $s = State
    if ($s.hook -ne 'on' -or [int]$s.heard -gt 1000) { throw "the hook is not there (hook=$($s.hook), last called $($s.heard) ms ago), so Alt+Tab was not pressed" }
    if ($s.open -ne 'false' -or -not (Test-Mine $s.rows[1])) { throw 'the next app is not one of this test, so Alt+Tab was not pressed' }
    Assert-Front
}
function Tap { Ready; Send $ALT $false; Tab; Send $ALT $true }
function Hold { Ready; Send $ALT $false; Tab; [void](Wait-For { Shown } 600); Start-Sleep -Milliseconds 60 }
function Let-Go { Send $ALT $true; Start-Sleep -Milliseconds 80 }
function Bring($h) { [void][T.W]::PostMessage($h, 0x8001, [IntPtr]0, [IntPtr]0); if (-not (Wait-For { (Front) -eq $h })) { throw "test window $(1 + [array]::IndexOf($all, $h)) did not come to the front, in front is number $(1 + [array]::IndexOf($all, (Front)))" }; Start-Sleep -Milliseconds 80 }
function In-Front($h) { Wait-For { (Front) -eq $h } 1000 }
function Mouse($m, $row) { $q = New-Object T.W+R; [void][T.W]::GetWindowRect((Strip), [ref]$q); [void][T.W]::PostMessage((Strip), $m, [IntPtr]0, [IntPtr](($row.y - $q.T) * 65536 + $row.x - $q.L)); Start-Sleep -Milliseconds 80 }
function Hook-Is($v, $ms = 4500) { Wait-For { (State).hook -eq $v } $ms }
try {
    Real-Pixels
    Set-Content "$dir\test.cs" $code
    $said = & "$env:WINDIR\Microsoft.NET\Framework64\v4.0.30319\csc.exe" /nologo /nowarn:1701 /target:winexe "/out:$dir\SwitchOne.exe" /r:System.Windows.Forms.dll /r:System.Drawing.dll "$dir\test.cs"
    if (-not (Test-Path "$dir\SwitchOne.exe")) { throw "the test window could not be made: $said" }
    foreach ($n in 'SwitchTwo', 'SwitchThree') { Copy-Item "$dir\SwitchOne.exe" "$dir\$n.exe" }
    Start-Process $exe; if (-not (Wait-For { (Desk) -ne 0 } 6000)) { throw 'mac-shell did not start' }
    foreach ($n in @('SwitchOne', 60), @('SwitchTwo', 380), @('SwitchTwo', 700), @('SwitchThree', 1020)) { $mine += Start-Process "$dir\$($n[0]).exe" $n[1] -PassThru }
    $ids = @($mine.Id)
    foreach ($p in $mine) { if (-not (Wait-For { $p.Refresh(); $p.MainWindowHandle -ne 0 } 8000)) { throw 'a test window did not open' }; $all += $p.MainWindowHandle }
    $one, $twoA, $twoB, $three = $all; Start-Sleep 1; $first = Desk
    foreach ($h in $all) { Bring $h }
    if ($Shots) {
        $cover = Start-Cover "$PSScriptRoot\..\assets\dunes-$Mode.png" 20
        try { Bring $three; Hold; Start-Sleep -Milliseconds 250; Assert-Covered 300 450 1320 300 @{ Id = @($cover.Id) + $ids }; & "$PSScriptRoot\shot.ps1" -X 300 -Y 450 -W 1320 -H 300 -Out "$Shots\switch-$Mode.png"; Press $ESC; Let-Go }
        finally { Stop-Process $cover -ErrorAction SilentlyContinue; [void]$cover.WaitForExit(2000) }
        Bring $twoB; Bring $three
    }

    $s = State; Check 'the hook is installed' ($s.hook -eq 'on')
    Check 'last used first, one entry per app' (($s.rows[0..2].name -join ' ') -eq 'SwitchThree SwitchTwo SwitchOne' -and $s.rows[1].wins.Count -eq 2) ($s.rows[0..2].name -join ', ')
    Tap; $seen = Wait-For { Shown } 300
    Check 'a quick tap goes to the previous app, its last window' (In-Front $twoB); Check 'without showing the strip' (-not $seen)
    Tap; Check 'and back again' (In-Front $three)
    Check 'no window got a Tab, no menu bar opened' (-not ($all | Where-Object { (Title $_) -match 'TAB|MENU' }))

    Hold; $s = State; Check 'holding Alt shows the strip' ((Shown) -and $s.shown -eq 'true' -and $s.selected -eq 1) "selected=$($s.selected) of $($s.rows.Count), icons $($s.icon) pixels"
    Check 'the window in front keeps the keyboard' ((Front) -eq $three)
    Tab; $a = (State).selected; Assert-OurKeys $ids; Send $SHIFT $false; Tab; Send $SHIFT $true; $b = (State).selected
    Press $RIGHT; $c = (State).selected; Press $LEFT; $d = (State).selected
    Check 'Tab, Shift+Tab and the arrows move' ("$a$b$c$d" -eq '2121') "$a $b $c $d"
    $s = State; Mouse 0x200 $s.rows[2]; $s = State; Check 'the mouse selects' ($s.selected -eq 2)
    [void](Selected); Let-Go; Check 'letting go of Alt switches' ((In-Front $one) -and -not (Shown))

    Hold; Press $ESC; $gone = -not (Shown); Let-Go; Start-Sleep -Milliseconds 150; Check 'Escape cancels' ($gone -and (Front) -eq $one)
    Ready; Assert-Front; Send $ALT $false; Send $SHIFT $false; Tab; Send $SHIFT $true; [void](Wait-For { Shown } 600); $s = State; Press $RIGHT; $e = (State).selected; Press $ESC; Let-Go
    Check 'Shift+Tab starts at the end, and it wraps around' ($s.selected -eq $s.rows.Count - 1 -and $e -eq 0 -and (Front) -eq $one) "$($s.selected) of $($s.rows.Count), then $e"
    Ready; Send $ALT $false; Assert-Front; Send $TAB $false; Send $ALT $true; Start-Sleep -Milliseconds 60; Send $TAB $true
    Check 'Alt may go up before Tab' (In-Front $three)
    Check 'no key is stuck' (-not ($ALT, $TAB, $SHIFT | Where-Object { [T.W]::GetAsyncKeyState($_) -lt 0 }))
    [void][T.W]::ShowWindow($three, 6); [void](Wait-For { [T.W]::IsIconic($three) }); Bring $one
    $s = State; Tap; $ok = (In-Front $three) -and (Wait-For { -not [T.W]::IsIconic($three) })
    Check 'a minimised window comes back' $ok "order $($s.rows[0..2].name -join ' '), now in front: $(1 + [array]::IndexOf($all, (Front))), still minimised: $([T.W]::IsIconic($three))"

    Hold; $s = State; $i = [array]::IndexOf(@($s.rows.name), 'SwitchTwo'); if (-not (Test-Mine $s.rows[$i])) { throw 'nothing to click on' }
    Mouse 0x202 $s.rows[$i]; $ok = In-Front $twoB; $gone = -not (Shown); Let-Go; Start-Sleep -Milliseconds 100; Check 'a click switches at once' ($ok -and $gone -and (Front) -eq $twoB)
    Hold; $s = Selected; Press 0x48; Check 'H hides the selected app' (Wait-For { -not @($s.rows[[int]$s.selected].wins | Where-Object { -not [T.W]::IsIconic($_) }) }); Press $ESC; Let-Go
    Bring $three; Bring $one; Bring $twoB
    Hold; $s = Selected; $name = $s.rows[[int]$s.selected].name; Press 0x51; $ok = $name -eq 'SwitchOne' -and $mine[0].WaitForExit(2000); Start-Sleep -Milliseconds 250; $s = State
    Check 'Q closes it, and its icon leaves the strip' ($ok -and $s.open -eq 'true' -and @($s.rows.name) -notcontains 'SwitchOne'); Press $ESC; Let-Go

    & $exe switch-break; Start-Sleep -Milliseconds 700; Press $NOTHING; $lost = [int](State).heard -gt 500
    $back = Wait-For { Press $NOTHING; Start-Sleep -Milliseconds 300; [int](State).heard -lt 800 } 8000
    Check 'a lost hook is noticed and set again' ($lost -and $back) "lost: $lost, back: $back"
    Tap; Check 'and works again' (In-Front $three)
    [void][T.W]::PostMessage($three, 0x8002, [IntPtr]0, [IntPtr]0); $off = Hook-Is 'off'; [void][T.W]::PostMessage($three, 0x8002, [IntPtr]0, [IntPtr]0)
    Check 'a full-screen app gets Windows'' own Alt+Tab' ($off -and (Hook-Is 'on'))
    $config.Replace('enabled = true          # Alt+Tab', 'enabled = false         # Alt+Tab') | Set-Content "$dir\config.toml"; $off = Hook-Is 'off'
    $config | Set-Content "$dir\config.toml"; Check 'the setting works at once, both ways' ($off -and (Hook-Is 'on'))
    Bring $twoB; Bring $three; Tap; Check 'and switches afterwards' (In-Front $twoB)
    Check 'still no Tab and no menu in any window' (-not $script:stray) $script:stray
    Check 'no crash happened' ($first -and (Desk) -eq $first)
    Get-Process mac-shell | ForEach-Object { "      memory: private $([math]::Round($_.PrivateMemorySize64/1MB,1)) MB" }
} catch { Check 'the test ran to its end' $false "$_ (line $($_.InvocationInfo.ScriptLineNumber))" } finally {
    foreach ($k in $ALT, $SHIFT, $TAB) { try { [T.W]::keybd_event($k, 0, 2, [UIntPtr]::Zero) } catch { "could not release key $k" } }
    try { & $exe quit; [void](Wait-For { -not (Get-Process mac-shell -ErrorAction SilentlyContinue) } 3000) } catch { "quit: $_" }
    try { Get-Process mac-shell -ErrorAction SilentlyContinue | Where-Object Path -eq $exe | Stop-Process -Force } catch { "stop: $_" }
    foreach ($p in $mine) { try { if (-not $p.HasExited) { $p.Kill(); [void]$p.WaitForExit(2000) } } catch { "window: $_" } }
    try { Remove-Item $dir -Recurse -Force } catch { "folder: $_" }
    try { [T.W]::mouse_event(0, 0, 0, 0, [UIntPtr]::Zero); [void][T.W]::SetForegroundWindow($before) } catch { "front: $_" }
}
Check 'no process left behind' (-not (Get-Process mac-shell -ErrorAction SilentlyContinue))
"      took $([int]$clock.Elapsed.TotalSeconds) seconds"
if ($script:bad) { "$script:bad check(s) failed"; exit 1 } else { 'all checks passed' }
