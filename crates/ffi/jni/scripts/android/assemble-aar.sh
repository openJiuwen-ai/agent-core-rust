#!/bin/sh
# assemble-aar.sh — package the Android (arm64-v8a) variant of openjiuwen-jni as an
# AAR, plus a jniLibs zip for projects that manage native libs themselves.
#
#   crates/ffi/jni/scripts/android/assemble-aar.sh [--skip-native] [--skip-java]
#
# Four steps, in order:
#   1. cargo cross-build -> <workspace>/target/aarch64-linux-android/<profile>/libjiuwenrust_jni.so
#      (build-android.sh, NDK toolchain only — no Android Studio, no Gradle, no SDK)
#   2. mvn -Pandroid package -> crates/ffi/jni/target/android/classes  (--release 17)
#   3. zip those two into an AAR — plain `zip`, no AGP, no Gradle
#   4. copy Android-接入说明.md next to them, so whoever gets target/android-dist/
#      has the usage guide beside the binaries
#
# Before packaging, the .so is checked with assert-elf.sh (same script the CI job
# runs): ARM aarch64, every LOAD segment >= 16 KB aligned, JNI_OnLoad exported.
#
# Output goes to crates/ffi/jni/target/android-dist/ (git-ignored, **/target/):
#
#   agent-core-rust-<version>.aar
#     AndroidManifest.xml      package + <uses-sdk android:minSdkVersion="26"/>
#     classes.jar              the android-profile classes; no native/ resources
#     jni/arm64-v8a/libjiuwenrust_jni.so
#     proguard.txt             consumer rules (when scripts/android/proguard.txt exists)
#     R.txt                    empty — this AAR declares no resources
#
#   agent-core-rust-android-<version>-jniLibs.zip
#     arm64-v8a/libjiuwenrust_jni.so   drop into a project's jniLibs/ instead
#
#   Android-接入说明.md              the guide, copied verbatim from the crate root
#
# The AAR carries no "-android" infix: it is this module's artifact for <version>,
# the Android counterpart of the desktop agent-core-rust-<version>.jar, and the two
# never collide (different extension, different directory — the jar is built into
# the crate's target/, the AAR into target/android-dist/).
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
root=$(CDPATH= cd -- "$crate/../../.." && pwd)

. "$here/build-config.sh"
load_android_build_config "$here/android-build.conf"

# JNI 暂不支持精简 core 档位；在打包前拦截，避免交付功能不完整的 AAR。
if [ "$android_core_profile" != full ]; then
    echo "assemble-aar.sh: JNI does not support the '$android_core_profile' core profile yet" >&2
    exit 2
fi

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
# so 路径必须与 build-android.sh 选定的 Cargo profile 一致；自定义目标目录时沿用 CARGO_TARGET_DIR。
so=$target_dir/aarch64-linux-android/$android_cargo_profile/libjiuwenrust_jni.so
classes=$crate/target/android/classes
out=$crate/target/android-dist
work=$out/.stage
aar=$out/agent-core-rust-$version.aar
jni_zip=$out/agent-core-rust-android-$version-jniLibs.zip

# ── 1. native ───────────────────────────────────────────────────────────────
if [ -z "$skip_native" ]; then
    echo "[1/4] building libjiuwenrust_jni.so for aarch64-linux-android ..."
    sh "$crate/build-android.sh"
fi
# --skip-native 用于复用已有产物；即使跳过编译，也会检查对应配置目录下的 .so 是否存在。
[ -f "$so" ] || fail "native library not found: $so (run without --skip-native)"

# Device-side correctness of the .so (ELF machine, 16 KB page alignment, JNI_OnLoad)
# lives in one place, shared with the CI job scripts/ci/android-arm64.sh.
sh "$here/assert-elf.sh" "$so"

# ── 2. classes ──────────────────────────────────────────────────────────────
if [ -z "$skip_java" ]; then
    echo "[2/4] building android classes (--release 17) ..."
    # -o (offline) is deliberate: this repo builds its Java side from the local
    # repository. native.target.dir points at a path that does not exist so the
    # native resource copy step is a no-op — the .so travels in jni/ instead, and
    # classes.jar then holds classes only.
    (cd "$crate" && mvn -o -Pandroid -DskipTests \
        -Dnative.target.dir="$crate/target/no-native-lib" package)
fi
[ -d "$classes/com" ] || fail "no compiled classes in $classes (run without --skip-java)"

# ── 3. AAR ──────────────────────────────────────────────────────────────────
echo "[3/4] assembling $aar ..."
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

# ── 4. docs ─────────────────────────────────────────────────────────────────
# The crate root holds the single source of the guide; target/android-dist/ gets a
# verbatim copy so the guide travels with the binaries. Missing means the repo lost
# the file, which makes the dist directory incomplete — stop rather than ship it.
doc=$crate/Android-接入说明.md
echo "[4/4] copying the guide next to the artifacts ..."
[ -f "$doc" ] || fail "guide not found: $doc (tracked in the repo — restore it)"
cp "$doc" "$out/"

echo
echo "done."
echo "  $aar ($(wc -c <"$aar") bytes)"
echo "  $jni_zip ($(wc -c <"$jni_zip") bytes)"
echo "  $out/Android-接入说明.md ($(wc -c <"$doc") bytes)"
echo
unzip -l "$aar"
