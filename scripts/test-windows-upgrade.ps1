# Only for disposable Windows CI runners: install 0.3.1, then upgrade to the local build.
$ErrorActionPreference = 'Stop'
if ($env:GITHUB_ACTIONS -ne 'true' -or $env:VIDU_TEST_RUNNER -ne 'github-hosted') {
    throw 'This integration test requires a hosted GitHub runner.'
}
$root = Join-Path $env:RUNNER_TEMP ("Vidu upgrade " + [guid]::NewGuid())
New-Item $root -ItemType Directory | Out-Null
$base = 'https://github.com/Zhivar84/vidu/releases/download/v0.3.1'
function Get-PreviousAsset($Name, $Digest) {
    $out = Join-Path $root $Name
    Invoke-WebRequest "$base/$Name" -OutFile $out -MaximumRetryCount 3
    if ((Get-FileHash $out).Hash -ne $Digest) { throw "Unexpected 0.3.1 digest for $Name" }
    return $out
}
$oldZip = Get-PreviousAsset 'Vidu-0.3.1-Portable-x64.zip' '58a5cc9317de0e0033bb9e6a2612c2ef193e369ed2187b4dee6f4968adbc3c92'
$oldSetup = Get-PreviousAsset 'Vidu-0.3.1-Setup-x64.exe' '9db343aaaf6645dc0ccdcc7ac20ae3607e1757960271d8abbafb7ea52043fe78'
$expected = (Get-FileHash target/release/vidu-desktop.exe).Hash
$portable = Join-Path $root 'ویدو'
$staging = Join-Path $root 'staging'
Expand-Archive $oldZip $portable
Expand-Archive (Get-ChildItem dist/Vidu-*-Portable-x64.zip).FullName $staging
$helper = Join-Path $root 'helper.exe'
Copy-Item "$portable\vidu-desktop.exe" $helper
Set-Content "$portable\config.toml" 'default_volume = 57'
$run = Start-Process $helper -Wait -PassThru -ArgumentList "--apply-portable-update 0 `"$staging`" `"$portable`" `"$root\backup`" 0"
if ($run.ExitCode -ne 0 -or (Get-FileHash "$portable\vidu-desktop.exe").Hash -ne $expected) { throw 'Portable upgrade failed' }
if (!(Test-Path "$portable\vidu.portable") -or (Get-Content "$portable\config.toml") -ne 'default_volume = 57') { throw 'Portable data lost' }
$dest = Join-Path $env:RUNNER_TEMP 'Vidu Installer Test'
$run = Start-Process $oldSetup -Wait -PassThru -ArgumentList "/VERYSILENT /NORESTART /TASKS=assoc /DIR=`"$dest`""
if ($run.ExitCode -ne 0 -or !(Test-Path "$dest\vidu-desktop.exe")) { throw 'Baseline install failed' }
# The next workflow step runs Setup on top and verifies registration and uninstall.
