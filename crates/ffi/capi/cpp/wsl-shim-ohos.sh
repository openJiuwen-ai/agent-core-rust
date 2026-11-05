#!/usr/bin/env bash
# wsl-shim-ohos.sh — 路线 B' shim 的 OHOS aarch64 交叉编译验证
# A. 重建 aarch64 capi 静态库（libopenjiuwen_capi.a；完整交叉环境同 wsl-build-capi-v2.sh）
# B. 交叉编译 shim → libjiuwen_core.z.so（libc++/musl，capi 静态合入单库）
# C. 符号面：导出数 + 业务符号零缺失 + capi 合入自检（无 NEEDED 依赖、无符号泄漏）
# 产物：本目录 build-ohos/ 下（已 .gitignore）
# 外部路径（环境变量可覆盖，默认值对应 limeijie 构建机）：
#   JIUWEN_CORE_TREE —— 本仓的 WSL 检出/构建树（aarch64 capi 在此构建）
#   OHOS_LLVM        —— OHOS prebuilts clang 根（bin/clang、bin/llvm-nm…）
#   OHOS_NDK         —— OHOS NDK sysroot 根
# OHOS target 链接配置写入产物目录，不覆盖仓库现有 .cargo/config.toml。
set -euo pipefail

STAGE=$(cd "$(dirname "$0")" && pwd)
TREE=${JIUWEN_CORE_TREE:-$(cd "$STAGE/../../../.." && pwd)}
export PATH="${CARGO_HOME:-$HOME/.cargo}/bin:$PATH"
OHLLVM=${OHOS_LLVM:-/home/limeijie/project/ohos_build/oh_5_0_3/openharmony/prebuilts/clang/ohos/linux-x86_64/llvm}
LLVM="$OHLLVM/bin"
NDK=${OHOS_NDK:-/home/limeijie/ohos-ndk}
OUT=${SHIM_OUT:-$STAGE/build-ohos}
mkdir -p "$OUT/lib"
OUT=$(cd "$OUT" && pwd)
# 公开头（tvservice 消费面）：crate 顶层 include/（平铺）
[ -f "$STAGE/../include/Agent.h" ] || { echo "missing vendored jiuwen-lite headers"; exit 1; }
[ -f "$STAGE/../include/nlohmann/json.hpp" ] || { echo "missing vendored nlohmann/json.hpp"; exit 1; }

export CC="$LLVM/clang"
export CXX="$LLVM/clang++"
export AR="$LLVM/llvm-ar"
export CC_aarch64_unknown_linux_ohos="$CC"
export CXX_aarch64_unknown_linux_ohos="$CXX"
export AR_aarch64_unknown_linux_ohos="$AR"
export CFLAGS_aarch64_unknown_linux_ohos="--target=aarch64-unknown-linux-ohos --sysroot=$NDK/sysroot -D__MUSL__"
export CXXFLAGS_aarch64_unknown_linux_ohos="$CFLAGS_aarch64_unknown_linux_ohos"
export CMAKE_GENERATOR=Ninja
export CMAKE_POLICY_VERSION_MINIMUM=3.5
export CMAKE_MAKE_PROGRAM="$(command -v ninja || echo ninja)"
export CMAKE="$HOME/.local/bin/cmake"
[ -x "$CMAKE" ] || CMAKE="$(command -v cmake)"

# Keep the cross-compilation config local to this build.
cat > "$OUT/cargo-ohos.toml" <<EOF
[source.crates-io]
replace-with = 'rsproxy-sparse'

[source.rsproxy-sparse]
registry = "sparse+https://rsproxy.cn/index/"

[net]
git-fetch-with-cli = true

[target.aarch64-unknown-linux-ohos]
linker = "$LLVM/clang"
ar = "$LLVM/llvm-ar"
rustflags = [
  "-C", "panic=abort",
  "-C", "link-arg=-target",
  "-C", "link-arg=aarch64-linux-ohos",
  "-C", "link-arg=--sysroot=$NDK/sysroot",
  "-C", "link-arg=-D__MUSL__",
]
EOF

echo "=== A. rebuild aarch64 capi staticlib (release) ==="
cd "$TREE"
FEATURE_ARGS=()
if [ -n "${SHIM_FEATURES:-}" ]; then
  FEATURE_ARGS=(--features "$SHIM_FEATURES")
fi
cargo --config "$OUT/cargo-ohos.toml" build --locked --release --target aarch64-unknown-linux-ohos -p openjiuwen-capi "${FEATURE_ARGS[@]}" >"$OUT/cargo.log" 2>&1 || { tail -60 "$OUT/cargo.log"; exit 1; }
# crate-type 含 staticlib，同一次构建同时产出 .so 与 .a；本脚本只消费 .a。
CAPI_A="${CARGO_TARGET_DIR:-$TREE/target}/aarch64-unknown-linux-ohos/release/libopenjiuwen_capi.a"
ls -l "$CAPI_A"
cp -f "$CAPI_A" "$OUT/lib/"

echo
echo "=== B. cross-compile shim (aarch64-linux-ohos + libc++) ==="
INC="$OUT/include"
rm -rf "$INC"
mkdir -p "$INC/openjiuwen"
cp -a "$STAGE/../include/." "$INC/"
cp "$STAGE/../capi_include/openjiuwen/openjiuwen.h" "$INC/openjiuwen/"
cp "$STAGE/../capi_include/openjiuwen/gateway.h" "$STAGE/../capi_include/openjiuwen/GatewayHost.hpp" "$INC/openjiuwen/"
cp "$STAGE/../capi_include/openjiuwen/matcher.h" "$STAGE/../capi_include/openjiuwen/Matcher.hpp" "$INC/openjiuwen/"

CXXFLAGS=(--target=aarch64-linux-ohos "--sysroot=$NDK/sysroot" -std=c++17 -fPIC
  -fvisibility=hidden -O1 -stdlib=libc++ "-I$INC" -DPLATFORM_CODE=1)
# arkts_bridge.cpp（ArktsWrapper 真实现）需要 PLATFORM_CODE=1 才产出符号；
# NAPI 符号由 app 进程的 libace_napi.z.so 提供（原版 os_adapters 同款链接）。
SRCS=("$STAGE/src/anyvalue.cpp" "$STAGE/src/message.cpp" "$STAGE/src/tool_bridge.cpp"
      "$STAGE/src/component_bridge.cpp" "$STAGE/src/workflow_bridge.cpp" "$STAGE/src/registry.cpp"
      "$STAGE/src/agent_bridge.cpp" "$STAGE/src/prompt_hook_bridge.cpp" "$STAGE/src/trace_bridge.cpp"
      "$STAGE/src/arkts_bridge.cpp")
if [ "${SHIM_MATCHER:-0}" = 1 ]; then
  SRCS+=("$STAGE/src/matcher_bridge.cpp")
fi
if [[ ",${SHIM_FEATURES:-}," == *,gateway-wechat,* ]]; then
  SRCS+=("$STAGE/src/gateway_bridge.cpp")
fi
# capi 静态合入：--exclude-libs,ALL 隐藏静态库符号（含 openjiuwen_* 与 Rust
# std），导出面只剩 shim 头文件经 SET_VISIBLE 显式导出的部分；-ldl/-lm/-lpthread
# 是 Rust staticlib 的系统库需求（musl 下为兼容空档，链上无害）。
set +e
"$LLVM/clang++" "${CXXFLAGS[@]}" -shared "${SRCS[@]}" -o "$OUT/lib/libjiuwen_core.z.so" \
    -Wl,-soname,libjiuwen_core.z.so \
    "$OUT/lib/libopenjiuwen_capi.a" -Wl,--exclude-libs,ALL \
    -lc++ -lc++abi -lace_napi.z -ldl -lm -lpthread \
    -Wl,--no-as-needed -ltime_service_ndk -Wl,--as-needed >"$OUT/clang.log" 2>&1
RC=$?
set -e
sed -n '1,30p' "$OUT/clang.log"
echo "clang++ exit=$RC"
[ "$RC" -eq 0 ] || exit "$RC"
ls -l "$OUT/lib/libjiuwen_core.z.so" 2>/dev/null
file "$OUT/lib/libjiuwen_core.z.so" 2>/dev/null

echo
echo "=== C. symbol face ==="
"$LLVM/llvm-nm" -D --defined-only "$OUT/lib/libjiuwen_core.z.so" 2>/dev/null | awk '$2=="T"||$2=="W"||$2=="V"||$2=="D"||$2=="B"||$2=="R"{print $3}' | sort -u > "$OUT/shim-exports.txt"
echo "shim exports: $(wc -l < "$OUT/shim-exports.txt")"
"$LLVM/llvm-nm" -D --undefined-only "$OUT/lib/libjiuwen_core.z.so" 2>/dev/null | awk '{print $2}' | sort -u > "$OUT/shim-undefined.txt"
echo "shim undefined: $(wc -l < "$OUT/shim-undefined.txt")"
echo "--- jiuwen/common 业务符号缺失检查（应为空） ---"
grep -E '_ZN6jiuwen|_ZN6common' "$OUT/shim-undefined.txt" | head -10 || echo "(none — 业务符号全部自含)"

# capi 静态合入自检（合并后为单库交付，三查全过才算数）：
#   1) undefined 中不得再有 openjiuwen_*（已静态定义在库内）
#   2) exports 中不得泄漏 openjiuwen_*（--exclude-libs 应全部隐藏）
#   3) NEEDED 中不得再依赖 libopenjiuwen_capi.so
echo "--- capi 合入自检 ---"
LEAK_UNDEF=$(grep -c 'openjiuwen_' "$OUT/shim-undefined.txt" || true)
LEAK_EXP=$(grep -c '^openjiuwen_' "$OUT/shim-exports.txt" || true)
NEEDED_CAPI=$("$LLVM/llvm-readelf" -d "$OUT/lib/libjiuwen_core.z.so" | grep -c 'libopenjiuwen_capi' || true)
echo "openjiuwen_* undefined: $LEAK_UNDEF / leaked exports: $LEAK_EXP / NEEDED capi: $NEEDED_CAPI"
if [ "$LEAK_UNDEF" -ne 0 ] || [ "$LEAK_EXP" -ne 0 ] || [ "$NEEDED_CAPI" -ne 0 ]; then
    echo "FAIL: capi merge check violated (expect all zero)"; exit 1
fi
echo "(ok — capi 静态合入，单库交付)"
