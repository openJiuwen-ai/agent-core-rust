param([Parameter(Mandatory=$true)][string]$ConfigPath, [Parameter(Mandatory=$true)][string]$EvidenceDirectory, [switch]$SendScheduledResult)
$ErrorActionPreference = 'Stop'
$resolvedConfigPath = (Resolve-Path -LiteralPath $ConfigPath).Path
$config = Get-Content -LiteralPath $resolvedConfigPath -Raw | ConvertFrom-Json
$names = @('MODEL_API_BASE','MODEL_NAME','MODEL_API_KEY')
$required = $names
if ($SendScheduledResult) {
    $names += @('FEISHU_APP_ID','FEISHU_APP_SECRET','FEISHU_BINDING_FILE','FEISHU_TEST_CHAT_ID','JIUWEN_OWNER','FEISHU_TENANT_ID','FEISHU_USER_OPEN_ID','FEISHU_RECEIVE_MODE')
    $required += @('FEISHU_APP_ID','FEISHU_APP_SECRET')
}
$saved = @{}
$savedEvidence = $env:JIUWEN_VALIDATION_EVIDENCE_DIR
$savedSend = $env:JIUWEN_ALLOW_FEISHU_SEND
foreach ($name in $required) {
    if ([string]::IsNullOrWhiteSpace([string]$config.$name)) { throw "Missing $name" }
}
New-Item -ItemType Directory -Force -Path $EvidenceDirectory | Out-Null
$resolvedEvidenceDirectory = (Resolve-Path -LiteralPath $EvidenceDirectory).Path
Push-Location (Resolve-Path (Join-Path $PSScriptRoot '../../..')).Path
try {
    foreach ($name in $names) {
        $saved[$name] = [Environment]::GetEnvironmentVariable($name,'Process')
        [Environment]::SetEnvironmentVariable($name,[string]$config.$name,'Process')
    }
    $env:JIUWEN_VALIDATION_EVIDENCE_DIR = $resolvedEvidenceDirectory
    $testName = 'live_model::real_provider_manages_schedules_and_cron_executes_in_isolated_state'
    if ($SendScheduledResult) {
        $env:JIUWEN_ALLOW_FEISHU_SEND = '1'
        if (-not $env:FEISHU_BINDING_FILE) { $env:FEISHU_BINDING_FILE = Join-Path (Split-Path $resolvedConfigPath -Parent) 'feishu_pairing.json' }
        # This probe only sends; it never needs Webhook callback configuration.
        $env:FEISHU_RECEIVE_MODE = 'websocket'
        $testName = 'live_model::real_clock_persisted_cron_delivers_once_and_skips_late_slot'
    }
    & cargo test -p openjiuwen-gateway --features openai,sqlite --locked --test contracts $testName -- --ignored --exact --nocapture
    if ($LASTEXITCODE -ne 0) { throw 'Real model acceptance failed. See test evidence; credentials were not printed.' }
} finally {
    foreach ($name in $saved.Keys) { [Environment]::SetEnvironmentVariable($name,$saved[$name],'Process') }
    $env:JIUWEN_VALIDATION_EVIDENCE_DIR = $savedEvidence
    $env:JIUWEN_ALLOW_FEISHU_SEND = $savedSend
    Pop-Location
}
