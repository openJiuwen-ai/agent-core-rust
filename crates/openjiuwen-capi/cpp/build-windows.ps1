[CmdletBinding()]
param(
    [ValidateSet("Debug", "Release", "RelWithDebInfo", "MinSizeRel")]
    [string]$Configuration = "Release"
)

$ErrorActionPreference = "Stop"
$cmake = Get-Command cmake -ErrorAction SilentlyContinue
if (-not $cmake) {
    $bundled = "C:\Program Files\Huawei\DevEco Studio\sdk\default\openharmony\native\build-tools\cmake\bin\cmake.exe"
    if (Test-Path $bundled) { $env:PATH = "$(Split-Path $bundled);$env:PATH" }
}
$cmake = Get-Command cmake -ErrorAction SilentlyContinue
if (-not $cmake) { throw "CMake is required (Visual Studio CMake or DevEco bundled CMake)." }
$cmakeExe = $cmake.Source
$ctestExe = Join-Path (Split-Path $cmakeExe) "ctest.exe"

# Make the script runnable from an ordinary PowerShell session. CMake's VS
# generator still needs INCLUDE/LIB/PATH from the MSVC developer command
# prompt for compiler detection and linking.
$vsDevCmd = $null
$vsCandidates = @(
    "$env:ProgramFiles\Microsoft Visual Studio\2022\Community\Common7\Tools\VsDevCmd.bat",
    "$env:ProgramFiles\Microsoft Visual Studio\2022\Professional\Common7\Tools\VsDevCmd.bat",
    "$env:ProgramFiles\Microsoft Visual Studio\2022\Enterprise\Common7\Tools\VsDevCmd.bat",
    "${env:ProgramFiles(x86)}\Microsoft Visual Studio\2022\BuildTools\Common7\Tools\VsDevCmd.bat"
)
foreach ($candidate in $vsCandidates) {
    if (Test-Path $candidate) { $vsDevCmd = $candidate; break }
}
if ($vsDevCmd) {
    $devEnv = & cmd.exe /d /s /c "call `"$vsDevCmd`" -arch=x64 -host_arch=x64 && set"
    $seenEnv = New-Object 'System.Collections.Generic.HashSet[string]' ([System.StringComparer]::OrdinalIgnoreCase)
    foreach ($line in $devEnv) {
        if ($line -match '^([^=]+)=(.*)$') {
            $name = $matches[1]
            # cmd.exe may emit both PATH and Path. Environment variable names
            # are case-insensitive on Windows, so importing both breaks
            # MSBuild with a duplicate PATH key.
            if (-not $seenEnv.Add($name)) { continue }
            if ($name -ieq 'PATH') {
                # PowerShell may retain the original `Path` entry while the
                # cmd output uses `PATH`; remove the uppercase alias first so
                # MSBuild does not receive duplicate case variants.
                [Environment]::SetEnvironmentVariable('PATH', $null, 'Process')
                $env:Path = $matches[2]
            } else {
                [Environment]::SetEnvironmentVariable($name, $matches[2], 'Process')
            }
        }
    }
    # VsDevCmd rewrites PATH; retain the CMake distribution selected above.
    $env:Path = "$(Split-Path $cmakeExe);$env:Path"
}
$shim = (Resolve-Path $PSScriptRoot).Path
$repo = (Resolve-Path (Join-Path $shim "..\..\..")).Path

# The public legacy-C++ headers live at the crate top level (include/, flat),
# next to the C ABI's capi_include/.
$shimInclude = Join-Path $repo "crates\openjiuwen-capi\include"
foreach ($header in @("Agent.h", "BaseModel.h", "PromptHook.h", "llm/Message.h", "nlohmann/json.hpp")) {
    if (-not (Test-Path (Join-Path $shimInclude $header))) {
        throw "Missing vendored shim header: include/$header"
    }
}

$cargoConfig = Join-Path $env:TEMP "jiuwen-cargo-mirror.toml"
$cargoArgs = @()
if (Test-Path $cargoConfig) { $cargoArgs = @("--config", $cargoConfig) }
Push-Location $repo
try {
    & cargo @cargoArgs build -p openjiuwen-capi --release
    if ($LASTEXITCODE -ne 0) { throw "cargo build failed ($LASTEXITCODE)" }
} finally { Pop-Location }

# The staticlib (openjiuwen_capi.lib) is linked into the shim DLL, so the
# merged artifact is a single DLL with no openjiuwen_capi.dll to deploy.
$capi = Join-Path $repo "target\release\openjiuwen_capi.lib"
if (-not (Test-Path $capi)) {
    throw "Missing CAPI static library: $capi"
}

$build = Join-Path $shim "build-windows"
if (Test-Path $build) {
    try {
        Remove-Item -LiteralPath $build -Recurse -Force -ErrorAction Stop
    } catch {
        # A cancelled CMake/Ninja probe can leave a child process holding a
        # file in CMakeScratch. Keep the canonical directory and use an
        # isolated one for this run instead of failing during cleanup.
        $build = Join-Path $shim ("build-windows-{0}" -f $PID)
        if (Test-Path $build) { Remove-Item -LiteralPath $build -Recurse -Force }
        Write-Warning "Existing build-windows is locked; using $build"
    }
}
New-Item -ItemType Directory -Path $build | Out-Null

# The VS generator works from a normal PowerShell session and locates the
# installed MSVC toolchain without requiring vcvarsall.bat to be sourced.
& $cmakeExe -S $shim -B $build -G "Visual Studio 17 2022" -A x64 `
    "-DOPENJIUWEN_CAPI_INCLUDE=$(Join-Path $repo 'crates\openjiuwen-capi\capi_include')" `
    "-DOPENJIUWEN_CAPI_LIBRARY=$capi"
if ($LASTEXITCODE -ne 0) { throw "cmake configure failed ($LASTEXITCODE)" }

if ($vsDevCmd) {
    # MSBuild's generated ALL_BUILD dependency graph can race when CMake's
    # --parallel flag is used; serialize the two targets for deterministic
    # DLL/selftest ordering.
    & $cmakeExe --build $build --config $Configuration
} else {
    & $cmakeExe --build $build --config $Configuration --parallel
}
if ($LASTEXITCODE -ne 0) { throw "cmake build failed ($LASTEXITCODE)" }

& $ctestExe --test-dir $build -C $Configuration --output-on-failure
if ($LASTEXITCODE -ne 0) { throw "shim selftest failed ($LASTEXITCODE)" }

Write-Host "Windows shim build and selftest passed: $build"
