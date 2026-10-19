#!/bin/sh
# build-ohos-linux.sh — build openjiuwen-napi as a real OHOS (HarmonyOS) .so on a
# Linux host. The Linux counterpart to dist.ps1's cargo step.
#
#   crates/bindings/napi/build-ohos-linux.sh [extra cargo args...]
#
# Produces target/aarch64-unknown-linux-ohos/release/libjiuwenrust_napi.so.
#
# Prereqs:
#   1. rustup target add aarch64-unknown-linux-ohos
#   2. An OpenHarmony public SDK (only the `native/` component is needed), from
#      repo.huaweicloud.com/openharmony/os/6.1-LTS/ohos-sdk-windows_linux-public.tar.gz
#      DevEco Studio is NOT required on Linux.
#
# The SDK location is taken from $OHOS_NDK, defaulting to $HOME/ohos-sdk-6.1-lts/native.
# Nothing is hard-coded to one user's home directory; set OHOS_NDK if yours differs:
#
#   export OHOS_NDK="$HOME/ohos-sdk-6.1-lts/native"
#
# Why a script at all: Cargo config values undergo no `~`/`$VAR` expansion, so the
# toolchain paths cannot live in .cargo/config.ohos-linux.toml portably. Here they
# are computed from $HOME and exported as PATH — that file then names every tool
# bare and stays developer-independent.

set -eu

here=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
root=$(CDPATH= cd -- "$here/../../.." && pwd)

ndk=${OHOS_NDK:-$HOME/ohos-sdk-6.1-lts/native}
if [ ! -x "$ndk/llvm/bin/aarch64-unknown-linux-ohos-clang" ]; then
    cat >&2 <<EOF
build-ohos-linux.sh: OHOS NDK not found at
    $ndk
Point OHOS_NDK at the SDK's native/ directory, e.g.

    export OHOS_NDK=\$HOME/ohos-sdk-6.1-lts/native
EOF
    exit 1
fi

# The NDK's own clang wrapper injects -target/--sysroot/-D__MUSL__ and works
# natively on Linux, so a bare PATH entry is all the config needs.
PATH="$ndk/llvm/bin:$PATH"
export PATH

# Build from the workspace root: Cargo discovers .cargo/config.toml by walking up
# from the CWD, so running inside this crate would pick up the Windows config too.
cd "$root"

exec cargo \
    --config "$here/.cargo/config.ohos-linux.toml" \
    build -p openjiuwen-napi --target aarch64-unknown-linux-ohos --release "$@"
