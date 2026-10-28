param([Parameter(Mandatory=$true)][string]$ConfigPath, [Parameter(Mandatory=$true)][string]$EvidenceDirectory)
$ErrorActionPreference = 'Stop'
$config = Get-Content -LiteralPath (Resolve-Path -LiteralPath $ConfigPath).Path -Raw | ConvertFrom-Json
$names = @('MODEL_API_BASE','MODEL_NAME','MODEL_API_KEY')
$saved = @{}
$savedEvidence = $env:JIUWEN_VALIDATION_EVIDENCE_DIR
foreach ($name in $names) {
    if ([string]::IsNullOrWhiteSpace([string]$config.$name)) { throw "Missing $name" }
}
New-Item -ItemType Directory -Force -Path $EvidenceDirectory | Out-Null
Push-Location (Resolve-Path (Join-Path $PSScriptRoot '../../..')).Path
try {
    foreach ($name in $names) {
        $saved[$name] = [Environment]::GetEnvironmentVariable($name,'Process')
        [Environment]::SetEnvironmentVariable($name,[string]$config.$name,'Process')
    }
    $env:JIUWEN_VALIDATION_EVIDENCE_DIR = (Resolve-Path -LiteralPath $EvidenceDirectory).Path
    & cargo test -p openjiuwen-access --features openai,sqlite --locked --test contracts live_model::real_provider_manages_schedules_and_cron_executes_in_isolated_state -- --ignored --exact --nocapture
    if ($LASTEXITCODE -ne 0) { throw 'Real model acceptance failed. See test evidence; credentials were not printed.' }
} finally {
    foreach ($name in $saved.Keys) { [Environment]::SetEnvironmentVariable($name,$saved[$name],'Process') }
    $env:JIUWEN_VALIDATION_EVIDENCE_DIR = $savedEvidence
    Pop-Location
}
