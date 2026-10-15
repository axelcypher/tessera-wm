# Reviewer probe, phase 7 attempt 4: a real Restart Manager shutdown against the hidden
# end-session window of tessera-settings (`session_end::watch`) when the UI thread refuses
# *after* the installer was told yes (P7v3-N1 fix: `close_requests` checks again). Without an
# MSI and without starting any Tessera program; only this script's own test process is shut down.
#
# Needs `review-tests/phase-7-attempt-4-settings.rs` as `crates/settings/tests/review_p7a4.rs`,
# built with `cargo test -p tessera-settings --test review_p7a4 --no-run`.
# Usage: ./review-tests/phase-7-attempt-4-rm.ps1 -TestExe <target\debug\deps\review_p7a4-*.exe> -Mode late|late-save
#
# The test binary (test `rm_probe_late`) holds a temp file open and runs the hidden window. This
# script registers that file with a Restart Manager session, lists the affected processes and
# calls RmShutdown (never forced) only if the test binary is the only one.
param(
    [Parameter(Mandatory = $true)] [string] $TestExe,
    [ValidateSet('late', 'late-save')] [string] $Mode = 'late'
)
$ErrorActionPreference = 'Stop'

Add-Type -TypeDefinition @'
using System; using System.Runtime.InteropServices; using System.Text;
public static class Rm4 {
  [StructLayout(LayoutKind.Sequential)] public struct UNIQUE { public uint Pid; public System.Runtime.InteropServices.ComTypes.FILETIME Start; }
  [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)] public struct INFO {
    public UNIQUE Process;
    [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 256)] public string AppName;
    [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 64)] public string ServiceName;
    public int AppType; public uint AppStatus; public uint SessionId; [MarshalAs(UnmanagedType.Bool)] public bool Restartable;
  }
  [DllImport("rstrtmgr.dll", CharSet = CharSet.Unicode)] public static extern int RmStartSession(out uint h, int flags, StringBuilder key);
  [DllImport("rstrtmgr.dll")] public static extern int RmEndSession(uint h);
  [DllImport("rstrtmgr.dll", CharSet = CharSet.Unicode)] public static extern int RmRegisterResources(uint h, uint nFiles, string[] files, uint nApps, UNIQUE[] apps, uint nSvc, string[] svc);
  [DllImport("rstrtmgr.dll")] public static extern int RmGetList(uint h, out uint needed, ref uint n, [In, Out] INFO[] apps, ref uint reasons);
  [DllImport("rstrtmgr.dll")] public static extern int RmShutdown(uint h, uint flags, IntPtr status);
}
'@

$dir = Join-Path $env:TEMP ("tessera-review-rm4-" + [guid]::NewGuid().ToString('N').Substring(0, 8))
New-Item -ItemType Directory -Path $dir | Out-Null
$psi = New-Object System.Diagnostics.ProcessStartInfo
$psi.FileName = (Resolve-Path $TestExe).Path
$psi.Arguments = 'rm_probe_late --ignored --exact --nocapture --test-threads=1'
$psi.UseShellExecute = $false
$psi.CreateNoWindow = $true
$psi.EnvironmentVariables['REVIEW_RM_DIR'] = $dir
$psi.EnvironmentVariables['REVIEW_RM_MODE'] = $Mode
$child = [System.Diagnostics.Process]::Start($psi)
try {
    $deadline = (Get-Date).AddSeconds(20)
    while (-not (Test-Path "$dir\ready")) {
        if ((Get-Date) -gt $deadline -or $child.HasExited) { throw "probe not ready" }
        Start-Sleep -Milliseconds 50
    }
    "probe pid $($child.Id), mode: $Mode"
    $key = New-Object System.Text.StringBuilder 64
    $h = 0
    if ([Rm4]::RmStartSession([ref]$h, 0, $key) -ne 0) { throw "RmStartSession" }
    try {
        if ([Rm4]::RmRegisterResources($h, 1, @("$dir\held.bin"), 0, $null, 0, $null) -ne 0) { throw "RmRegisterResources" }
        $needed = 0; $n = 10; $reasons = 0
        $apps = New-Object Rm4+INFO[] 10
        $r = [Rm4]::RmGetList($h, [ref]$needed, [ref]$n, $apps, [ref]$reasons)
        "RmGetList: $r, $n process(es)"
        if ($n -ne 1 -or $apps[0].Process.Pid -ne $child.Id) { throw "other processes use the file; not shutting down" }
        $sw = [System.Diagnostics.Stopwatch]::StartNew()
        $r = [Rm4]::RmShutdown($h, 0, [IntPtr]::Zero)
        "RmShutdown: $r after $($sw.ElapsedMilliseconds) ms (0 = ok, 351 = ERROR_FAIL_SHUTDOWN)"
        "probe exited during RmShutdown: $($child.HasExited)"
    } finally {
        [void][Rm4]::RmEndSession($h)
    }
    Start-Sleep -Seconds 12
    foreach ($m in 'ui-refused', 'saved', 'refused', 'timeout') {
        if (Test-Path "$dir\$m") { "marker ${m}: $(Get-Content "$dir\$m")" }
    }
    if ($child.HasExited) { "probe exited with $($child.ExitCode)" } else { "probe still running 12 s after RmShutdown" }
} finally {
    if (-not $child.HasExited) { $child.Kill() }
    Remove-Item -Recurse -Force $dir -ErrorAction SilentlyContinue
}
