# Measures memory and CPU of a normally running copy: idle first, then with the dock animating.
param([int]$Idle = 30)
$exe = "$PSScriptRoot\..\target\release\mac-shell.exe"
if (Get-Process mac-shell -ErrorAction SilentlyContinue) { 'mac-shell is already running, quit it first'; exit 2 }
Add-Type -Namespace C -Name W -MemberDefinition '[DllImport("kernel32.dll")] public static extern bool QueryProcessCycleTime(IntPtr h, out ulong c);'
$mhz = (Get-CimInstance Win32_Processor).MaxClockSpeed
$env:MAC_SHELL_CONFIG = Join-Path ([IO.Path]::GetTempPath()) "mac-shell-measure-$(Get-Date -Format yyyyMMddHHmmss)"
Start-Process $exe; Start-Sleep 10
$ps = Get-Process mac-shell; $dwm = Get-Process dwm -ErrorAction SilentlyContinue
# Counts processor cycles, because the normal CPU clock only moves in steps of about 16 ms.
function Cpu { $n = 0.0; foreach ($q in $ps) { $c = [uint64]0; [void][C.W]::QueryProcessCycleTime($q.Handle, [ref]$c); $n += $c }; $n / ($mhz * 1000) }
$cores = [Environment]::ProcessorCount
$a = Cpu; $sw = [Diagnostics.Stopwatch]::StartNew(); Start-Sleep $Idle; $ms = $sw.ElapsedMilliseconds; $b = Cpu
$ps | Sort-Object StartTime | ForEach-Object { "{0,-8} private {1,5:n1} MB   working set {2,5:n1} MB   handles {3}" -f $(if ($_.PrivateMemorySize64 -lt 5MB) { 'guard' } else { 'desktop' }), ($_.PrivateMemorySize64 / 1MB), ($_.WorkingSet64 / 1MB), $_.HandleCount }
"idle for {0:n0} s: {1:n1} ms of CPU, {2:n3}% of one core, {3:n4}% of the whole processor" -f ($ms / 1000), ($b - $a), (100 * ($b - $a) / $ms), (100 * ($b - $a) / $ms / $cores)
$a = Cpu; $sw.Restart(); 1..10 | ForEach-Object { & $exe dock-hover ($_ % 5 + 2); Start-Sleep -Milliseconds 250; & $exe dock-hover -1; Start-Sleep -Milliseconds 250 }; $ms = $sw.ElapsedMilliseconds; $b = Cpu
"dock animating for {0:n1} s: {1:n1}% of one core" -f ($ms / 1000), (100 * ($b - $a) / $ms)
"program size: {0:n0} KB" -f ((Get-Item $exe).Length / 1KB)
& $exe quit; Start-Sleep 2; "left running: $(@(Get-Process mac-shell -ErrorAction SilentlyContinue).Count)"
