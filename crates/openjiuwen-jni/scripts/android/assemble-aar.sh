#!/bin/sh
# assemble-aar.sh — package the Android (arm64-v8a) variant of openjiuwen-jni as an
# AAR, plus a jniLibs zip for projects that manage native libs themselves.
#
#   crates/openjiuwen-jni/scripts/android/assemble-aar.sh [--skip-native] [--skip-java]
#
# Three steps, in order:
#   1. cargo cross-build -> <workspace>/target/aarch64-linux-android/release/libjiuwenrust_jni.so
#      (build-android.sh, NDK toolchain only — no Android Studio, no Gradle, no SDK)
#   2. mvn -Pandroid package -> crates/openjiuwen-jni/target/android/classes  (--release 17)
#   3. zip those two into an AAR — plain `zip`, no AGP, no Gradle
#
# Output goes to crates/openjiuwen-jni/target/android-dist/ (git-ignored, **/target/):
#
#   agent-core-rust-android-<version>.aar
#     AndroidManifest.xml      package + <uses-sdk android:minSdkVersion="26"/>
#     classes.jar              the android-profile classes; no native/ resources
#     jni/arm64-v8a/libjiuwenrust_jni.so
#     proguard.txt             consumer rules (when scripts/android/proguard.txt exists)
#     R.txt                    empty — this AAR declares no resources
#
#   agent-core-rust-android-<version>-jniLibs.zip
#     arm64-v8a/libjiuwenrust_jni.so   drop into a project's jniLibs/ instead
#
# The desktop jar is a separate line (the pom's default profile) and is not touched
# here. Consumers need AGP >= 7.4: the AAR is dexed by their build, and 7.4 / R8
# 4.0.63 is the oldest we measured that accepts this bytecode (--release 17 output
# plus a sealed interface; see the pom's android profile for the measurements).
#
# Prereqs: NDK (see build-android.sh), `rustup target add aarch64-linux-android`,
# a JDK (for jar) and Maven. `zip`, `file`, `readelf`, `nm` come with binutils.

set -eu

usage() {
    sed -n '2,/^$/p' "$0" | sed 's/^# \{0,1\}//'
}

here=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
crate=$(CDPATH= cd -- "$here/../.." && pwd)
root=$(CDPATH= cd -- "$crate/../.." && pwd)

skip_native=
skip_java=
for arg in "$@"; do
    case "$arg" in
    --skip-native) skip_native=1 ;;
    --skip-java) skip_java=1 ;;
    -h | --help)
        usage
        exit 0
        ;;
    *)
        echo "assemble-aar.sh: unknown argument: $arg (try --help)" >&2
        exit 2
        ;;
    esac
done

fail() {
    echo "assemble-aar.sh: $*" >&2
    exit 1
}

# The first <version> in the pom is the project version; keep the AAR in step with it.
version=$(sed -n 's:.*<version>\([^<]*\)</version>.*:\1:p' "$crate/pom.xml" | head -1)
[ -n "$version" ] || fail "cannot read <version> from $crate/pom.xml"

target_dir=${CARGO_TARGET_DIR:-$root/target}
so=$target_dir/aarch64-linux-android/release/libjiuwenrust_jni.so
classes=$crate/target/android/classes
out=$crate/target/android-dist
work=$out/.stage
aar=$out/agent-core-rust-android-$version.aar
jni_zip=$out/agent-core-rust-android-$version-jniLibs.zip

# ── 1. native ───────────────────────────────────────────────────────────────
if [ -z "$skip_native" ]; then
    echo "[1/3] building libjiuwenrust_jni.so for aarch64-linux-android ..."
    sh "$crate/build-android.sh"
fi
[ -f "$so" ] || fail "native library not found: $so (run without --skip-native)"

case "$(file -b "$so")" in
*"ARM aarch64"*) ;;
*) fail "$so is not an ARM aarch64 binary: $(file -b "$so")" ;;
esac

# 16 KB page size: every LOAD segment must be at least 0x4000-aligned, or devices
# with 16 KB pages refuse to load it. r28c does this by default (NDK <= r27 needed
# -Wl,-z,max-page-size=16384); assert it rather than trust it.
for align in $(readelf -lW "$so" | awk '/LOAD/ {print $NF}'); do
    case "$align" in
    0x*) ;;
    *) fail "unexpected LOAD alignment field '$align' in $so" ;;
    esac
    [ $((align)) -ge 16384 ] ||
        fail "$so has a LOAD segment aligned to $align (< 0x4000) — 16 KB page devices would reject it"
done

# The JNI entry points are registered dynamically (JNI_OnLoad + RegisterNatives), so
# JNI_OnLoad must be exported and the Java_* count is 0 by design (see the layering
# note in the README / A01): R8 must therefore keep com.openjiuwen.jni.** in consumers.
nm -D --defined-only "$so" | grep -q " T JNI_OnLoad" ||
    fail "JNI_OnLoad is not exported from $so"
java_syms=$(nm -D --defined-only "$so" | grep -c ' T Java_' || true)
echo "      .so: $(file -b "$so" | cut -d, -f1-3), $(wc -c <"$so") bytes, Java_* exports: $java_syms"

# ── 2. classes ──────────────────────────────────────────────────────────────
if [ -z "$skip_java" ]; then
    echo "[2/3] building android classes (--release 17) ..."
    # -o (offline) is deliberate: this repo builds its Java side from the local
    # repository. native.target.dir points at a path that does not exist so the
    # native resource copy step is a no-op — the .so travels in jni/ instead, and
    # classes.jar then holds classes only.
    (cd "$crate" && mvn -o -Pandroid -DskipTests \
        -Dnative.target.dir="$crate/target/no-native-lib" package)
fi
[ -d "$classes/com" ] || fail "no compiled classes in $classes (run without --skip-java)"

# ── 3. AAR ──────────────────────────────────────────────────────────────────
echo "[3/3] assembling $aar ..."
rm -rf "$work" "$aar" "$jni_zip"
mkdir -p "$work/jni/arm64-v8a" "$out"

cat >"$work/AndroidManifest.xml" <<'EOF'
<?xml version="1.0" encoding="utf-8"?>
<manifest xmlns:android="http://schemas.android.com/apk/res/android"
    package="com.openjiuwen.android">
    <uses-sdk android:minSdkVersion="26" />
</manifest>
EOF

# classes.jar from the classes only (com/), never the native/ copy.
(cd "$classes" && jar --create --file "$work/classes.jar" com)

cp "$so" "$work/jni/arm64-v8a/"

# Empty, but AGP expects the entry to exist for an AAR that ships classes.
: >"$work/R.txt"

entries="AndroidManifest.xml classes.jar R.txt jni"
if [ -f "$here/proguard.txt" ]; then
    cp "$here/proguard.txt" "$work/proguard.txt"
    entries="$entries proguard.txt"
else
    echo "      warning: $here/proguard.txt is missing — the AAR ships without consumer" >&2
    echo "               proguard rules; consumers must keep com.openjiuwen.jni.** themselves." >&2
fi

# -X: no extra file attributes, so the archive is as reproducible as zip gets (the
# classes.jar inside still carries jar's own timestamps).
(cd "$work" && zip -q -X -r "$aar" $entries)

# Same .so, in the layout jniLibs/ expects (arm64-v8a/ at the zip root).
mkdir -p "$work/libs/arm64-v8a"
cp "$so" "$work/libs/arm64-v8a/"
(cd "$work/libs" && zip -q -X -r "$jni_zip" arm64-v8a)
rm -rf "$work"

echo
echo "done."
echo "  $aar ($(wc -c <"$aar") bytes)"
echo "  $jni_zip ($(wc -c <"$jni_zip") bytes)"
echo
unzip -l "$aar"
