#!/bin/sh
# android-arm64.sh — CI: cross-compile openjiuwen-jni for Android and assert that
# the artifact is loadable on a real device.
#
#   ANDROID_NDK_HOME=<ndk root> scripts/ci/android-arm64.sh
#
# Why this job exists: the Android target is produced by a toolchain no one uses
# locally (the NDK's clang, a different libc), so a break there is invisible in the
# repo until someone builds for a phone — the repo's OHOS cross line rotted for two
# weeks exactly that way. This builds the real .so and re-asserts the three
# device-side requirements on every run:
#
#   1. ELF machine is ARM aarch64
#   2. every PT_LOAD segment is >= 16 KB aligned (16 KB-page devices, Android 15+)
#   3. JNI_OnLoad is exported
#
# (all three: crates/ffi/jni/scripts/android/assert-elf.sh)
#
# It does NOT assemble the AAR: that step builds the Java classes with `mvn -o`
# against the developer's local ~/.m2 (see assemble-aar.sh), which CI has no
# equivalent of. The .so plus its three assertions is the part that is otherwise
# only verifiable on a device.
#
# Cost: the NDK (~700 MB, provisioned by the calling workflow) plus a full release
# cross-build. See the job comment in .github/workflows/coding-runtime.yml.
#
# No `set -x`: this only orchestrates two scripts that each fail loudly.
# Re-runnable: cargo reuses its cache, so a second run is incremental.
set -eu

here=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
root=$(CDPATH= cd -- "$here/../.." && pwd)
jni=$root/crates/ffi/jni

ndk=${ANDROID_NDK_HOME:-}
[ -n "$ndk" ] || {
    echo "android-arm64.sh: set ANDROID_NDK_HOME to the NDK root" >&2
    echo "  (e.g. ANDROID_NDK_HOME=\$HOME/Android/Sdk/ndk/r28c, see crates/ffi/jni/build-android.sh)" >&2
    exit 1
}

case "$(uname -s)" in
Linux) host=linux-x86_64 ;;
Darwin) host=darwin-x86_64 ;;
*)
    echo "android-arm64.sh: unsupported host $(uname -s)" >&2
    exit 1
    ;;
esac
[ -x "$ndk/toolchains/llvm/prebuilt/$host/bin/aarch64-linux-android26-clang" ] || {
    echo "android-arm64.sh: no NDK toolchain at $ndk/toolchains/llvm/prebuilt/$host/bin" >&2
    echo "  is ANDROID_NDK_HOME a complete NDK (not a bare SDK)?" >&2
    exit 1
}

# 与构建脚本读取同一配置，避免选择 size 后仍去校验旧 release 产物。
. "$jni/scripts/android/build-config.sh"
config=${ANDROID_BUILD_CONFIG:-$jni/scripts/android/android-build.conf}
config=$(CDPATH= cd -- "$(dirname -- "$config")" && pwd)/$(basename -- "$config")
ANDROID_BUILD_CONFIG=$config
export ANDROID_BUILD_CONFIG
load_android_build_config "$config"
cd "$root"
so=${CARGO_TARGET_DIR:-$root/target}/aarch64-linux-android/$android_cargo_profile/libjiuwenrust_jni.so

echo "[1/2] cross-compiling for aarch64-linux-android ..."
sh "$jni/build-android.sh"

[ -f "$so" ] || {
    echo "android-arm64.sh: expected $so to exist after the build" >&2
    echo "  (CARGO_TARGET_DIR=${CARGO_TARGET_DIR:-<unset>} — build-android.sh and this script must agree on it)" >&2
    exit 1
}

echo "[2/2] asserting device-side requirements ..."
sh "$jni/scripts/android/assert-elf.sh" "$so"

echo
echo "android-arm64.sh: ok — the Android artifact builds and is device-loadable."
