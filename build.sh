#!/bin/bash
# agent-core-rust — build script (independent repo).
#
# Builds the JNI artifacts this repo ships to consumers:
#   1. openjiuwen-jni         — `cargo build -p openjiuwen-jni` (debug) produces
#      the native .so jiuwen_sa_java loads via -Djava.library.path; then
#   2. `mvn -DskipTests install` publishes the Java wrapper jar
#      (com.openjiuwen:agent-core-rust:<version>) to ~/.m2 — the fat-jar build in
#      hupii_agent/build.sh pulls wrapper classes from here.
#
# This script does NOT build any consumer (jiuwen_sa / jiuwen_sa_java fat jar).
# hupii_agent/build.sh handles those. The two scripts are deliberately split:
# edit Rust here → run this → then hupii_agent/build.sh to refresh consumers.
#
# Usage:
#   ./build.sh            # incremental build only (cargo/maven reuse cache)
#   ./build.sh --install  # build, then ALSO install:
#                          #   • agent-core-rust jar → ~/.m2 (mvn install)
#                         # Without --install the build only verifies compilation
#                         # (cargo build / mvn package) and writes nothing to
#                         # ~/.m2 — consumers keep using the last installed jar.
#   ./build.sh --clean    # clean rebuild of the jar (rm -rf target on jni crate)
#                         # before installing. Rust stays incremental (Cargo manages
#                         # its own cache). Combine: ./build.sh --clean --install.
#
# NOTE: --install is the normal mode for devs who want their changes to take
# effect in jiuwen_sa_java. Plain ./build.sh is a CI-style "does it compile"
# check; the --install flag gates publishing the Maven jar.

set -e
set -o pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
WORKSPACE_DIR="$SCRIPT_DIR"                         # Cargo workspace root
JNI_DIR="$SCRIPT_DIR/crates/ffi/jni"                  # cargo -p + mvn crate
LOG_DIR="$SCRIPT_DIR/logs"
LOG_FILE="$LOG_DIR/build.log"

mkdir -p "$LOG_DIR"

# Parse flags: --install and --clean can combine in any order.
DO_INSTALL=0
DO_CLEAN=0
for arg in "$@"; do
    case "$arg" in
        --install) DO_INSTALL=1 ;;
        --clean)   DO_CLEAN=1 ;;
        *) echo "Unknown flag: $arg" >&2; exit 2 ;;
    esac
done

# Resolve maven: prefer system mvn, fall back to a project mvnw (none currently,
# but keep the fallback so this script survives a mvnw being added later).
ACR_MVN="mvn"
if ! command -v mvn >/dev/null 2>&1; then
    ACR_MVN="$JNI_DIR/mvnw"
    if [ ! -x "$ACR_MVN" ]; then
        echo "ERROR: mvn not found on PATH and no mvnw at $ACR_MVN" >&2
        exit 1
    fi
fi

TIMESTAMP=$(date '+%Y-%m-%d %H:%M:%S')
echo "[$TIMESTAMP] agent-core-rust build started (install=$DO_INSTALL clean=$DO_CLEAN)" | tee -a "$LOG_FILE"

# ── 1. openjiuwen-jni native .so ─────────────────────────────────────────────
# Debug build: start.sh (in hupii_agent) loads the JNI .so from target/debug via
# -Djava.library.path. Release would land in target/release and NOT be picked up
# (start.sh hardcodes target/debug). So we always build debug here.
echo "[$TIMESTAMP] [1/2] Building openjiuwen-jni .so (cargo build -p openjiuwen-jni, debug)..." | tee -a "$LOG_FILE"
if [ "$DO_CLEAN" = 1 ]; then
    (cd "$WORKSPACE_DIR" && cargo clean -p openjiuwen-jni) 2>&1 | tee -a "$LOG_FILE"
fi
(cd "$WORKSPACE_DIR" && cargo build -p openjiuwen-jni) 2>&1 | tee -a "$LOG_FILE"

# Tell Maven exactly where Cargo wrote the JNI native library. This keeps jar
# packaging independent from the openjiuwen-jni crate's relative path to the
# Cargo workspace.
if [ -n "${CARGO_TARGET_DIR:-}" ]; then
    case "$CARGO_TARGET_DIR" in
        /*) NATIVE_TARGET_DIR="$CARGO_TARGET_DIR/debug" ;;
        *)  NATIVE_TARGET_DIR="$WORKSPACE_DIR/$CARGO_TARGET_DIR/debug" ;;
    esac
else
    NATIVE_TARGET_DIR="$WORKSPACE_DIR/target/debug"
fi
if [ ! -d "$NATIVE_TARGET_DIR" ]; then
    echo "ERROR: native target dir not found after cargo build: $NATIVE_TARGET_DIR" >&2
    exit 1
fi
echo "[$TIMESTAMP] Native target dir for Maven packaging: $NATIVE_TARGET_DIR" | tee -a "$LOG_FILE"

# ── 2. agent-core-rust wrapper jar ───────────────────────────────────────────
# The .so above is the native lib; this step builds/publishes the Java wrapper
# classes (JniReActAgent, JniMcpClient, OfficialMcpClientFactory, ...) bundled
# in agent-core-rust-<version>.jar. Consumers must use the version declared
# in crates/ffi/jni/pom.xml to pick up these wrapper classes from ~/.m2.
#
# Without --install: mvn package (compile + jar into this crate's target/) only
#   — verifies the Java compiles, writes nothing to ~/.m2. Consumers keep the
#   last-installed jar.
# With --install: mvn install — publishes to ~/.m2 so hupii_agent/build.sh picks
#   up the new wrapper code. This is what you want after editing java/**.
# With --clean: rm -rf this crate's target first (full Java rebuild). Use after
#   switching <core.backend> or if incremental leaves stale classes.
MVN_GOAL="package"
if [ "$DO_INSTALL" = 1 ]; then
    MVN_GOAL="install"
fi
if [ "$DO_CLEAN" = 1 ]; then
    echo "[$TIMESTAMP] [2/2] Clean $MVN_GOAL of agent-core-rust wrapper jar..." | tee -a "$LOG_FILE"
    (cd "$JNI_DIR" && rm -rf target && "$ACR_MVN" -q -DskipTests -Dnative.target.dir="$NATIVE_TARGET_DIR" "$MVN_GOAL") 2>&1 | tee -a "$LOG_FILE"
else
    echo "[$TIMESTAMP] [2/2] Incremental $MVN_GOAL of agent-core-rust wrapper jar..." | tee -a "$LOG_FILE"
    (cd "$JNI_DIR" && "$ACR_MVN" -q -DskipTests -Dnative.target.dir="$NATIVE_TARGET_DIR" "$MVN_GOAL") 2>&1 | tee -a "$LOG_FILE"
fi

# Verify the native .so landed where start.sh expects it. The .so name comes
# from the [lib] name in crates/ffi/jni/Cargo.toml (currently
# "jiuwenrust_jni" → libjiuwenrust_jni.so), NOT the crate package name. Java
# loads it via System.loadLibrary("jiuwenrust_jni") with -Djava.library.path
# pointing at this target/debug dir.
JNI_SO="$NATIVE_TARGET_DIR/libjiuwenrust_jni.so"
if [ ! -f "$JNI_SO" ]; then
    # On mac it'd be .dylib; list whatever native libs we actually got.
    echo "[$TIMESTAMP] WARNING: expected $JNI_SO not found; native libs in $NATIVE_TARGET_DIR:" | tee -a "$LOG_FILE"
    ls -la "$NATIVE_TARGET_DIR/" 2>/dev/null | grep -iE '\.(so|dylib)$' | tee -a "$LOG_FILE" || true
else
    echo "[$TIMESTAMP] JNI .so: $JNI_SO" | tee -a "$LOG_FILE"
fi

# Verify the jar landed in ~/.m2 (only meaningful after --install).
if [ "$DO_INSTALL" = 1 ]; then
    # 与桌面 JAR 和 Android AAR 打包脚本一样，从 JNI POM 读取项目版本。
    JNI_VERSION=$(sed -n 's:.*<version>\([^<]*\)</version>.*:\1:p' "$JNI_DIR/pom.xml" | head -1)
    if [ -z "$JNI_VERSION" ]; then
        echo "ERROR: cannot read project version from $JNI_DIR/pom.xml" >&2
        exit 1
    fi
    INSTALLED_JAR="$HOME/.m2/repository/com/openjiuwen/agent-core-rust/$JNI_VERSION/agent-core-rust-$JNI_VERSION.jar"
    if [ -f "$INSTALLED_JAR" ]; then
        echo "[$TIMESTAMP] Installed jar: $INSTALLED_JAR" | tee -a "$LOG_FILE"
    else
        echo "[$TIMESTAMP] WARNING: $INSTALLED_JAR not found after install — check maven output above" | tee -a "$LOG_FILE"
    fi
fi

JAR_DEST="target/ (package only)"
if [ "$DO_INSTALL" = 1 ]; then
    JAR_DEST="~/.m2 (installed)"
fi
echo "[$TIMESTAMP] Done. (.so -> $NATIVE_TARGET_DIR; jar -> $JAR_DEST)" | tee -a "$LOG_FILE"
if [ "$DO_INSTALL" = 0 ]; then
    echo "[$TIMESTAMP] NOTE: ran without --install — ~/.m2 jar NOT refreshed. Run ./build.sh --install for changes to reach jiuwen_sa_java." | tee -a "$LOG_FILE"
fi
