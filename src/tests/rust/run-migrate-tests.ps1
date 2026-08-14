# Unified migrate-test build & run script (openjiuwen-core migrated tests).
#
# Builds and runs the migrated tests under
#   src/tests/rust/tests/migrate   (workspace 独立测试工程 openjiuwen-tests，
#                                  Cargo 集成测试 target 名：migrate)
#
# Usage (run from src/tests/rust 或仓库根目录)：
#   .\src\tests\rust\run-migrate-tests.ps1                 # build + run all migrated tests
#   .\src\tests\rust\run-migrate-tests.ps1 -Module session # run a single module (see $MODULES)
#   .\src\tests\rust\run-migrate-tests.ps1 -TestName context_engine::  # run tests matching name
#   .\src\tests\rust\run-migrate-tests.ps1 -ListOnly       # print per-module test counts only
#
# Notes:
#   - Requires a Rust toolchain (cargo). First run compiles dependencies.
#   - Exit code: 0 = all pass; non-zero = failure.

[CmdletBinding()]
param(
    [ValidateSet("common","foundation","session","single_agent","graph","operator","controller","sys_operation","context_engine")]
    [string]$Module = "",
    [string]$TestName = "",
    [switch]$ListOnly
)

$ErrorActionPreference = "Stop"
$ROOT = Split-Path -Parent $MyInvocation.MyCommand.Path
Set-Location $ROOT

$CRATE = "openjiuwen-tests"
$MODULES = @("common","foundation","session","single_agent","graph","operator","controller","sys_operation","context_engine")

function Invoke-Cargo {
    param([string]$ArgsLine)
    Write-Host ""
    Write-Host "==> cargo $ArgsLine" -ForegroundColor Cyan
    Invoke-Expression "cargo $ArgsLine"
    if ($LASTEXITCODE -ne 0) {
        Write-Host "cargo failed with exit code $LASTEXITCODE" -ForegroundColor Red
        exit $LASTEXITCODE
    }
}

# Build the test target first to surface compile errors quickly.
Invoke-Cargo "build -p $CRATE --tests"

if ($ListOnly) {
    Write-Host ""
    Write-Host "Migrated test counts per module:" -ForegroundColor Cyan
    foreach ($m in $MODULES) {
        $out = cargo test -p $CRATE --test migrate "migrate::$m" 2>&1 | Select-String "test result"
        $line = ($out.Line -split ":")[1].Trim()
        Write-Host ("  {0,-16}: {1}" -f $m, $line)
    }
    exit 0
}

$filter = "migrate::"
if ($Module -ne "") {
    $filter = "migrate::$Module"
} elseif ($TestName -ne "") {
    $filter = "migrate::$TestName"
}

if ($filter -ne "migrate::") {
    Invoke-Cargo "test -p $CRATE --test migrate $filter"
} else {
    Invoke-Cargo "test -p $CRATE --test migrate"
}

Write-Host ""
Write-Host "All migrated tests passed." -ForegroundColor Green