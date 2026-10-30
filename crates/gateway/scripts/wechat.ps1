param(
    [ValidateSet('Setup','Host')][string]$Mode = 'Setup',
    [string]$ConfigPath,
    [string]$StateDir
)
$ErrorActionPreference = 'Stop'
$config = $null
if ($ConfigPath) { $config = Get-Content -LiteralPath (Resolve-Path -LiteralPath $ConfigPath).Path -Raw | ConvertFrom-Json }
if ($Mode -eq 'Host') {
    if (-not $config -or $config.channels.wechat.enabled -ne $true) {throw 'Set channels.wechat.enabled=true in the local Host config.'}
    foreach ($name in @('MODEL_API_BASE','MODEL_NAME','MODEL_API_KEY')) {
        if ([string]::IsNullOrWhiteSpace([string]$config.$name)) {throw "Fill local configuration field: $name"}
    }
}
if (-not $StateDir) { $StateDir = [string]$config.channels.wechat.state_dir }
if (-not $StateDir) { $StateDir = Join-Path $env:USERPROFILE '.jiuwen-core/wechat/default' }
$StateDir = [IO.Path]::GetFullPath($StateDir)
$names = @('WECHAT_STATE_DIR','WECHAT_INSTANCE_ID','JIUWEN_OWNER','JIUWEN_GATEWAY_FILE','MODEL_API_BASE','MODEL_NAME','MODEL_API_KEY')
$saved = @{}
foreach ($name in $names) { $saved[$name] = [Environment]::GetEnvironmentVariable($name,'Process') }
Push-Location (Resolve-Path (Join-Path $PSScriptRoot '../../..')).Path
try {
    foreach ($name in $names) { [Environment]::SetEnvironmentVariable($name,[NullString]::Value,'Process') }
    $env:WECHAT_STATE_DIR = $StateDir
    $env:WECHAT_INSTANCE_ID = if ($config.channels.wechat.instance_id) { [string]$config.channels.wechat.instance_id } else { 'wechat' }
    $env:JIUWEN_OWNER = if ($config.owner) { [string]$config.owner } else { 'local' }
    $env:JIUWEN_GATEWAY_FILE = Join-Path $StateDir 'cron_jobs.json'
    if ($Mode -eq 'Setup') {
        & cargo run -p openjiuwen-gateway --no-default-features --features wechat --example wechat_setup --locked
    } else {
        foreach ($name in @('MODEL_API_BASE','MODEL_NAME','MODEL_API_KEY')) { [Environment]::SetEnvironmentVariable($name,[string]$config.$name,'Process') }
        & cargo run -p openjiuwen-gateway --no-default-features --features wechat,openai,sqlite --example wechat_host --locked
    }
    if ($LASTEXITCODE -ne 0) {throw 'WeChat process failed. Configuration values were not printed.'}
} finally {
    foreach ($name in $saved.Keys) {
        if ($null -eq $saved[$name]) { [Environment]::SetEnvironmentVariable($name,[NullString]::Value,'Process') }
        else { [Environment]::SetEnvironmentVariable($name,$saved[$name],'Process') }
    }
    Pop-Location
}
