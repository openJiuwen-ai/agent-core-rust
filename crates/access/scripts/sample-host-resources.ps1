param(
    [Parameter(Mandatory=$true)][int]$ProcessId,
    [Parameter(Mandatory=$true)][string]$StatePath,
    [Parameter(Mandatory=$true)][string]$OutputPath,
    [ValidateRange(1,14400)][int]$DurationSeconds = 300,
    [ValidateRange(1,60)][int]$IntervalSeconds = 15
)
$ErrorActionPreference = 'Stop'
if (Test-Path -LiteralPath $OutputPath) { throw 'Choose a new output file; samples are not overwritten.' }
$sampleProcess = Get-Process -Id $ProcessId
$originalStart = $sampleProcess.StartTime
$timer = [Diagnostics.Stopwatch]::StartNew()
while ($timer.Elapsed.TotalSeconds -lt $DurationSeconds) {
    $sampleProcess = Get-Process -Id $ProcessId -ErrorAction SilentlyContinue
    $isSameProcess = $null -ne $sampleProcess -and $sampleProcess.StartTime -eq $originalStart
    $sample = @{time=(Get-Date).ToString('o'); elapsed_ms=$timer.ElapsedMilliseconds; running=$isSameProcess; pid=$ProcessId}
    if ($isSameProcess) {
        $sample.cpu_seconds = $sampleProcess.CPU
        $sample.working_set = $sampleProcess.WorkingSet64
        $sample.private_bytes = $sampleProcess.PrivateMemorySize64
        $sample.handles = $sampleProcess.HandleCount
        $sample.threads = $sampleProcess.Threads.Count
    }
    try {
        $state = Get-Content -LiteralPath $StatePath -Raw | ConvertFrom-Json
        $work = @($state.work.PSObject.Properties.Value)
        $sample.pending = @($work | Where-Object status -eq 'Pending').Count
        $sample.running_work = @($work | Where-Object status -eq 'Running').Count
        $sample.review_work = @($work | Where-Object status -eq 'NeedsReview').Count
        $sample.state_bytes = (Get-Item -LiteralPath $StatePath).Length
    } catch { $sample.state_read_error = $true }
    $sample | ConvertTo-Json -Compress | Add-Content -LiteralPath $OutputPath -Encoding utf8
    if (-not $isSameProcess) { break }
    $remainingSeconds = $DurationSeconds - $timer.Elapsed.TotalSeconds
    if ($remainingSeconds -gt 0) {
        Start-Sleep -Milliseconds ([int]([Math]::Min($IntervalSeconds,$remainingSeconds)*1000))
    }
}
