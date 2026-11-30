param(
    [Parameter(Mandatory=$true)][string]$ConfigPath,
    [ValidateSet('Probe','Model','Feishu','Pair','Host')][string]$Mode = 'Probe',
    [switch]$SendTestMessage,
    [string]$ExecutablePath,
    [ValidateRange(1,3600)][int]$HostRunSeconds = 0
)
$ErrorActionPreference = 'Stop'
if ($SendTestMessage -and $Mode -notin @('Probe','Feishu')) { throw 'SendTestMessage requires Probe or Feishu mode.' }
if ($HostRunSeconds -and $Mode -ne 'Host') { throw 'HostRunSeconds requires Host mode.' }
$resolvedConfigPath = (Resolve-Path -LiteralPath $ConfigPath).Path
$config = Get-Content -LiteralPath $resolvedConfigPath -Raw | ConvertFrom-Json
$allowed = @('MODEL_API_BASE','MODEL_NAME','MODEL_API_KEY','FEISHU_APP_ID','FEISHU_APP_SECRET','FEISHU_VERIFICATION_TOKEN','FEISHU_ENCRYPT_KEY','FEISHU_TENANT_ID','FEISHU_USER_OPEN_ID','FEISHU_TEST_CHAT_ID','JIUWEN_OWNER','FEISHU_LISTEN','JIUWEN_GATEWAY_FILE','FEISHU_RECEIVE_MODE','FEISHU_BINDING_FILE','FEISHU_API_BASE')
$required = @()
if ($Mode -in @('Probe','Model','Host')) { $required += @('MODEL_API_BASE','MODEL_NAME','MODEL_API_KEY') }
if ($Mode -in @('Probe','Feishu','Pair','Host')) {
    $required += @('FEISHU_APP_ID','FEISHU_APP_SECRET')
    $receiveMode = [string]$config.FEISHU_RECEIVE_MODE
    if ([string]::IsNullOrWhiteSpace($receiveMode)) { $receiveMode = 'websocket' }
    if ($receiveMode -notin @('websocket','webhook')) { throw 'FEISHU_RECEIVE_MODE must be websocket or webhook.' }
    if ($receiveMode -eq 'webhook') { $required += 'FEISHU_VERIFICATION_TOKEN' }
}
$missing = @($required | Where-Object { [string]::IsNullOrWhiteSpace([string]$config.$_) })
if ($missing.Count) { throw ('Fill these configuration fields: ' + ($missing -join ', ')) }
$saved = @{}
$repoRoot = (Resolve-Path (Join-Path $PSScriptRoot '../../..')).Path
Push-Location $repoRoot
try {
    foreach ($name in $allowed) {
        $saved[$name] = [Environment]::GetEnvironmentVariable($name, 'Process')
        $value = [string]$config.$name
        [Environment]::SetEnvironmentVariable($name, $(if ([string]::IsNullOrWhiteSpace($value)) { $null } else { $value }), 'Process')
    }
    # Accept the previous key while keeping the new name authoritative.
    if (-not $env:JIUWEN_GATEWAY_FILE -and $config.JIUWEN_ACCESS_FILE) {
        $env:JIUWEN_GATEWAY_FILE = [string]$config.JIUWEN_ACCESS_FILE
    }
    # Isolate test schedules from the user's normal runtime state.
    if (-not $env:JIUWEN_GATEWAY_FILE) {
        $env:JIUWEN_GATEWAY_FILE = Join-Path (Split-Path $resolvedConfigPath -Parent) 'state/cron_jobs.json'
    }
    if (-not $env:FEISHU_BINDING_FILE) {
        $env:FEISHU_BINDING_FILE = Join-Path (Split-Path $resolvedConfigPath -Parent) 'feishu_pairing.json'
    }
    $example = switch ($Mode) { 'Host' { 'feishu_host' }; 'Pair' { 'feishu_setup' }; default { 'live_probe' } }
    $cargoArgs = @('run','-p','openjiuwen-gateway','--example',$example,'--features','openai,sqlite','--locked','--')
    if ($Mode -eq 'Model') { $cargoArgs += '--model-only' }
    if ($Mode -eq 'Feishu') { $cargoArgs += '--feishu-only' }
    if ($SendTestMessage) { $cargoArgs += '--send' }
    if ($HostRunSeconds) { $cargoArgs += @('--shutdown-after-seconds', [string]$HostRunSeconds) }
    if ($ExecutablePath) {
        $binary = (Resolve-Path -LiteralPath $ExecutablePath).Path
        $binaryArgs = @()
        if ($Mode -eq 'Model') { $binaryArgs += '--model-only' }
        if ($Mode -eq 'Feishu') { $binaryArgs += '--feishu-only' }
        if ($SendTestMessage) { $binaryArgs += '--send' }
        if ($HostRunSeconds) { $binaryArgs += @('--shutdown-after-seconds', [string]$HostRunSeconds) }
        & $binary @binaryArgs
    } else {
        & cargo @cargoArgs
    }
    if ($LASTEXITCODE -ne 0) { throw "Live validation exited with code $LASTEXITCODE. Configuration values have not been printed." }
} finally {
    foreach ($name in $saved.Keys) { [Environment]::SetEnvironmentVariable($name, $saved[$name], 'Process') }
    Pop-Location
}
