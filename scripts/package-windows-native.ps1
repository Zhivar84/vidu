param(
    [string]$Version = "0.3.2",
    [string]$OutDir = "dist",
    [switch]$RequireInstaller,
    [switch]$SkipBuild
)

$ErrorActionPreference = "Stop"

# Pinned FFmpeg 8.1.4 LGPL shared archive (verified SHA-256).
$FfmpegUrl = "https://github.com/FFmpeg-Builds/FFmpeg-Builds/releases/download/autobuild-2026-12-23-12-40/ffmpeg-n8.1.4-43-gfc652537fd-win64-lgpl-shared-8.1.zip"
$FfmpegArchiveName = "ffmpeg-n8.1.4-43-gfc652537fd-win64-lgpl-shared-8.1.zip"
$FfmpegSha256 = "046d88b422db18a2cc5b6dc965f2efbaba7d199227bf2ed190b619654f4ddfc7"
$RequiredDlls = @(
    "avutil-60.dll",
    "swresample-6.dll",
    "swscale-9.dll",
    "avcodec-62.dll",
    "avformat-62.dll"
)

$Root = (Resolve-Path (Join-Path $PSScriptRoot "..")).Path
$ThirdParty = Join-Path $Root "third_party\ffmpeg-win64"
$ArchivePath = Join-Path $ThirdParty $FfmpegArchiveName
$DistPath = Join-Path $Root $OutDir
$NativeStage = Join-Path $DistPath "vidu-native-stage"
$PortableStage = Join-Path $DistPath "vidu-portable-stage"
$PortableZip = Join-Path $DistPath "Vidu-$Version-Portable-x64.zip"
$SetupExe = Join-Path $DistPath "Vidu-$Version-Setup-x64.exe"
$ChecksumsFile = Join-Path $DistPath "SHA256SUMS.txt"

New-Item -ItemType Directory -Force -Path $ThirdParty, $DistPath | Out-Null

# Locate or download pinned FFmpeg 8.1.4 LGPL shared DLLs.
$ExtractedBin = Get-ChildItem -Path $ThirdParty -Directory -ErrorAction SilentlyContinue |
    ForEach-Object { Join-Path $_.FullName "bin" } |
    Where-Object { Test-Path (Join-Path $_ "avcodec-62.dll") } |
    Select-Object -First 1

if (-not $ExtractedBin) {
    if (-not (Test-Path $ArchivePath)) {
        Write-Host "Downloading pinned FFmpeg 8.1.4 LGPL shared archive..."
        Invoke-WebRequest -Uri $FfmpegUrl -OutFile $ArchivePath -UseBasicParsing
    }
    $ActualHash = (Get-FileHash -Path $ArchivePath -Algorithm SHA256).Hash.ToLowerInvariant()
    if ($ActualHash -ne $FfmpegSha256) {
        throw "FFmpeg archive SHA-256 mismatch! Expected $FfmpegSha256, got $ActualHash"
    }
    Write-Host "Verified FFmpeg SHA-256: $ActualHash"
    Expand-Archive -Path $ArchivePath -DestinationPath $ThirdParty -Force
    $ExtractedBin = Get-ChildItem -Path $ThirdParty -Directory |
        ForEach-Object { Join-Path $_.FullName "bin" } |
        Where-Object { Test-Path (Join-Path $_ "avcodec-62.dll") } |
        Select-Object -First 1
}

if (-not $ExtractedBin) {
    throw "Could not find extracted FFmpeg bin directory under $ThirdParty"
}

if (-not $SkipBuild) {
    Write-Host "Building vidu-desktop (release, native-only, no libmpv)..."
    cargo build -p vidu-desktop --release --locked --no-default-features --features native
    if ($LASTEXITCODE -ne 0) {
        throw "cargo build failed with exit code $LASTEXITCODE"
    }
}

$ExeSrc = Join-Path $Root "target\release\vidu-desktop.exe"
if (-not (Test-Path $ExeSrc)) {
    throw "Missing built binary: $ExeSrc"
}

# Clean staging folders strictly so zero stale libmpv/CLI files ever leak in.
if (Test-Path $NativeStage) { Remove-Item -Recurse -Force $NativeStage }
if (Test-Path $PortableStage) { Remove-Item -Recurse -Force $PortableStage }
New-Item -ItemType Directory -Force -Path $NativeStage, $PortableStage | Out-Null

Copy-Item $ExeSrc $NativeStage -Force
foreach ($dll in $RequiredDlls) {
    $src = Join-Path $ExtractedBin $dll
    if (-not (Test-Path $src)) {
        throw "Missing required FFmpeg DLL: $src"
    }
    Copy-Item $src $NativeStage -Force
}
Copy-Item (Join-Path $Root "LICENSE") $NativeStage -Force
Copy-Item (Join-Path $Root "THIRD_PARTY_NOTICES.txt") $NativeStage -Force

# Guardrail: forbid any mpv/libmpv/ffmpeg.exe/vidu-cli inside the end-user package.
$Forbidden = Get-ChildItem $NativeStage | Where-Object {
    $_.Name -match '^(libmpv|mpv\.exe|ffmpeg\.exe|ffplay\.exe|ffprobe\.exe|vidu-cli|vidu\.h|vidu_ffi)'
}
if ($Forbidden) {
    throw "Forbidden binaries leaked into native stage: $($Forbidden.Name -join ', ')"
}

# Portable folder = exact native stage + `vidu.portable` marker (stores config.toml beside exe).
Copy-Item (Join-Path $NativeStage "*") $PortableStage -Force
Set-Content -Path (Join-Path $PortableStage "vidu.portable") -Value "portable=true" -Encoding ASCII

if (Test-Path $PortableZip) { Remove-Item -Force $PortableZip }
Compress-Archive -Path (Join-Path $PortableStage "*") -DestinationPath $PortableZip -Force
Write-Host "Created portable package: $PortableZip ($((Get-Item $PortableZip).Length) bytes)"

# Build Inno Setup installer when ISCC.exe is installed.
$isccCmd = Get-Command iscc -ErrorAction SilentlyContinue
$isccPath = if ($isccCmd) { $isccCmd.Source } elseif (Test-Path "C:\Program Files (x86)\Inno Setup 6\ISCC.exe") { "C:\Program Files (x86)\Inno Setup 6\ISCC.exe" } else { $null }

if ($isccPath) {
    Write-Host "Building installer via $isccPath..."
    & $isccPath "/DAppVersion=$Version" (Join-Path $Root "packaging\windows\vidu.iss")
    if ($LASTEXITCODE -ne 0) {
        throw "Inno Setup failed with exit code $LASTEXITCODE"
    }
    Write-Host "Created installer: $SetupExe ($((Get-Item $SetupExe).Length) bytes)"
} elseif ($RequireInstaller) {
    throw "Inno Setup (ISCC.exe) not found, cannot build $SetupExe"
} else {
    Write-Warning "ISCC.exe not installed locally; skipped Setup.exe (will be built in CI)."
}

# Write SHA256SUMS.txt for all produced end-user deliverables.
$lines = @()
foreach ($artifact in @($PortableZip, $SetupExe)) {
    if (Test-Path $artifact) {
        $h = (Get-FileHash -Path $artifact -Algorithm SHA256).Hash.ToLowerInvariant()
        $name = Split-Path -Leaf $artifact
        $lines += "$h  $name"
    }
}
[System.IO.File]::WriteAllLines($ChecksumsFile, $lines, (New-Object System.Text.UTF8Encoding($false)))
Write-Host "Wrote checksums to $ChecksumsFile"
$lines | ForEach-Object { Write-Host "  $_" }
