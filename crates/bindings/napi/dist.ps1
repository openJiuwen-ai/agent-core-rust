# dist.ps1 — package openjiuwen-napi as a distributable SDK.
#
# The SDK deliverable is: a cross-compiled cdylib (libjiuwenrust_napi.so) + an
# authoritative ArkTS type surface (index.d.ts), packed into an openjiuwen.har.
#
# Steps:
#   1. cargo cross-compile  -> target/aarch64-unknown-linux-ohos/release/libjiuwenrust_napi.so
#   2. stage the .so into   -> sdk/openjiuwen/libs/arm64-v8a/
#   3. stage index.d.ts into-> sdk/openjiuwen/src/main/cpp/types/libjiuwenrust_napi/  (HAR type surface)
#   4. (optional) assembleHar -> openjiuwen.build/default/outputs/default/openjiuwen.har
#
# Usage (PowerShell, NOT Git Bash — hvigor env vars must reach the node child):
#   & .\dist.ps1                 # build + stage the .so + .d.ts into sdk/ (no HAR)
#   & .\dist.ps1 -Har            # ALSO run hvigor assembleHar (produces openjiuwen.har)
#   & .\dist.ps1 -SkipBuild      # reuse an existing .so (skip cargo)
#
# After -Har, the example consumes the HAR via a `file:` dep in
# examples/demo_napi_hap/entry/oh-package.json5 — re-run `ohpm install` there so
# it picks up the rebuilt .har, then `assembleHap`. The example has NO local
# cpp/types or libs/; the .so + type surface come from the .har. (Its import is
# `import * as jiuwen from 'openjiuwen'` — the HAR's Index.ets re-exports the
# native .so surface EXPLICITLY, not via `export *`, or the fns are undefined at
# runtime.)
#
# Prereqs: rustup target aarch64-unknown-linux-ohos, DevEco Studio installed at
# C:\ProgramFiles\Huawei\DevEcoStudio (paths below are the only place they appear).

param(
    [switch]$Har,         # run hvigor assembleHar after staging
    [switch]$SkipBuild    # don't run cargo; reuse the existing .so
)

$ErrorActionPreference = 'Stop'
$DevEco = 'C:\ProgramFiles\Huawei\DevEcoStudio'
# Forward slashes for the NDK fields that go INTO compiler flags (--sysroot=...);
# Windows accepts them for the exe paths too, and it avoids clang mis-parsing a
# backslash sysroot.
$NDK = 'C:/ProgramFiles/Huawei/DevEcoStudio/sdk/default/openharmony/native'

# Repo paths (relative to this script: crates/bindings/napi/dist.ps1). This is
# a CARGO WORKSPACE, so cargo's shared target/ lives at the repo root (dev-driven,
# no per-member target/), and our .so is NOT under crates/bindings/napi/target/.
$CrateRoot      = Split-Path -Parent $MyInvocation.MyCommand.Path
$WorkspaceRoot  = Split-Path -Parent (Split-Path -Parent (Split-Path -Parent $CrateRoot))
$RepoTarget     = Join-Path $WorkspaceRoot 'target\aarch64-unknown-linux-ohos\release\libjiuwenrust_napi.so'
$SdkSo          = Join-Path $CrateRoot 'sdk\openjiuwen\libs\arm64-v8a\libjiuwenrust_napi.so'
$SdkDts         = Join-Path $CrateRoot 'sdk\openjiuwen\src\main\cpp\types\libjiuwenrust_napi\index.d.ts'
$AuthDts        = Join-Path $CrateRoot 'index.d.ts'

if (-not (Test-Path $AuthDts)) { throw "Authoritative index.d.ts not found: $AuthDts" }

# ── 1. cross-compile ────────────────────────────────────────────────────────
if (-not $SkipBuild) {
    Write-Host "==> cargo build (aarch64-unknown-linux-ohos, release)" -ForegroundColor Cyan
    # For aws-lc-sys (via rustls->aws-lc-rs): cc crate reads plain CC/CXX (no
    # target suffix) + the _aarch64_unknown_linux_ohos-suffixed CFLAGS/CMAKE/
    # NINJA. Must set full paths — PATH lookup for cmake fails in Git Bash.
    $env:CC   = "$NDK\llvm\bin\clang.exe"
    $env:CXX  = "$NDK\llvm\bin\clang++.exe"
    $env:AR   = "$NDK\llvm\bin\llvm-ar.exe"
    $env:AR_aarch64_unknown_linux_ohos = "$NDK\llvm\bin\llvm-ar.exe"
    $env:CFLAGS_aarch64_unknown_linux_ohos   = "-target aarch64-linux-ohos --sysroot=$NDK/sysroot -D__MUSL__"
    $env:CXXFLAGS_aarch64_unknown_linux_ohos = "-target aarch64-linux-ohos --sysroot=$NDK/sysroot -D__MUSL__"
    $env:CMAKE   = "$NDK\build-tools\cmake\bin\cmake.exe"
    $env:CMAKE_aarch64_unknown_linux_ohos = "$NDK\build-tools\cmake\bin\cmake.exe"
    $env:NINJA_aarch64_unknown_linux_ohos = "$NDK\build-tools\cmake\bin\ninja.exe"
    $env:CMAKE_GENERATOR = 'Ninja'

    Push-Location $CrateRoot
    try {
        # --manifest-path pins the member; cargo still writes the .so to the
        # WORKSPACE target/ (see RepoTarget above), not a member-local one.
        cargo build --manifest-path (Join-Path $CrateRoot 'Cargo.toml') -p openjiuwen-napi --target aarch64-unknown-linux-ohos --release
        if ($LASTEXITCODE -ne 0) { throw "cargo build failed (exit $LASTEXITCODE)" }
    } finally { Pop-Location }
}

if (-not (Test-Path $RepoTarget)) { throw "no .so to stage: $RepoTarget (did the build fail?)" }

# ── 2-3. stage ──────────────────────────────────────────────────────────────
Write-Host "==> staging .so + index.d.ts" -ForegroundColor Cyan
New-Item -ItemType Directory -Force -Path (Split-Path $SdkSo) | Out-Null
New-Item -ItemType Directory -Force -Path (Split-Path $SdkDts) | Out-Null
Copy-Item $RepoTarget $SdkSo -Force
Copy-Item $AuthDts $SdkDts -Force
Write-Host "    .so  -> $SdkSo" -ForegroundColor Gray
Write-Host "    .d.ts-> $SdkDts" -ForegroundColor Gray

# ── 4. assembleHar ──────────────────────────────────────────────────────────
if ($Har) {
    Write-Host "==> hvigorw assembleHar" -ForegroundColor Cyan
    $env:DEVECO_SDK_HOME = "$DevEco\sdk"
    $env:JAVA_HOME       = "$DevEco\jbr"
    $env:PATH            = "$env:JAVA_HOME\bin;$env:PATH"

    Push-Location (Join-Path $CrateRoot 'sdk')
    try {
        # --no-daemon is mandatory when driving hvigorw from a script: without it
        # the hvigor daemon stays attached to this process and the script never
        # returns (5 orphan node processes left behind). All manual runs had it;
        # dist.ps1 originally did not -> hung at 120s.
        node "$DevEco\tools\hvigor\bin\hvigorw.js" assembleHar --mode module -p product=default --no-daemon
        if ($LASTEXITCODE -ne 0) { throw "assembleHar failed (exit $LASTEXITCODE)" }
        # NOTE: name this $harOut, NOT $har — PowerShell vars are case-insensitive,
        # so $har collides with the $Har switch param above (assigning a string to a
        # SwitchParameter throws "Cannot convert String to SwitchParameter").
        $harOut = 'openjiuwen\build\default\outputs\default\openjiuwen.har'
        if (Test-Path $harOut) {
            Write-Host "    HAR -> $harOut" -ForegroundColor Green
        } else {
            Write-Host "    WARN: HAR not found at $harOut" -ForegroundColor Yellow
        }
    } finally { Pop-Location }
}

Write-Host "done." -ForegroundColor Green
