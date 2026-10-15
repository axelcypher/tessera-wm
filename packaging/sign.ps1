# Signs files with Authenticode (SHA-256 with an RFC 3161 timestamp) and verifies the result.
# Used by .github/workflows/release.yml when a certificate is configured:
#   WINDOWS_CERT_PFX       the code signing certificate with its private key (.pfx), base64
#   WINDOWS_CERT_PASSWORD  its password
#   SIGNING_TIMESTAMP_URL  optional; the timestamp server (default: DigiCert's)
# Usage: ./packaging/sign.ps1 <file> [<file> ...]
# A .pfx works only for certificates of an internal CA: publicly trusted code signing
# certificates keep their key in an HSM. What a signing service would take is described in
# docs/releasing.md ("Code signing").
param(
    [Parameter(Mandatory = $true, ValueFromRemainingArguments = $true)]
    [string[]] $Files
)
$ErrorActionPreference = 'Stop'

if (-not $env:WINDOWS_CERT_PFX -or -not $env:WINDOWS_CERT_PASSWORD) {
    throw 'WINDOWS_CERT_PFX and WINDOWS_CERT_PASSWORD must be set'
}
# The newest signtool of the installed Windows SDKs.
$signtool = Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin\*\x64\signtool.exe" |
    Sort-Object { [version]$_.Directory.Parent.Name } |
    Select-Object -Last 1
if (-not $signtool) { throw 'signtool.exe not found (Windows SDK)' }
$timestamp = if ($env:SIGNING_TIMESTAMP_URL) { $env:SIGNING_TIMESTAMP_URL } else { 'http://timestamp.digicert.com' }

$temp = if ($env:RUNNER_TEMP) { $env:RUNNER_TEMP } else { [IO.Path]::GetTempPath() }
$pfx = Join-Path $temp "tessera-signing-$PID.pfx"
try {
    [IO.File]::WriteAllBytes($pfx, [Convert]::FromBase64String($env:WINDOWS_CERT_PFX))
    & $signtool.FullName sign /fd SHA256 /td SHA256 /tr $timestamp /f $pfx /p $env:WINDOWS_CERT_PASSWORD `
        /d Tessera /du https://github.com/axelcypher/windowmanager @Files
    if ($LASTEXITCODE -ne 0) { throw "signtool sign failed ($LASTEXITCODE)" }
} finally {
    Remove-Item -Force -ErrorAction SilentlyContinue $pfx
}
& $signtool.FullName verify /pa /q @Files
if ($LASTEXITCODE -ne 0) { throw "signtool verify failed ($LASTEXITCODE)" }
foreach ($file in $Files) {
    $signature = Get-AuthenticodeSignature $file
    "{0}: {1}, {2}" -f $file, $signature.Status, $signature.SignerCertificate.Subject
}
