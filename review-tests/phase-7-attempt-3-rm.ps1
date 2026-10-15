# Reviewer probe, phase 7 attempt 3: a real Restart Manager shutdown against the hidden
# end-session window of tessera-settings (`session_end::watch`), without an MSI and without
# starting any Tessera program.
#
# Needs the settings test binary with `review-tests/phase-7-attempt-3-settings.rs` included (see
# its header) and built: `cargo test -p tessera-settings --lib --no-run`.
# Usage: ./review-tests/phase-7-attempt-3-rm.ps1 -TestExe <target\debug\deps\tessera_settings-*.exe> [-Unsaved]
#
# The test binary (test `rm_probe`) holds a temp file open and runs the hidden window. This
# script registers that file with a Restart Manager session, lists the affected processes and
# calls RmShutdown (no force unless -Force) only if the test binary is the only one.
param(
    [Parameter(Mandatory = $true)] [string] $TestExe,
    [switch] $Unsaved,
    # RmForceShutdown, as Windows Installer with MSIRMSHUTDOWN=1.
    [switch] $Force
)
$ErrorActionPreference = 'Stop'

Add-Type -TypeDefinition @'
using System; using System.Runtime.InteropServices; using System.Text;
public static class Rm {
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

$dir = Join-Path $env:TEMP ("tessera-review-rm-" + [guid]::NewGuid().ToString('N').Substring(0, 8))
New-Item -ItemType Directory -Path $dir | Out-Null
$psi = New-Object System.Diagnostics.ProcessStartInfo
$psi.FileName = (Resolve-Path $TestExe).Path
$psi.Arguments = 'ui::hotkeys_page::review_p7a3::rm_probe --ignored --exact --nocapture --test-threads=1'
$psi.UseShellExecute = $false
$psi.CreateNoWindow = $true
$psi.EnvironmentVariables['REVIEW_RM_DIR'] = $dir
$psi.EnvironmentVariables['REVIEW_RM_UNSAVED'] = $(if ($Unsaved) { '1' } else { '0' })
$child = [System.Diagnostics.Process]::Start($psi)
try {
    $deadline = (Get-Date).AddSeconds(20)
    while (-not (Test-Path "$dir\ready")) {
        if ((Get-Date) -gt $deadline -or $child.HasExited) { throw "probe not ready" }
        Start-Sleep -Milliseconds 50
    }
    "probe pid $($child.Id), unsaved: $Unsaved, force: $Force"
    $key = New-Object System.Text.StringBuilder 64
    $h = 0
    if ([Rm]::RmStartSession([ref]$h, 0, $key) -ne 0) { throw "RmStartSession" }
    try {
        if ([Rm]::RmRegisterResources($h, 1, @("$dir\held.bin"), 0, $null, 0, $null) -ne 0) { throw "RmRegisterResources" }
        $needed = 0; $n = 10; $reasons = 0
        $apps = New-Object Rm+INFO[] 10
        $r = [Rm]::RmGetList($h, [ref]$needed, [ref]$n, $apps, [ref]$reasons)
        "RmGetList: $r, $n process(es), reboot reasons $reasons"
        for ($i = 0; $i -lt $n; $i++) {
            # RM_APP_TYPE: 0 unknown, 1 main window, 2 other window, 3 service, 4 Explorer, 5 console, 1000 critical
            "  pid {0} type {1} status {2} restartable {3} name '{4}'" -f $apps[$i].Process.Pid, $apps[$i].AppType, $apps[$i].AppStatus, $apps[$i].Restartable, $apps[$i].AppName
        }
        if ($n -ne 1 -or $apps[0].Process.Pid -ne $child.Id) { throw "other processes use the file; not shutting down" }
        $sw = [System.Diagnostics.Stopwatch]::StartNew()
        $r = [Rm]::RmShutdown($h, $(if ($Force) { 1 } else { 0 }), [IntPtr]::Zero)
        "RmShutdown: $r after $($sw.ElapsedMilliseconds) ms (0 = ok, 0x15F/351 = ERROR_FAIL_SHUTDOWN)"
    } finally {
        [void][Rm]::RmEndSession($h)
    }
    Start-Sleep -Seconds 1
    foreach ($m in 'refused', 'close', 'timeout') {
        if (Test-Path "$dir\$m") { "marker ${m}: $(Get-Content "$dir\$m")" }
    }
    if ($child.HasExited) { "probe exited with $($child.ExitCode)" } else { "probe still running" }
} finally {
    if (-not $child.HasExited) { $child.Kill() }
    Remove-Item -Recurse -Force $dir -ErrorAction SilentlyContinue
}
