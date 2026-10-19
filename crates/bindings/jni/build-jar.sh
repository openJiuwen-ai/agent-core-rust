#!/bin/sh
# build-jar.sh — build the desktop/server jar of openjiuwen-jni from scratch.
#
#   crates/bindings/jni/build-jar.sh [--release] [--skip-native] [--skip-tests] [--install]
#
# Three steps:
#   1. cargo build -p openjiuwen-jni        -> <target>/debug/libjiuwenrust_jni.so
#      (--release builds the release profile instead; see "Profile" below)
#   2. mvn package -Dnative.target.dir=<that dir>
#                                           -> target/agent-core-rust-<version>.jar
#   3. assert the jar really ships the .so step 1 just built, at native/<os>/<arch>/
#
# This is the desktop counterpart of build-android.sh (which produces the .so only)
# and scripts/android/assemble-aar.sh (which produces the Android AAR). Unlike the
# AAR, the desktop jar carries the native library *inside* it, so its correctness
# depends on a cross-step fact that no single tool checks on its own: the .so cargo
# produced must be the .so maven happened to package. Maven reads whatever sits in
# -Dnative.target.dir and copies it silently — if that directory holds a stale
# library, the jar ships stale (the pom calls this out for `addMatcher`, where a
# stale .so fails at runtime with UnsatisfiedLinkError, not at build time). Step 3
# is therefore a sha256 comparison against the cargo output, not a file-exists
# check.
#
# Profile: **debug by default**, matching this repo's established desktop flow
# (build.sh builds debug, start.sh loads it via -Djava.library.path=<target>/debug).
# The .so is large either way — a debug library is ~400 MB on disk, ~96 MB
# deflated inside the jar — so --release is worth it for anything you actually
# ship to a server. It is not the default only because switching the default
# would change the artifact the existing consumer flow already receives.
#
# **~/.m2 is not touched unless you pass --install.** `mvn package` writes the jar
# to this crate's target/ and stops; the jar other projects consume from
# ~/.m2/repository/com/openjiuwen/agent-core-rust/ is left exactly as it was.
# Pass --install to publish (mvn install), which is what you want after editing
# java/** and before rebuilding a consumer that depends on this artifact.
#
# Prereqs: cargo, mvn, a JDK (21+ — the desktop variant compiles with --release 21,
# see the pom's maven.compiler.release) and the usual unzip/sha256sum (coreutils).

set -eu

usage() {
    sed -n '2,/^$/p' "$0" | sed 's/^# \{0,1\}//'
}

here=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
root=$(CDPATH= cd -- "$here/../../.." && pwd)

want_release=
skip_native=
skip_tests=
do_install=
for arg in "$@"; do
    case "$arg" in
    --release) want_release=1 ;;
    --skip-native) skip_native=1 ;;
    --skip-tests) skip_tests=1 ;;
    --install) do_install=1 ;;
    -h | --help)
        usage
        exit 0
        ;;
    *)
        echo "build-jar.sh: unknown argument: $arg (try --help)" >&2
        exit 2
        ;;
    esac
done

fail() {
    echo "build-jar.sh: $*" >&2
    exit 1
}

command -v cargo >/dev/null 2>&1 || fail "cargo not found on PATH"
command -v mvn >/dev/null 2>&1 || fail "mvn not found on PATH"

# Same resolution the pom does (its cargo-target-dir profile): honour an explicit
# CARGO_TARGET_DIR, otherwise the workspace default. Getting this wrong is exactly
# how a stale .so gets packaged, so compute it once, here, and pass it down.
if [ "$want_release" = 1 ]; then
    profile=release
else
    profile=debug
fi
if [ -n "${CARGO_TARGET_DIR:-}" ]; then
    case "$CARGO_TARGET_DIR" in
    /*) target_dir=$CARGO_TARGET_DIR ;;
    *) target_dir=$root/$CARGO_TARGET_DIR ;;
    esac
else
    target_dir=$root/target
fi
native_dir=$target_dir/$profile

version=$(sed -n 's:.*<version>\([^<]*\)</version>.*:\1:p' "$here/pom.xml" | head -1)
[ -n "$version" ] || fail "cannot read <version> from $here/pom.xml"
jar=$here/target/agent-core-rust-$version.jar

# ── 1. native ───────────────────────────────────────────────────────────────
# Build from the workspace root: cargo discovers .cargo/config.toml by walking up
# from the CWD.
if [ -z "$skip_native" ]; then
    echo "[1/3] building the $profile native library ..."
    if [ "$want_release" = 1 ]; then
        (cd "$root" && cargo build -p openjiuwen-jni --release)
    else
        (cd "$root" && cargo build -p openjiuwen-jni)
    fi
fi

# Match the pom's include list. The extension is host-dependent, so look for all
# three rather than guessing with `uname` (which is not what os-maven-plugin keys
# off either).
so=
for ext in so dylib dll; do
    if [ -f "$native_dir/libjiuwenrust_jni.$ext" ]; then
        so=$native_dir/libjiuwenrust_jni.$ext
        break
    fi
done
[ -n "$so" ] || fail "no libjiuwenrust_jni.{so,dylib,dll} in $native_dir
  (built with --skip-native but nothing is there? run without it, or point CARGO_TARGET_DIR at the build that has it)"

# ── 2. jar ──────────────────────────────────────────────────────────────────
goal=package
[ "$do_install" = 1 ] && goal=install

echo "[2/3] mvn $goal ($([ "$skip_tests" = 1 ] && echo 'tests skipped' || echo 'Java tests run')) ..."
# Deliberately not offline (-o): a first run on a clean ~/.m2 has to fetch. The
# Android path can use -o because it is only ever run on a warmed-up machine.
if [ "$skip_tests" = 1 ]; then
    (cd "$here" && mvn -DskipTests -Dnative.target.dir="$native_dir" "$goal")
else
    (cd "$here" && mvn -Dnative.target.dir="$native_dir" "$goal")
fi

[ -f "$jar" ] || fail "expected $jar to exist after mvn $goal"

# ── 3. the jar ships THIS .so ───────────────────────────────────────────────
echo "[3/3] verifying the packaged native library ..."

# os-maven-plugin writes native/<os>/<arch>/. Glob instead of reimplementing its
# name normalisation (Linux/Mac/Windows x x86_64/aarch64), which is its business,
# not ours.
staged=$(unzip -Z1 "$jar" | grep -E '^native/[^/]+/[^/]+/libjiuwenrust_jni\.(so|dylib|dll)$' || true)
[ -n "$staged" ] || fail "$jar contains no native/<os>/<arch>/libjiuwenrust_jni.*
  (mvn found nothing in $native_dir — it copies silently when the directory is empty,
   so the jar would ship class-only and NativeLibLoader would fall back to
   System.loadLibrary, i.e. fail on a machine without java.library.path)"

count=$(printf '%s\n' "$staged" | wc -l | tr -d ' ')
[ "$count" = 1 ] || fail "$jar carries $count native libraries, expected exactly 1:
$staged"

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT INT TERM
unzip -q -o "$jar" "$staged" -d "$tmp"

want=$(sha256sum "$so" | cut -d' ' -f1)
got=$(sha256sum "$tmp/$staged" | cut -d' ' -f1)
[ "$want" = "$got" ] || fail "the .so inside the jar is NOT the one just built:
    built:     $so
               $want
    packaged:  $staged
               $got
  Maven packaged a stale library. Delete $here/target and re-run."

classes=$(unzip -Z1 "$jar" | grep -c '\.class$' || true)
# Bytecode level is the consumer floor: 65 (Java 21) desktop, 61 (Java 17) Android.
major=$(unzip -p "$jar" "$(unzip -Z1 "$jar" | grep '\.class$' | head -1)" |
    od -An -tu1 -j6 -N2 | awk '{print $2}')

echo
echo "done."
echo "  $jar ($(wc -c <"$jar") bytes, $classes classes, bytecode major $major)"
echo "  $staged"
echo "      $(wc -c <"$so") bytes on disk, sha256 ${want%????????????????????????????????????????????????????}…"
if [ "$do_install" = 1 ]; then
    installed=$HOME/.m2/repository/com/openjiuwen/agent-core-rust/$version/agent-core-rust-$version.jar
    if [ -f "$installed" ]; then
        echo "  installed: $installed"
    else
        echo "  warning: mvn install reported success but $installed is missing" >&2
    fi
else
    echo "  ~/.m2 not touched (pass --install to publish)"
fi
