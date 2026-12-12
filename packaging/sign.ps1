# Signs files with Authenticode (SHA-256 with an RFC 3161 timestamp) and verifies the result.
# Used by .github/workflows/package.yml (test builds and releases) with the Latinum certificate:
#   LATINUM_SIGN_PFX_BASE64  the code signing certificate with its private key (.pfx), base64
#   LATINUM_SIGN_PASSWORD    its password
#   SIGNING_TIMESTAMP_URL    optional; the timestamp server (default: DigiCert's)
# Usage: ./packaging/sign.ps1 <file> [<file> ...]
#
# The certificate is the self-issued "Latinum" code signing certificate that all Latinum apps
# share (docs/releasing.md, "Code signing"). Only that certificate is accepted: its public part
# is packaging/latinum-codesign.cer, whose thumbprint docs/installation.md must name, so a
# different .pfx in the secrets fails the build instead of shipping files users cannot check
# against the documentation. Windows does not trust a self-issued
# certificate unless the user imports it, so `signtool verify /pa` would fail on the runner;
# every file is checked with Get-AuthenticodeSignature instead (signer thumbprint, an intact
# signature, a timestamp).
param(
    [Parameter(Mandatory = $true, ValueFromRemainingArguments = $true)]
    [string[]] $Files
)
$ErrorActionPreference = 'Stop'

# The Latinum certificate (CN=Latinum); renewing it means replacing the .cer and the thumbprint in
# docs/installation.md.
$publicCertificate = [Security.Cryptography.X509Certificates.X509Certificate2]::new((Join-Path $PSScriptRoot 'latinum-codesign.cer'))
try { $expectedThumbprint = $publicCertificate.Thumbprint } finally { $publicCertificate.Dispose() }
$installation = Join-Path $PSScriptRoot '..\docs\installation.md'
if (-not (Select-String -LiteralPath $installation -SimpleMatch $expectedThumbprint -Quiet)) {
    throw "docs/installation.md does not name the thumbprint of packaging/latinum-codesign.cer ($expectedThumbprint)"
}

if (-not $env:LATINUM_SIGN_PFX_BASE64 -or -not $env:LATINUM_SIGN_PASSWORD) {
    throw 'LATINUM_SIGN_PFX_BASE64 and LATINUM_SIGN_PASSWORD must be set'
}
foreach ($file in $Files) {
    if (-not (Test-Path -LiteralPath $file -PathType Leaf)) { throw "file to sign not found: $file" }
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
    [IO.File]::WriteAllBytes($pfx, [Convert]::FromBase64String($env:LATINUM_SIGN_PFX_BASE64))
    # The certificate in the .pfx must be the Latinum one; only its thumbprint is read here, and
    # the key is loaded without being persisted anywhere (EphemeralKeySet).
    try {
        $flags = [Security.Cryptography.X509Certificates.X509KeyStorageFlags]::EphemeralKeySet
        $certificate = [Security.Cryptography.X509Certificates.X509Certificate2]::new($pfx, $env:LATINUM_SIGN_PASSWORD, $flags)
    } catch {
        throw "cannot open the certificate of LATINUM_SIGN_PFX_BASE64 (wrong password or damaged file): $($_.Exception.Message)"
    }
    try {
        $thumbprint = $certificate.Thumbprint
        $notAfter = $certificate.NotAfter
    } finally {
        $certificate.Dispose()
    }
    if ($thumbprint -ne $expectedThumbprint) {
        throw "the certificate in LATINUM_SIGN_PFX_BASE64 ($thumbprint) is not the Latinum certificate ($expectedThumbprint)"
    }
    if ($notAfter -lt (Get-Date)) { throw "the Latinum certificate expired on $($notAfter.ToString('yyyy-MM-dd'))" }

    # A timestamp server that does not answer gets two more tries; without a timestamp the
    # build fails (the signature would end with the certificate).
    for ($attempt = 1; ; $attempt++) {
        & $signtool.FullName sign /fd SHA256 /td SHA256 /tr $timestamp /f $pfx /p $env:LATINUM_SIGN_PASSWORD `
            /d Tessera /du https://github.com/axelcypher/windowmanager @Files
        if ($LASTEXITCODE -eq 0) { break }
        if ($attempt -ge 3) { throw "signtool sign failed ($LASTEXITCODE)" }
        Write-Warning "signtool sign failed ($LASTEXITCODE), attempt $attempt of 3; trying again"
        Start-Sleep -Seconds (5 * $attempt)
    }
} finally {
    Remove-Item -Force -ErrorAction SilentlyContinue $pfx
}

# Valid where the certificate is trusted (imported into the machine's root and trusted publisher
# stores), UnknownError (untrusted root) where it is not. NotTrusted (the certificate is explicitly
# distrusted, e.g. in the Disallowed store), HashMismatch, NotSigned and the rest fail.
foreach ($file in $Files) {
    $signature = Get-AuthenticodeSignature -LiteralPath $file
    $problem = if (-not $signature.SignerCertificate) { 'is not signed' }
    elseif ($signature.SignerCertificate.Thumbprint -ne $expectedThumbprint) { "is signed by another certificate ($($signature.SignerCertificate.Thumbprint))" }
    elseif (@('Valid', 'UnknownError') -notcontains "$($signature.Status)") { "has no intact signature (status $($signature.Status))" }
    elseif (-not $signature.TimeStamperCertificate) { 'is signed without a timestamp' }
    if ($problem) { throw "$file $problem" }
    "{0}: signed by {1} ({2}), timestamped, status {3}" -f $file, $signature.SignerCertificate.Subject, $expectedThumbprint, $signature.Status
}
