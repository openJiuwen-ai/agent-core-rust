#!/bin/bash
# 路线 B' shim 宿主机闭环构建（WSL Ubuntu 22.04 + clang++/libc++ + capi 静态库合入）
# capi 以 staticlib（libopenjiuwen_capi.a）静态链入 shim：产物为单个共享库，
# 进程内只有一份 Rust runtime/registry。禁止再与独立 libopenjiuwen_capi.so 同场部署。
# 产物（本目录 build-host/ 下，已 .gitignore）：
#   build-host/lib/libjiuwen_core.z.so      —— shim 共享库（capi 已静态合入）
#   build-host/shim_selftest                —— 26 项闭环自测可执行
# 用法：wsl bash /mnt/c/<repo>/crates/bindings/capi/cpp/build-host.sh
# 可选 JIUWEN_CORE_TREE：Rust 构建树，默认使用当前仓库；头文件全部来自本仓。
set -euo pipefail

STAGE=$(cd "$(dirname "$0")" && pwd)   # shim 本目录（脚本自相对，任意检出位置可跑）
CORE=${JIUWEN_CORE_TREE:-$(cd "$STAGE/../../../.." && pwd)}
CAPI_INC="$STAGE/../capi_include"
# 公开头（tvservice 消费面）：crate 顶层 include/（平铺），与 capi_include/ 并列
SHIM_INC="$STAGE/../include"
CAPI_TGT=$CORE/target/x86_64-unknown-linux-gnu/release
BUILD="$STAGE/build-host"

# ---- 0) 依赖检查 ----
for d in "$STAGE/src" "$STAGE/tools" "$SHIM_INC" "$CAPI_INC"; do
    [ -d "$d" ] || { echo "missing dir: $d"; exit 1; }
done
[ -f "$SHIM_INC/Agent.h" ] || { echo "missing vendored jiuwen-lite headers"; exit 1; }
[ -f "$SHIM_INC/nlohmann/json.hpp" ] || { echo "missing vendored nlohmann/json.hpp"; exit 1; }

# ---- 1) 组装对外编译面（来自本仓 vendored include 快照） ----
rm -rf "$BUILD"
mkdir -p "$BUILD/include/openjiuwen" "$BUILD/lib"
cp -a "$SHIM_INC"/. "$BUILD/include/"
cp "$CAPI_INC/openjiuwen/openjiuwen.h" "$BUILD/include/openjiuwen/"
echo "[1/4] include face assembled: $(find "$BUILD/include" -name '*.h' | wc -l) headers"

# ---- 2) 宿主机 capi 静态库（cargo 增量构建：源码变更后自动重建，勿用存在性判断跳过） ----
# crate-type 含 staticlib，cargo build 同时产出 .so 与 .a；本脚本只消费 .a。
export PATH="${CARGO_HOME:-$HOME/.cargo}/bin:$PATH"
(cd "$CORE" && cargo build -p openjiuwen-capi --target x86_64-unknown-linux-gnu --release)
CAPI_A="$CAPI_TGT/libopenjiuwen_capi.a"
[ -f "$CAPI_A" ] || { echo "missing capi staticlib: $CAPI_A"; exit 1; }
echo "[2/4] capi staticlib: $(ls -l "$CAPI_A" | awk '{print $5}') bytes"

# ---- 3) 编译 shim 共享库 ----
# 注意：AnyValue.h 的递归 variant（vector<AnyValue>/map<string,AnyValue> 分支）只有
# libc++ 家族能编（libstdc++ 的 variant traits 要求完整类型）——OHOS 侧本就是
# libc++，宿主机验证必须同族：clang++ -stdlib=libc++。
CXX=${CXX:-clang++}
CXXFLAGS=(-std=c++17 -fPIC -fvisibility=hidden -O1 -gdwarf-4 -Wall -stdlib=libc++
          -I/usr/lib/llvm-14/include/c++/v1 "-I$BUILD/include")
SRCS=("$STAGE/src/anyvalue.cpp" "$STAGE/src/message.cpp" "$STAGE/src/tool_bridge.cpp"
      "$STAGE/src/component_bridge.cpp" "$STAGE/src/workflow_bridge.cpp" "$STAGE/src/registry.cpp"
      "$STAGE/src/agent_bridge.cpp" "$STAGE/src/prompt_hook_bridge.cpp" "$STAGE/src/trace_bridge.cpp")
# capi 静态合入：--exclude-libs,ALL 把静态库符号（含 openjiuwen_* 与 Rust std）
# 全部隐藏，导出面只剩 shim 头文件经 SET_VISIBLE 显式导出的部分；
# -lpthread/-lm/-ldl 是 Rust staticlib 的系统库需求（unwind 由 clang++ 默认
# 携带的 libgcc_s 提供）。
"$CXX" "${CXXFLAGS[@]}" -shared "${SRCS[@]}" -o "$BUILD/lib/libjiuwen_core.z.so" \
    -Wl,-soname,libjiuwen_core.z.so \
    "$CAPI_A" -Wl,--exclude-libs,ALL -lc++ -lc++abi -ldl -lpthread -lm
echo "[3/4] shim so built: $(ls -l "$BUILD/lib/libjiuwen_core.z.so" | awk '{print $5}') bytes"

# 合并自检：NEEDED 不得再依赖 capi；openjiuwen_* 不得泄漏到动态符号表。
if readelf -d "$BUILD/lib/libjiuwen_core.z.so" | grep -q 'libopenjiuwen_capi'; then
    echo "FAIL: shim still has NEEDED libopenjiuwen_capi.so"; exit 1
fi
if nm -D --defined-only "$BUILD/lib/libjiuwen_core.z.so" | grep -q 'openjiuwen_'; then
    echo "FAIL: openjiuwen_* symbols leaked into shim exports"; exit 1
fi
echo "      merged-check: no NEEDED capi, no openjiuwen_* leaks"

# ---- 4) 自测（只 include 组装面 + 只链接 shim —— tvservice 的链接视角） ----
"$CXX" "${CXXFLAGS[@]}" "$STAGE/tools/shim_selftest.cpp" -o "$BUILD/shim_selftest" \
    -L"$BUILD/lib" -Wl,-l:libjiuwen_core.z.so -Wl,-rpath,'$ORIGIN/lib' -lc++ -lc++abi
echo "[4/4] selftest built"

cd "$BUILD" && ./shim_selftest
