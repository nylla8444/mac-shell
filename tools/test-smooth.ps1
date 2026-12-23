# Measures how smoothly the dock follows the mouse, and whether the icons shake: a scripted sweep from end to end and back, 125 positions per second like a normal mouse.
param([string]$Exe = "$PSScriptRoot\..\target\release\mac-shell.exe", [int]$Sweeps = 4, [string]$Keep = '')
$ErrorActionPreference = 'Stop'
if (Get-Process mac-shell -ErrorAction SilentlyContinue) { 'mac-shell is already running, quit it first'; exit 2 }
Add-Type -TypeDefinition @"
using System; using System.Diagnostics; using System.Runtime.InteropServices; using System.Threading;
public static class Sweep {
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern IntPtr FindWindow(string c, string t);
  [DllImport("user32.dll")] static extern bool PostMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
  [DllImport("kernel32.dll")] public static extern bool QueryProcessCycleTime(IntPtr h, out ulong c);
  [DllImport("winmm.dll")] static extern uint timeBeginPeriod(uint p);
  [DllImport("winmm.dll")] static extern uint timeEndPeriod(uint p);
  static void To(int x) { PostMessage(FindWindow("MacShellWindow", "mac-shell main"), 0x8002, (IntPtr)10, (IntPtr)x); }
  public static void Run(int from, int to, int sweeps) {
    timeBeginPeriod(1); var sw = Stopwatch.StartNew(); int n = 0;
    for (int s = 0; s < sweeps; s++) for (int i = 0; i <= 125; i++) {       // one second from one end to the other
      double p = (1 - Math.Cos(Math.PI * i / 125)) / 2; if (s % 2 == 1) p = 1 - p;
      To((int)(from + (to - from) * p));
      n++; while (sw.Elapsed.TotalMilliseconds < n * 8) Thread.Sleep(1);
    }
    To(-1); timeEndPeriod(1);
  }
}
"@
$dir = Join-Path ([IO.Path]::GetTempPath()) "mac-shell-smooth-$(Get-Date -Format yyyyMMddHHmmss)"
New-Item -ItemType Directory $dir | Out-Null
$pins = Join-Path $env:USERPROFILE '.config\mac-shell\pins.txt'
if (Test-Path $pins) { Copy-Item $pins $dir }  # the same icons as in daily use
$env:MAC_SHELL_CONFIG = $dir; $env:MAC_SHELL_TRACE = '1'
try {
    Start-Process $Exe; Start-Sleep 5
    $p = Get-Process mac-shell | Sort-Object StartTime | Select-Object -Last 1
    $mhz = (Get-CimInstance Win32_Processor).MaxClockSpeed; $a = $b = [uint64]0
    [void][Sweep]::QueryProcessCycleTime($p.Handle, [ref]$a); $t = [Diagnostics.Stopwatch]::StartNew()
    [Sweep]::Run(440, 1480, $Sweeps); $ms = $t.ElapsedMilliseconds
    [void][Sweep]::QueryProcessCycleTime($p.Handle, [ref]$b); Start-Sleep -Milliseconds 600
} finally { & $Exe quit; Start-Sleep 2 }
$all = @(Import-Csv "$dir\frames.csv")
$f = @($all | Where-Object what -eq 'frame' | ForEach-Object { [pscustomobject]@{ At = [double]$_.at_ms; Took = [double]$_.took_ms; X = [double]$_.mouse } })
if ($Keep) { Copy-Item "$dir\frames.csv" $Keep }
$first = [double]($all | Where-Object what -eq 'sweep' | Select-Object -First 1).at_ms; $f = @($f | Where-Object { $_.At -ge $first -and $_.At -le $first + $ms })
$gap = @(for ($i = 1; $i -lt $f.Count; $i++) { $f[$i].At - $f[$i - 1].At }) | Sort-Object
$took = @($f.Took) | Sort-Object
function At($v, $q) { $v[[math]::Min($v.Count - 1, [int]($v.Count * $q))] }
"{0} frames in {1:n1} s = {2:n0} per second" -f $f.Count, ($ms / 1000), ($f.Count * 1000 / $ms)
"time between frames: middle {0:n1} ms, slowest 5% over {1:n1} ms, worst {2:n1} ms" -f (At $gap 0.5), (At $gap 0.95), $gap[-1]
"drawing one frame:   middle {0:n2} ms, slowest 5% over {1:n2} ms, worst {2:n1} ms" -f (At $took 0.5), (At $took 0.95), $took[-1]
"cpu while sweeping:  {0:n0}% of one core" -f (100 * ($b - $a) / ($mhz * 1000) / $ms)
$all | Where-Object { $_.what -notin 'frame', 'sweep', 'last icon' -and [double]$_.at_ms -ge $first -and [double]$_.at_ms -le $first + $ms } | Group-Object what | ForEach-Object {
    $v = @($_.Group | ForEach-Object { [double]$_.took_ms }) | Sort-Object; "  {0,-8} {1,4} times, middle {2:n2} ms, worst {3:n1} ms" -f $_.Name, $v.Count, (At $v 0.5), $v[-1] }
# While the dock is fully grown, the last icon may only glide against the mouse. Frames come in pairs: position, then mouse.
$last = $null; $was = $null; $jump = 0.0; $where = 0; $back = 0; $n = 0
foreach ($r in $all) {
    if ([double]$r.at_ms -lt $first + 200 -or [double]$r.at_ms -gt $first + $ms - 100) { continue }
    if ($r.what -eq 'last icon') { $pos = [double]$r.mouse } elseif ($r.what -eq 'frame') {
        $m = [double]$r.mouse; if ($null -ne $last) { $n++; $d = $pos - $last; $dm = $m - $was
            if ([math]::Abs($d) -gt $jump) { $jump = [math]::Abs($d); $where = $m; $by = $dm }; if ($d * $dm -gt 0.3) { $back++ } }
        $last = $pos; $was = $m } }
"last icon: largest move between two frames {0:n1} pixels (mouse moved {1:n1}, at x={2:n0}); {3} of {4} frames in the wrong direction" -f $jump, [math]::Abs($by), $where, $back, $n
