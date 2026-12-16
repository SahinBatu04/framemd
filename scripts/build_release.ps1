param(
    [switch]$SkipFrontend,
    [switch]$Sign,
    [string]$CertThumbprint = "",
    [switch]$CopyToRoot
)

$ErrorActionPreference = "Stop"
$RepoRoot = Split-Path -Parent $PSScriptRoot
Set-Location $RepoRoot

$extraPaths = @("$env:USERPROFILE\.cargo\bin")
if (Test-Path "C:\msys64\ucrt64\bin") {
    $extraPaths += "C:\msys64\ucrt64\bin"
}
$env:PATH = ($extraPaths -join ";") + ";$env:PATH"

Write-Host "=== [1/7] Stopping any running FrameMD processes ==="
foreach ($procName in @("FrameMD", "framemd-ui", "framemd-tray", "framemd-service", "PresentMon-2.6.0-x64")) {
    Get-Process -Name $procName -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
}
Start-Sleep -Milliseconds 400

if (-not $SkipFrontend) {
    Write-Host "=== [2/7] Type-checking & building Svelte 5 frontend ==="
    Push-Location (Join-Path $RepoRoot "app")
    try {
        npm run check
        if ($LASTEXITCODE -ne 0) { throw "npm run check failed" }
        npx vite build
        if ($LASTEXITCODE -ne 0) { throw "vite build failed" }
    } finally {
        Pop-Location
    }
}

Write-Host "=== [3/7] Building core release binaries (service, tray, UI) ==="
cargo build --release -p framemd-service -p framemd-tray -p framemd-app
if ($LASTEXITCODE -ne 0) { throw "Release build of core binaries failed" }

$UiBin = Join-Path $RepoRoot "target\release\framemd-ui.exe"
if (-not (Test-Path $UiBin)) {
    $UiBin = Join-Path $RepoRoot "target\release\framemd-app.exe"
}
$SvcBin = Join-Path $RepoRoot "target\release\framemd-service.exe"
$TrayBin = Join-Path $RepoRoot "target\release\framemd-tray.exe"
$ReleaseDir = Join-Path $RepoRoot "release"
New-Item -ItemType Directory -Force -Path $ReleaseDir | Out-Null

if ($Sign) {
    Write-Host "=== [3b/7] Signing inner binaries before embedding into single-file launcher ==="
    $cerOut = Join-Path $ReleaseDir "FrameMD_LocalSigning.cer"
    & (Join-Path $PSScriptRoot "sign_release.ps1") `
        -Files @($UiBin, $SvcBin, $TrayBin) `
        -Thumbprint $CertThumbprint `
        -ExportCerPath $cerOut
    if ($LASTEXITCODE -ne 0) { throw "Inner binary signing failed" }
}

Write-Host "=== [4/7] Building single-file launcher (FrameMD.exe) ==="
# Force launcher rebuild if inner binaries were freshly signed
cargo build --release -p framemd-launcher
if ($LASTEXITCODE -ne 0) { throw "Release build of framemd-launcher failed" }

$LauncherBin = Join-Path $RepoRoot "target\release\framemd-launcher.exe"
$PmBin = Join-Path $RepoRoot "sidecar\PresentMon-2.6.0-x64.exe"
$Wv2Dll = Get-ChildItem -Path (Join-Path $RepoRoot "target\release\build") -Filter "WebView2Loader.dll" -Recurse |
    Where-Object { $_.FullName -match "x64" } | Select-Object -First 1

$ReleaseLauncher = Join-Path $ReleaseDir "FrameMD.exe"
Copy-Item $LauncherBin $ReleaseLauncher -Force
Copy-Item $UiBin (Join-Path $ReleaseDir "framemd-ui.exe") -Force
Copy-Item $SvcBin (Join-Path $ReleaseDir "framemd-service.exe") -Force
Copy-Item $TrayBin (Join-Path $ReleaseDir "framemd-tray.exe") -Force
if ($Wv2Dll) {
    Copy-Item $Wv2Dll.FullName (Join-Path $ReleaseDir "WebView2Loader.dll") -Force
}

if ($Sign) {
    Write-Host "=== [5/7] Signing single-file release/FrameMD.exe ==="
    & (Join-Path $PSScriptRoot "sign_release.ps1") `
        -Files @($ReleaseLauncher) `
        -Thumbprint $CertThumbprint
    if ($LASTEXITCODE -ne 0) { throw "Launcher signing failed" }
}

if ($CopyToRoot) {
    Copy-Item $ReleaseLauncher (Join-Path $RepoRoot "FrameMD.exe") -Force
    Write-Host "Copied one-click executable to: $(Join-Path $RepoRoot 'FrameMD.exe') (gitignored)"
}

Write-Host "=== [6/7] Running PE IAT Anti-Cheat Boundary Audit ==="
$ForbiddenPattern = "ReadProcessMemory|WriteProcessMemory|VirtualAllocEx|CreateRemoteThread|SetWindowsHookEx|WinRing0|RTCore64"
$AuditBins = @(
    $ReleaseLauncher,
    (Join-Path $ReleaseDir "framemd-ui.exe"),
    (Join-Path $ReleaseDir "framemd-service.exe"),
    (Join-Path $ReleaseDir "framemd-tray.exe")
)
$Dumpbin = Get-Command dumpbin.exe -ErrorAction SilentlyContinue
$Objdump = Get-Command objdump.exe -ErrorAction SilentlyContinue
if ($Dumpbin) {
    $Matches = & $Dumpbin.Source /imports $AuditBins | Select-String -Pattern $ForbiddenPattern
    $Count = ($Matches | Measure-Object).Count
    Write-Host "FORBIDDEN_IMPORTS_COUNT: $Count"
    if ($Count -gt 0) {
        $Matches | ForEach-Object { Write-Error $_.Line }
        throw "PE IAT audit failed with $Count forbidden imports!"
    }
} elseif ($Objdump) {
    $Matches = & $Objdump.Source -p $AuditBins | Select-String -Pattern $ForbiddenPattern
    $Count = ($Matches | Measure-Object).Count
    Write-Host "FORBIDDEN_IMPORTS_COUNT: $Count"
    if ($Count -gt 0) {
        $Matches | ForEach-Object { Write-Error $_.Line }
        throw "PE IAT audit failed with $Count forbidden imports!"
    }
} else {
    Write-Warning "Neither dumpbin.exe nor objdump.exe found on PATH; skipping local IAT dump."
}

Write-Host "=== [7/7] Generating release/SHA256SUMS.txt ==="
$HashTargets = @(
    @{ Path = $ReleaseLauncher; Name = "FrameMD.exe" },
    @{ Path = (Join-Path $ReleaseDir "framemd-ui.exe"); Name = "framemd-ui.exe" },
    @{ Path = (Join-Path $ReleaseDir "framemd-service.exe"); Name = "framemd-service.exe" },
    @{ Path = (Join-Path $ReleaseDir "framemd-tray.exe"); Name = "framemd-tray.exe" }
)
if (Test-Path $PmBin) {
    $HashTargets += @{ Path = $PmBin; Name = "sidecar/PresentMon-2.6.0-x64.exe" }
}

$Lines = @()
foreach ($item in $HashTargets) {
    $h = (Get-FileHash -Path $item.Path -Algorithm SHA256).Hash.ToLower()
    $Lines += "$h  $($item.Name)"
}
$ShaPath = Join-Path $ReleaseDir "SHA256SUMS.txt"
Set-Content -Path $ShaPath -Value $Lines -Encoding ascii
Get-Content $ShaPath
Write-Host "Release build complete: $ReleaseLauncher"
