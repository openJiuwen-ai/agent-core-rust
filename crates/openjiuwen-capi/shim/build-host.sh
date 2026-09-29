#!/bin/bash
# 路线 B' shim 宿主机闭环构建（WSL Ubuntu 22.04 + clang++/libc++ + 宿主版 libopenjiuwen_capi.so）
# 产物（本目录 build-host/ 下，已 .gitignore）：
#   build-host/lib/libjiuwen_core_shim.so   —— shim 共享库
#   build-host/lib/libopenjiuwen_capi.so    —— 宿主版 capi（从 cargo target 拷入）
#   build-host/shim_selftest                —— 26 项闭环自测可执行
# 用法：wsl bash /mnt/c/<repo>/crates/openjiuwen-capi/shim/build-host.sh
# 外部路径（环境变量可覆盖，默认值对应 limeijie 构建机）：
#   JIUWEN_CORE_TREE —— 本仓的 WSL 检出/构建树（cargo 构建宿主版 capi 用）
#   JIUWEN_LITE_ROOT —— tvservice OHOS 树 third_party 根（jiuwen-lite 15 头 + nlohmann/json.hpp）
set -euo pipefail

STAGE=$(cd "$(dirname "$0")" && pwd)   # shim 本目录（脚本自相对，任意检出位置可跑）
LITE=${JIUWEN_LITE_ROOT:-/mnt/c/Users/lee/jiuwen-hiagent/tvservice/services/server/third_party}/jiuwen-lite/include
NLOH=${JIUWEN_LITE_ROOT:-/mnt/c/Users/lee/jiuwen-hiagent/tvservice/services/server/third_party} # <nlohmann/json.hpp> 的解析根
CORE=${JIUWEN_CORE_TREE:-/home/limeijie/jiuwen-core-build}
CAPI_INC=$CORE/crates/openjiuwen-capi/include
CAPI_TGT=$CORE/target/x86_64-unknown-linux-gnu/release
BUILD="$STAGE/build-host"

# ---- 0) 依赖检查 ----
for d in "$STAGE/src" "$STAGE/tools" "$STAGE/include" "$LITE" "$NLOH" "$CAPI_INC"; do
    [ -d "$d" ] || { echo "missing dir: $d"; exit 1; }
done

# ---- 1) 组装对外编译面 = jiuwen-lite 15 头（原样）+ PromptHook.h + llm/Message.h ----
rm -rf "$BUILD"
mkdir -p "$BUILD/include/common/trace" "$BUILD/include/common/hook" \
         "$BUILD/include/llm" "$BUILD/include/openjiuwen" "$BUILD/lib"
cp "$LITE"/*.h "$BUILD/include/"
cp "$LITE"/common/trace/*.h "$BUILD/include/common/trace/"
cp "$STAGE"/include/llm/Message.h "$BUILD/include/llm/"
cp "$STAGE"/include/common/hook/PromptHook.h "$BUILD/include/common/hook/"
cp "$CAPI_INC/openjiuwen/openjiuwen.h" "$BUILD/include/openjiuwen/"
echo "[1/4] include face assembled: $(find "$BUILD/include" -name '*.h' | wc -l) headers"

# ---- 2) 宿主机 capi 库（cargo 增量构建：源码变更后自动重建，勿用存在性判断跳过） ----
export HOME=${HOME:-/home/limeijie}
export RUSTUP_HOME=$HOME/.rustup
export CARGO_HOME=$HOME/.cargo
export PATH="$CARGO_HOME/bin:$PATH"
(cd "$CORE" && cargo build -p openjiuwen-capi --target x86_64-unknown-linux-gnu --release)
cp "$CAPI_TGT/libopenjiuwen_capi.so" "$BUILD/lib/"
echo "[2/4] capi so: $(ls -l "$BUILD/lib/libopenjiuwen_capi.so" | awk '{print $5}') bytes"

# ---- 3) 编译 shim 共享库 ----
# 注意：AnyValue.h 的递归 variant（vector<AnyValue>/map<string,AnyValue> 分支）只有
# libc++ 家族能编（libstdc++ 的 variant traits 要求完整类型）——OHOS 侧本就是
# libc++，宿主机验证必须同族：clang++ -stdlib=libc++。
CXX=clang++
CXXFLAGS="-std=c++17 -fPIC -fvisibility=hidden -O1 -gdwarf-4 -Wall -stdlib=libc++ \
          -I/usr/lib/llvm-14/include/c++/v1 -I$BUILD/include -I$NLOH -I$NLOH/nlohmann"
SRCS="$STAGE/src/anyvalue.cpp $STAGE/src/message.cpp $STAGE/src/tool_bridge.cpp \
      $STAGE/src/component_bridge.cpp $STAGE/src/workflow_bridge.cpp $STAGE/src/registry.cpp \
      $STAGE/src/agent_bridge.cpp $STAGE/src/prompt_hook_bridge.cpp $STAGE/src/trace_bridge.cpp"
$CXX $CXXFLAGS -shared $SRCS -o "$BUILD/lib/libjiuwen_core_shim.so" \
    -L"$BUILD/lib" -lopenjiuwen_capi -Wl,-rpath,'$ORIGIN' -lc++ -lc++abi
echo "[3/4] shim so built: $(ls -l "$BUILD/lib/libjiuwen_core_shim.so" | awk '{print $5}') bytes"

# ---- 4) 自测（只 include 组装面 + 只链接 shim —— tvservice 的链接视角） ----
$CXX $CXXFLAGS "$STAGE/tools/shim_selftest.cpp" -o "$BUILD/shim_selftest" \
    -L"$BUILD/lib" -ljiuwen_core_shim -lopenjiuwen_capi -Wl,-rpath,'$ORIGIN/lib' -lc++ -lc++abi
echo "[4/4] selftest built"

cd "$BUILD" && ./shim_selftest
