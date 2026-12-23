<#
.SYNOPSIS
    Downloads the latest official mpv-winbuild-cmake libmpv dev package and places
    `libmpv-2.dll` next to Vidu's release binaries so universal playback activates.
#>
param(
    [string]$OutDir = "target\release"
)

$ErrorActionPreference = "Stop"

Write-Host "Querying latest shinchiro/mpv-winbuild-cmake release..."
$release = Invoke-RestMethod -Uri "https://api.github.com/repos/shinchiro/mpv-winbuild-cmake/releases/latest" -Headers @{ "User-Agent" = "vidu-setup" }
$asset = $release.assets | Where-Object { $_.name -match '^mpv-dev-x86_64-.*\.7z$' -and $_.name -notmatch 'v3' } | Select-Object -First 1

if (-not $asset) {
    throw "Could not find mpv-dev-x86_64 archive in latest release."
}

$tmpDir = Join-Path $env:TEMP "vidu-libmpv-setup"
New-Item -ItemType Directory -Force -Path $tmpDir | Out-Null
$archive = Join-Path $tmpDir $asset.name

Write-Host "Downloading $($asset.name) ($([math]::Round($asset.size / 1MB, 1)) MB)..."
Invoke-WebRequest -Uri $asset.browser_download_url -OutFile $archive

$extractDir = Join-Path $tmpDir "extracted"
if (Test-Path $extractDir) { Remove-Item -Recurse -Force $extractDir }
New-Item -ItemType Directory -Force -Path $extractDir | Out-Null

$7z = Get-Command 7z -ErrorAction SilentlyContinue
if (-not $7z) {
    foreach ($candidate in @("C:\Program Files\7-Zip\7z.exe", "C:\Program Files (x86)\7-Zip\7z.exe")) {
        if (Test-Path $candidate) { $7z = @{ Source = $candidate }; break }
    }
}

if ($7z) {
    Write-Host "Extracting with 7-Zip..."
    & $7z.Source x $archive "-o$extractDir" -y | Out-Null
} elseif (Get-Command tar -ErrorAction SilentlyContinue) {
    Write-Host "Extracting with built-in tar.exe..."
    & tar.exe -xf $archive -C $extractDir
    if ($LASTEXITCODE -ne 0) {
        throw "tar.exe failed to extract '$archive' (exit code $LASTEXITCODE). Install 7-Zip and retry."
    }
} else {
    Write-Warning "Neither 7-Zip nor tar.exe found. Extract '$archive' manually and copy libmpv-2.dll to '$OutDir'."
    exit 0
}

$dll = Get-ChildItem -Path $extractDir -Recurse -Filter "libmpv-2.dll" | Select-Object -First 1
if (-not $dll) {
    throw "libmpv-2.dll was not found inside the extracted archive."
}

New-Item -ItemType Directory -Force -Path $OutDir | Out-Null
Copy-Item $dll.FullName -Destination (Join-Path $OutDir "libmpv-2.dll") -Force
Write-Host "Installed libmpv-2.dll -> $(Join-Path $OutDir 'libmpv-2.dll')" -ForegroundColor Green
