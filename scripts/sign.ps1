<#
.SYNOPSIS
  Code-signs the ArkamonBR executable with signtool.exe (Windows SDK).
.DESCRIPTION
  Two modes:
    -Pfx <file> [-PfxPassword <pwd>]   Sign with a PFX certificate (use a real/EV
                                       certificate for public releases; env vars
                                       SIGN_PFX / SIGN_PFX_PASSWORD are read too).
    (default / -SelfSigned)            Find or create a self-signed code-signing
                                       certificate "CN=ArkamonBR" in CurrentUser\My
                                       and sign with it. The signature is valid
                                       (Authenticode SHA-256) but not trusted by
                                       SmartScreen until the certificate is trusted
                                       or replaced by a public CA certificate.
.PARAMETER Path
  Executable to sign. Defaults to <repo>\ArkamonBR.exe.
.PARAMETER NoTimestamp
  Skip RFC 3161 timestamping (useful offline).
#>
param(
  [string]$Path = "",
  [string]$Pfx = $env:SIGN_PFX,
  [string]$PfxPassword = $env:SIGN_PFX_PASSWORD,
  [switch]$SelfSigned,
  [switch]$NoTimestamp
)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
if (-not $Path) { $Path = Join-Path $root 'ArkamonBR.exe' }
if (-not (Test-Path $Path)) { throw "Executable not found: $Path" }
$Path = (Resolve-Path $Path).Path

$signtool = Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin" -Recurse -Filter signtool.exe -ErrorAction SilentlyContinue |
  Where-Object { $_.FullName -match '\\x64\\' } |
  Sort-Object FullName -Descending | Select-Object -First 1 -ExpandProperty FullName
if (-not $signtool) {
  $signtool = Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin" -Recurse -Filter signtool.exe -ErrorAction SilentlyContinue |
    Select-Object -First 1 -ExpandProperty FullName
}
if (-not $signtool) { throw 'signtool.exe not found. Install the Windows SDK.' }
Write-Host "signtool: $signtool"

$usePfx = $Pfx -and (Test-Path $Pfx)
if ($usePfx) {
  $resolvedPfx = (Resolve-Path $Pfx).Path
  $signArgs = @('sign', '/fd', 'sha256', '/f', $resolvedPfx)
  if ($PfxPassword) { $signArgs += @('/p', $PfxPassword) }
  Write-Host "Signing with PFX certificate: $resolvedPfx"
} else {
  if ($Pfx -and -not $SelfSigned) { throw "PFX not found: $Pfx" }
  $cert = Get-ChildItem Cert:\CurrentUser\My -CodeSigningCert -ErrorAction SilentlyContinue |
    Where-Object { $_.Subject -eq 'CN=ArkamonBR' -and $_.NotAfter -gt (Get-Date).AddDays(30) } |
    Sort-Object NotAfter -Descending | Select-Object -First 1
  if (-not $cert) {
    $cert = New-SelfSignedCertificate -Type CodeSigningCert -Subject 'CN=ArkamonBR' `
      -KeyUsage DigitalSignature -FriendlyName 'ArkamonBR Self-Signed Code Signing' `
      -CertStoreLocation 'Cert:\CurrentUser\My' -NotAfter (Get-Date).AddYears(3)
    Write-Host "Created self-signed certificate: $($cert.Thumbprint)"
  }
  $signArgs = @('sign', '/fd', 'sha256', '/sha1', $cert.Thumbprint)
  Write-Warning 'Using a SELF-SIGNED certificate (Authenticode valid, not trusted by SmartScreen). Pass -Pfx / SIGN_PFX for public releases.'
}
if (-not $NoTimestamp) {
  $signArgs += @('/tr', 'http://timestamp.digicert.com', '/td', 'sha256')
}
$signArgs += $Path
& $signtool @signArgs
if ($LASTEXITCODE -ne 0) { throw "signtool failed with exit code $LASTEXITCODE" }

$sig = Get-AuthenticodeSignature $Path
Write-Host "Signed: $Path"
Write-Host "  Status : $($sig.Status) - $($sig.StatusMessage)"
Write-Host "  Signer : $($sig.SignerCertificate.Subject)"
Write-Host "  Thumb  : $($sig.SignerCertificate.Thumbprint)"