param(
    [Parameter(Mandatory = $true)]
    [string[]]$Files,
    [string]$Thumbprint = "",
    [string]$TimestampUrl = "http://timestamp.digicert.com",
    [string]$ExportCerPath = ""
)

$ErrorActionPreference = "Stop"

function Get-OrCreateLocalCodeSigningCert {
    param([string]$RequestedThumbprint)

    if (-not [string]::IsNullOrWhiteSpace($RequestedThumbprint)) {
        $cert = Get-ChildItem -Path Cert:\CurrentUser\My, Cert:\LocalMachine\My -ErrorAction SilentlyContinue |
            Where-Object { $_.Thumbprint -eq $RequestedThumbprint -and $_.HasPrivateKey } |
            Select-Object -First 1
        if (-not $cert) {
            throw "Code signing certificate with thumbprint '$RequestedThumbprint' was not found."
        }
        return $cert
    }

    $existing = Get-ChildItem -Path Cert:\CurrentUser\My -CodeSigningCert -ErrorAction SilentlyContinue |
        Where-Object { $_.Subject -eq "CN=FrameMD Local Code Signing" -and $_.NotAfter -gt (Get-Date).AddDays(30) } |
        Sort-Object NotAfter -Descending |
        Select-Object -First 1

    if ($existing) {
        return $existing
    }

    Write-Host "Creating local self-signed Authenticode certificate (CN=FrameMD Local Code Signing, RSA 3072, SHA-256)..."
    return New-SelfSignedCertificate `
        -Type CodeSigningCert `
        -Subject "CN=FrameMD Local Code Signing" `
        -FriendlyName "FrameMD Local Code Signing" `
        -KeyAlgorithm RSA `
        -KeyLength 3072 `
        -HashAlgorithm SHA256 `
        -KeyExportPolicy NonExportable `
        -CertStoreLocation "Cert:\CurrentUser\My" `
        -NotAfter (Get-Date).AddYears(3)
}

$cert = Get-OrCreateLocalCodeSigningCert -RequestedThumbprint $Thumbprint
Write-Host "Using certificate: $($cert.Subject) | Thumbprint: $($cert.Thumbprint) | Expires: $($cert.NotAfter.ToString('yyyy-MM-dd'))"

if (-not [string]::IsNullOrWhiteSpace($ExportCerPath)) {
    $cerDir = Split-Path -Parent $ExportCerPath
    if ($cerDir) {
        New-Item -ItemType Directory -Force -Path $cerDir | Out-Null
    }
    Export-Certificate -Cert $cert -FilePath $ExportCerPath -Force | Out-Null
    Write-Host "Exported public certificate (.cer): $ExportCerPath"
}

foreach ($file in $Files) {
    if (-not (Test-Path $file)) {
        throw "File to sign not found: $file"
    }

    $sig = $null
    if (-not [string]::IsNullOrWhiteSpace($TimestampUrl)) {
        try {
            $sig = Set-AuthenticodeSignature -FilePath $file -Certificate $cert -HashAlgorithm SHA256 -TimestampServer $TimestampUrl
        } catch {
            $sig = $null
        }
    }
    if (-not $sig -or $sig.Status -eq "NotSigned" -or $sig.Status -eq "HashMismatch") {
        $sig = Set-AuthenticodeSignature -FilePath $file -Certificate $cert -HashAlgorithm SHA256
    }

    $verify = Get-AuthenticodeSignature -FilePath $file
    if (-not $verify.SignerCertificate) {
        throw "Signing failed for $file (Status=$($verify.Status): $($verify.StatusMessage))"
    }
    if ($verify.Status -eq "HashMismatch" -or $verify.Status -eq "NotSigned") {
        throw "Invalid signature on $file (Status=$($verify.Status): $($verify.StatusMessage))"
    }

    $ts = if ($verify.TimeStamperCertificate) { "Timestamped" } else { "Local (no TSA)" }
    Write-Host "SIGNED: $(Split-Path -Leaf $file) | Status=$($verify.Status) | Algo=$($verify.SignerCertificate.SignatureAlgorithm.FriendlyName) | $ts"
}
