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

$7z = Get-Command 7z -ErrorAction SilentlyContinue
if (-not $7z) {
    Write-Warning "7-Zip ('7z') is not on PATH. Extract '$archive' manually and copy libmpv-2.dll to '$OutDir'."
    exit 0
}

$extractDir = Join-Path $tmpDir "extracted"
if (Test-Path $extractDir) { Remove-Item -Recurse -Force $extractDir }
& $7z.Source x $archive "-o$extractDir" -y | Out-Null

$dll = Get-ChildItem -Path $extractDir -Recurse -Filter "libmpv-2.dll" | Select-Object -First 1
if (-not $dll) {
    throw "libmpv-2.dll was not found inside the extracted archive."
}

New-Item -ItemType Directory -Force -Path $OutDir | Out-Null
Copy-Item $dll.FullName -Destination (Join-Path $OutDir "libmpv-2.dll") -Force
Write-Host "Installed libmpv-2.dll -> $(Join-Path $OutDir 'libmpv-2.dll')" -ForegroundColor Green
