$ErrorActionPreference = "Stop"

# Ensure Cargo & MSVC environment are reachable
if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) {
    $env:PATH = "$env:USERPROFILE\.cargo\bin;$env:PATH"
}

Write-Host "==> Running tests..."
cargo test --workspace

Write-Host "==> Building release artifacts (compact low-RAM profile)..."
cargo build --workspace --release

Write-Host "==> Done! Binaries in target\release:"
Get-ChildItem target\release\*.exe, target\release\*.dll | Select-Object Name, Length
Write-Host ""
Write-Host "Other platforms:"
Write-Host "  Linux:   cargo build --workspace --release"
Write-Host "  Android: cargo ndk -t arm64-v8a -t armeabi-v7a -o apps/android/app/src/main/jniLibs build -p vidu-ffi --profile mobile"
Write-Host "  iOS:     cargo build -p vidu-ffi --profile mobile --target aarch64-apple-ios"
