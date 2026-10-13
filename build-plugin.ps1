param(
    [switch]$Run
)

$ErrorActionPreference = "Stop"
Set-Location $PSScriptRoot

Write-Host "Building external plugins (release)..."
cargo build --release -p other_ctx -p jiuwen_search -p jiuwen_memory

if ($Run) {
    Write-Host "Running plugin_demo example..."
    cargo run --release -p openjiuwen-core --example plugin_demo -- .
}
