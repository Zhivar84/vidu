param(
    [Parameter(Mandatory = $true)][string]$ExePath,
    [string[]]$AppArgs = @(),
    [string]$Label = "vidu-native",
    [string]$Scenario = "idle",
    [int]$Runs = 3,
    [int]$WarmupSecs = 5,
    [int]$SampleSecs = 20,
    [string]$OutCsv = "docs/evidence/raw/bench.csv"
)

$ErrorActionPreference = "Stop"
$csvDir = Split-Path -Parent $OutCsv
if ($csvDir -and -not (Test-Path $csvDir)) {
    New-Item -ItemType Directory -Force -Path $csvDir | Out-Null
}
if (-not (Test-Path $OutCsv)) {
    Set-Content -Path $OutCsv -Value "label,scenario,run,sample_sec,private_mib,working_set_mib,child_count" -Encoding ASCII
}

function Get-TreeMemory([int]$RootPid) {
    $all = Get-CimInstance Win32_Process | Select-Object ProcessId, ParentProcessId
    $pids = New-Object System.Collections.Generic.HashSet[int]
    $queue = New-Object System.Collections.Generic.Queue[int]
    [void]$pids.Add($RootPid)
    $queue.Enqueue($RootPid)
    while ($queue.Count -gt 0) {
        $cur = $queue.Dequeue()
        foreach ($p in $all) {
            if ($p.ParentProcessId -eq $cur -and $pids.Add([int]$p.ProcessId)) {
                $queue.Enqueue([int]$p.ProcessId)
            }
        }
    }
    $priv = 0L
    $ws = 0L
    foreach ($id in $pids) {
        $proc = Get-Process -Id $id -ErrorAction SilentlyContinue
        if ($proc) {
            $priv += $proc.PrivateMemorySize64
            $ws += $proc.WorkingSet64
        }
    }
    return [pscustomobject]@{
        PrivateMiB = [math]::Round($priv / 1MB, 2)
        WorkingSetMiB = [math]::Round($ws / 1MB, 2)
        ChildCount = ($pids.Count - 1)
    }
}

$p95PrivList = @()
$p95WsList = @()

for ($run = 1; $run -le $Runs; $run++) {
    Write-Host "[$Label | $Scenario] Run $run/$Runs starting..."
    $proc = if ($AppArgs -and $AppArgs.Count -gt 0) {
        Start-Process -FilePath $ExePath -ArgumentList $AppArgs -PassThru
    } else {
        Start-Process -FilePath $ExePath -PassThru
    }
    Start-Sleep -Seconds $WarmupSecs

    $privSamples = @()
    $wsSamples = @()
    for ($s = 1; $s -le $SampleSecs; $s++) {
        if ($proc.HasExited) {
            Write-Warning "Process exited early at sample $s"
            break
        }
        $m = Get-TreeMemory -RootPid $proc.Id
        $privSamples += $m.PrivateMiB
        $wsSamples += $m.WorkingSetMiB
        Add-Content -Path $OutCsv -Value "$Label,$Scenario,$run,$s,$($m.PrivateMiB),$($m.WorkingSetMiB),$($m.ChildCount)"
        Start-Sleep -Seconds 1
    }

    if (-not $proc.HasExited) {
        $proc.CloseMainWindow() | Out-Null
        if (-not $proc.WaitForExit(3000)) {
            Stop-Process -Id $proc.Id -Force -ErrorAction SilentlyContinue
        }
    }

    if ($privSamples.Count -gt 0) {
        $sortedP = $privSamples | Sort-Object
        $sortedW = $wsSamples | Sort-Object
        $idx95 = [math]::Min($sortedP.Count - 1, [math]::Floor($sortedP.Count * 0.95))
        $idxMed = [math]::Floor($sortedP.Count / 2)
        $p95PrivList += $sortedP[$idx95]
        $p95WsList += $sortedW[$idx95]
        Write-Host ("  Run {0}: Private med={1} MiB, p95={2} MiB, max={3} MiB | WS med={4} MiB, p95={5} MiB" -f `
            $run, $sortedP[$idxMed], $sortedP[$idx95], $sortedP[-1], $sortedW[$idxMed], $sortedW[$idx95])
    }
}

if ($p95PrivList.Count -gt 0) {
    $mp = ($p95PrivList | Sort-Object)[[math]::Floor($p95PrivList.Count / 2)]
    $mw = ($p95WsList | Sort-Object)[[math]::Floor($p95WsList.Count / 2)]
    Write-Host "SUMMARY [$Label | $Scenario]: median-of-p95 Private=$mp MiB | WS=$mw MiB"
}
