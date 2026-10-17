#!/bin/sh
# assert-elf.sh — assert that a shared object is a loadable Android arm64-v8a library.
#
#   crates/openjiuwen-jni/scripts/android/assert-elf.sh <path-to.so>
#
# Three checks, each of which fails *at runtime on a device* rather than at build
# time — which is exactly why they are asserted on every artifact that ships:
#
#   1. ELF machine is ARM aarch64. A glibc x86_64 .so passes every filename and
#      size check and then dies on dlopen.
#   2. Every PT_LOAD segment is aligned to at least 0x4000 (16 KB). Devices with
#      16 KB pages (Android 15+) refuse to mmap a library that is only 4 KB
#      aligned. NDK r28 aligns to 16 KB by default; NDK <= r27 needed
#      -Wl,-z,max-page-size=16384 (see crates/openjiuwen-jni/.cargo/config.android.toml).
#   3. JNI_OnLoad is exported, so System.loadLibrary finds the entry point. The
#      Java_* export count is expected to be 0 by design — every native face is
#      registered by name from JNI_OnLoad — so this asserts the entry point, not
#      the size of the surface. It is printed for the record.
#
# Callers: assemble-aar.sh (before packaging) and scripts/ci/android-arm64.sh.
# Requires file, readelf and nm (binutils).
set -eu

fail() {
    echo "assert-elf.sh: $*" >&2
    exit 1
}

so=${1:-}
[ -n "$so" ] || fail "usage: assert-elf.sh <path-to.so>"
[ -f "$so" ] || fail "not a file: $so"

case "$(file -b "$so")" in
*"ARM aarch64"*) ;;
*) fail "$so is not an ARM aarch64 binary: $(file -b "$so")" ;;
esac

# Every LOAD segment must be 16 KB aligned, or 16 KB-page devices reject the library.
for align in $(readelf -lW "$so" | awk '/LOAD/ {print $NF}'); do
    case "$align" in
    0x*) ;;
    *) fail "unexpected LOAD alignment field '$align' in $so" ;;
    esac
    [ $((align)) -ge 16384 ] ||
        fail "$so has a LOAD segment aligned to $align (< 0x4000) — 16 KB page devices would reject it"
done

nm -D --defined-only "$so" | grep -q " T JNI_OnLoad" ||
    fail "JNI_OnLoad is not exported from $so"
java_syms=$(nm -D --defined-only "$so" | grep -c ' T Java_' || true)

echo "ok: $so — $(file -b "$so" | cut -d, -f1-3), $(wc -c <"$so") bytes, Java_* exports: $java_syms"
