#!/bin/sh
# build-android.sh — build openjiuwen-jni as a real Android (arm64-v8a) .so.
#
#   crates/ffi/jni/build-android.sh [extra cargo args...]
#
# Produces target/aarch64-linux-android/<cargo_profile>/libjiuwenrust_jni.so.
# 档位与 Cargo 优化 profile 统一配置在 scripts/android/android-build.conf。
#
# Prereqs:
#   1. rustup target add aarch64-linux-android
#   2. The Android NDK (only the toolchain is used — no Android Studio, no Gradle,
#      no SDK), from
#      https://dl.google.com/android/repository/android-ndk-r28c-linux.zip
#   3. JDK 21：构建后用标准库计算 so 指纹，供 AAR 检查档位是否匹配。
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
# crates/ffi/napi/build-ohos-linux.sh, the repo's other cross entry point.

set -eu

here=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
root=$(CDPATH= cd -- "$here/../../.." && pwd)

# 配置解析函数通过 source 引入；调用后，两个 profile 变量会留在当前 shell 中。
. "$here/scripts/android/build-config.sh"
load_android_build_config "${ANDROID_BUILD_CONFIG:-$here/scripts/android/android-build.conf}"

# 附加参数可以控制离线、并行度等构建行为，但不能覆盖配置中的能力集合或产物位置。
# 同样禁止只编译测试或输出构建计划：这些操作可能成功退出却没有更新 so，
# 不能为上一次构建留下的库重新签发当前档位的指纹。
for arg in "$@"; do
    case "$arg" in
        -h|--help)
            echo "Usage: build-android.sh [extra cargo build args] (configure scripts/android/android-build.conf)"
            exit 0
            ;;
        -V|--version)
            cargo --version
            exit 0
            ;;
        --features|--features=*|-F*|--all-features|--profile|--profile=*|--release|-r|--target|--target=*|--target-dir|--target-dir=*|--package|--package=*|-p*|--workspace|--manifest-path|--manifest-path=*)
            echo "build-android.sh: $arg overrides build configuration; use android-build.conf instead" >&2
            exit 2
            ;;
        --bins|--bin|--bin=*|--examples|--example|--example=*|--tests|--test|--test=*|--benches|--bench|--bench=*|--all-targets|--unit-graph|--build-plan)
            echo "build-android.sh: $arg does not select the configured JNI shared-library build" >&2
            exit 2
            ;;
    esac
done
command -v java >/dev/null || { echo "build-android.sh: JDK 21 is required" >&2; exit 2; }

# core_profile 选择 core 能力集合；log_feature 独立选择编译期日志上限；
# cargo_profile 选择优化方式并决定 Cargo 输出目录。
echo "build-android.sh: core profile=$android_core_profile, log feature=$android_log_feature, Cargo profile=$android_cargo_profile"

# 优先使用用户指定的 NDK；未指定时使用文档约定的默认安装位置。
ndk=${ANDROID_NDK_HOME:-$HOME/Android/Sdk/ndk/r28c}

# The NDK's bin/ lives under a host-specific prebuilt dir. r28c ships linux-x86_64,
# darwin-x86_64 (macOS, Intel or Apple Silicon alike) and windows-x86_64.
# 根据运行脚本的宿主系统选择 NDK 预编译工具链目录；Windows 的 MSYS/Git Bash 也走 Windows 工具链。
windows=
case "$(uname -s)" in
Linux) host=linux-x86_64 ;;
Darwin) host=darwin-x86_64 ;;
MINGW* | MSYS* | CYGWIN*) host=windows-x86_64; windows=1 ;;
*)
    echo "build-android.sh: unsupported host $(uname -s) — the NDK ships no toolchain for it." >&2
    exit 1
    ;;
esac
bin=$ndk/toolchains/llvm/prebuilt/$host/bin

# aarch64-linux-android26-clang: the API-suffixed wrapper, matching minSdk 26.
# On Windows that wrapper is a POSIX `#!/bin/sh` script with no extension, which
# CreateProcess cannot run (os error 193), so the check targets the `.cmd` twin and
# the config below names clang.exe directly instead (see the cargo invocation).
# minSdk 固定为 26，因此 Linux/macOS 检查 API 26 的 clang wrapper；Windows 检查可由 CreateProcess 启动的 .cmd 文件。
if [ -n "$windows" ]; then
    wrapper=$bin/aarch64-linux-android26-clang.cmd
else
    wrapper=$bin/aarch64-linux-android26-clang
fi
if [ ! -e "$wrapper" ]; then
    # 提前说明 NDK 根目录和预期版本，避免后续 Cargo 报出难以定位的 linker 错误。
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
# 必须从 workspace 根目录调用 Cargo，才能加载仓库内 Android target 的通用配置。
cd "$root"

# Name passed to cargo --config. Cargo treats the value as a file only when it looks
# like one to *its* platform: on Windows an MSYS-style "/d/code/..." absolute path is
# not one, so it is parsed as a `key=value` expression and rejected. The generated
# config therefore goes in via a relative path, resolved from $root (the CWD below).
# 非 Windows 直接引用仓库配置；Windows 使用 target/ 下生成的配置，并以相对路径传给 Cargo。
config_file=$here/.cargo/config.android.toml
config_arg=$config_file

# Windows needs a second, generated config instead of the checked-in one: the
# tracked file names every tool bare so PATH can resolve it, which assumes a POSIX
# shell. Cargo and rustc spawn the linker through CreateProcess, which only looks
# at PATHEXT on *unqualified* names — and the NDK's bare `aarch64-...-clang` is the
# sh wrapper it cannot run. So here we name clang.exe directly and re-inject what
# the wrapper would have added (--target/--sysroot), and point the cc-rs variables
# at the `.cmd` twins the same create process CAN run. The file lands in target/
# (git-ignored), regenerated on every build so it can never go stale.
# Windows 下 rustc 直接启动 clang.exe，并补上 wrapper 通常注入的 target/sysroot 参数；
# C/C++ 依赖则使用可由 Windows 进程启动的 .cmd 工具。生成文件每次重写，无需手工维护。
if [ -n "$windows" ]; then
    config_file=$root/target/cargo-config.android.windows.toml
    config_arg=./target/cargo-config.android.windows.toml
    mkdir -p "$root/target"
    ndk_m=$(cygpath -m "$ndk")
    bin_m=$(cygpath -m "$bin")
    cat >"$config_file" <<EOF
# 由 crates/ffi/jni/build-android.sh 自动生成，请勿手工修改或提交。
# 仅供 Windows 宿主使用；工具路径需显式指向可由 CreateProcess 启动的文件。
[target.aarch64-linux-android]
linker = "$bin_m/clang.exe"
rustflags = [
  # Android API 26 与 16 KB 页面大小设置。
  "-C", "link-arg=--target=aarch64-linux-android26",
  "-C", "link-arg=--sysroot=$ndk_m/toolchains/llvm/prebuilt/$host/sysroot",
  "-C", "link-arg=-Wl,-z,max-page-size=16384",
  "-C", "link-arg=-Wl,-z,common-page-size=16384",
]

[env]
CC_aarch64_linux_android = "$bin_m/aarch64-linux-android26-clang.cmd"
CXX_aarch64_linux_android = "$bin_m/aarch64-linux-android26-clang++.cmd"
AR_aarch64_linux_android = "$bin_m/llvm-ar.exe"
EOF
    echo "build-android.sh: generated $config_file"
fi

# Android 构建关闭 JNI 默认 feature，避免默认 Full 覆盖配置档位；随后显式启用所选档位
# 和唯一日志上限。附加参数继续传给 Cargo，产物位于对应 profile 目录供 AAR 脚本读取。
# `--features "$android_core_profile,$android_log_feature"` 会启用 JNI 档位和日志 feature；
# JNI Cargo 清单再将档位 feature 转发给 openjiuwen-core。
cargo \
    --config "$config_arg" \
    build --locked --lib -p openjiuwen-jni --target aarch64-linux-android \
    --profile "$android_cargo_profile" \
    --no-default-features \
    --features "$android_core_profile,$android_log_feature" "$@"

# Cargo 的各能力档位共用优化 profile 目录；用配置与 SHA-256 绑定产物，
# 确保后续 --skip-native 不会把旧档位 so 与新档位 Java 包装层拼装在一起。
target_dir=${CARGO_TARGET_DIR:-$root/target}
java "$here/scripts/android/JavaApiProfiles.java" stamp "$here" "$android_core_profile" \
    "$target_dir/aarch64-linux-android/$android_cargo_profile/libjiuwenrust_jni.so" \
    "$android_cargo_profile,$android_log_feature"
