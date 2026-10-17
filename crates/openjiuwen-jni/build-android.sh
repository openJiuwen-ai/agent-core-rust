#!/bin/sh
# build-android.sh — build openjiuwen-jni as a real Android (arm64-v8a) .so.
#
#   crates/openjiuwen-jni/build-android.sh [extra cargo args...]
#
# Produces target/aarch64-linux-android/release/libjiuwenrust_jni.so.
#
# Prereqs:
#   1. rustup target add aarch64-linux-android
#   2. The Android NDK (only the toolchain is used — no Android Studio, no Gradle,
#      no SDK, no JDK), from
#      https://dl.google.com/android/repository/android-ndk-r28c-linux.zip
#
# The NDK location is taken from $ANDROID_NDK_HOME, defaulting to
# $HOME/Android/Sdk/ndk/r28c (revision 28.2.13676358). Nothing is hard-coded to one
# user's home directory; set ANDROID_NDK_HOME if yours differs:
#
#   export ANDROID_NDK_HOME="$HOME/Android/Sdk/ndk/r28c"
#
# Why a script at all: Cargo config values undergo no `~`/`$VAR` expansion, so the
# toolchain paths cannot live in .cargo/config.android.toml portably. Here they are
# computed from $HOME and exported as PATH — that file then names every tool bare and
# stays developer-independent. Same contract as
# crates/openjiuwen-napi/build-ohos-linux.sh, the repo's other cross entry point.

set -eu

here=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
root=$(CDPATH= cd -- "$here/../.." && pwd)

ndk=${ANDROID_NDK_HOME:-$HOME/Android/Sdk/ndk/r28c}

# The NDK's bin/ lives under a host-specific prebuilt dir. r28c ships linux-x86_64
# and darwin-x86_64 (the latter is what macOS uses, Intel or Apple Silicon alike).
case "$(uname -s)" in
Linux) host=linux-x86_64 ;;
Darwin) host=darwin-x86_64 ;;
*)
    echo "build-android.sh: unsupported host $(uname -s) — the NDK ships no toolchain for it." >&2
    exit 1
    ;;
esac
bin=$ndk/toolchains/llvm/prebuilt/$host/bin

# aarch64-linux-android26-clang: the API-suffixed wrapper, matching minSdk 26.
if [ ! -x "$bin/aarch64-linux-android26-clang" ]; then
    cat >&2 <<EOF
build-android.sh: Android NDK toolchain not found at
    $bin
Point ANDROID_NDK_HOME at the NDK root, e.g.

    export ANDROID_NDK_HOME=\$HOME/Android/Sdk/ndk/r28c

and make sure it is a complete NDK (r28c used here) rather than a bare SDK.
EOF
    exit 1
fi

PATH="$bin:$PATH"
export PATH

# Some Android-aware build scripts look for these before falling back to heuristics.
# aws-lc-sys only reads them on its CMake path, which aarch64-linux-android does not
# take, but exporting the two names it accepts costs nothing and is what the NDK's
# own documentation tells callers to set.
ANDROID_NDK_HOME=$ndk
ANDROID_NDK_ROOT=$ndk
export ANDROID_NDK_HOME ANDROID_NDK_ROOT

# Build from the workspace root: Cargo discovers .cargo/config.toml by walking up
# from the CWD, so running inside this crate would bypass the workspace's config.
cd "$root"

exec cargo \
    --config "$here/.cargo/config.android.toml" \
    build -p openjiuwen-jni --target aarch64-linux-android --release "$@"
