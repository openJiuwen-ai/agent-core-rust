#!/usr/bin/env bash
# wsl-shim-ohos.sh — 路线 B' shim 的 OHOS aarch64 交叉编译验证
# A. 重建 aarch64 capi（含 workflow.rs 执行序修复；完整交叉环境同 wsl-build-capi-v2.sh）
# B. 交叉编译 shim → libjiuwen_core_shim.z.so（libc++/musl，-fvisibility=hidden）
# C. 符号面：导出数 + 业务符号零缺失检查 + undefined 面
# 产物：本目录 build-ohos/ 下（已 .gitignore）
# 外部路径（环境变量可覆盖，默认值对应 limeijie 构建机）：
#   JIUWEN_CORE_TREE —— 本仓的 WSL 检出/构建树（aarch64 capi 在此构建）
#   OHOS_LLVM        —— OHOS prebuilts clang 根（bin/clang、bin/llvm-nm…）
#   OHOS_NDK         —— OHOS NDK sysroot 根
#   JIUWEN_LITE_ROOT —— tvservice OHOS 树 third_party 根（jiuwen-lite 15 头 + nlohmann）
# 注意：会在 $JIUWEN_CORE_TREE/.cargo/config.toml 写入 ohos target 链接配置（幂等重写）
set -uo pipefail

# 构建机 rustup 环境（limeijie WSL 专用；他机已有 cargo 环境可删这段）
if [ -d /home/limeijie/.rustup ]; then
  export HOME=/home/limeijie
  export RUSTUP_HOME="$HOME/.rustup"
  export CARGO_HOME="$HOME/.cargo"
  export PATH="$CARGO_HOME/bin:$HOME/.local/bin:/usr/local/bin:/usr/bin:/bin"
fi

TREE=${JIUWEN_CORE_TREE:-/home/limeijie/jiuwen-core-build}
OHLLVM=${OHOS_LLVM:-/home/limeijie/project/ohos_build/oh_5_0_3/openharmony/prebuilts/clang/ohos/linux-x86_64/llvm}
LLVM="$OHLLVM/bin"
NDK=${OHOS_NDK:-/home/limeijie/ohos-ndk}
STAGE=$(cd "$(dirname "$0")" && pwd)   # shim 本目录（脚本自相对，任意检出位置可跑）
LITE=${JIUWEN_LITE_ROOT:-/mnt/c/Users/lee/jiuwen-hiagent/tvservice/services/server/third_party}/jiuwen-lite/include
NLOH=${JIUWEN_LITE_ROOT:-/mnt/c/Users/lee/jiuwen-hiagent/tvservice/services/server/third_party}
OUT=${SHIM_OUT:-$STAGE/build-ohos}
mkdir -p "$OUT/lib"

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

# .cargo/config.toml 已由 wsl-build-capi-v2.sh 写好（linker/ohos target flags）；幂等重写。
cat > "$TREE/.cargo/config.toml" <<EOF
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

echo "=== A. rebuild aarch64 capi (release) ==="
cd "$TREE"
cargo build --release --target aarch64-unknown-linux-ohos -p openjiuwen-capi 2>&1 | tail -2
CAPI_SO="$TREE/target/aarch64-unknown-linux-ohos/release/libopenjiuwen_capi.so"
ls -l "$CAPI_SO"
cp -f "$CAPI_SO" "$OUT/lib/"

echo
echo "=== B. cross-compile shim (aarch64-linux-ohos + libc++) ==="
INC="$OUT/include"
rm -rf "$INC"
mkdir -p "$INC/common/trace" "$INC/common/hook" "$INC/llm" "$INC/openjiuwen"
cp "$LITE"/*.h "$INC/"
cp "$LITE"/common/trace/*.h "$INC/common/trace/"
cp "$STAGE"/include/llm/Message.h "$INC/llm/"
cp "$STAGE"/include/common/hook/PromptHook.h "$INC/common/hook/"
cp "$TREE/crates/openjiuwen-capi/include/openjiuwen/openjiuwen.h" "$INC/openjiuwen/"

CXXFLAGS="--target=aarch64-linux-ohos --sysroot=$NDK/sysroot -std=c++17 -fPIC \
  -fvisibility=hidden -O1 -stdlib=libc++ -I$INC -I$NLOH -I$NLOH/nlohmann"
SRCS="$STAGE/src/anyvalue.cpp $STAGE/src/message.cpp $STAGE/src/tool_bridge.cpp \
      $STAGE/src/component_bridge.cpp $STAGE/src/workflow_bridge.cpp $STAGE/src/registry.cpp \
      $STAGE/src/agent_bridge.cpp $STAGE/src/prompt_hook_bridge.cpp $STAGE/src/trace_bridge.cpp"
"$LLVM/clang++" $CXXFLAGS -shared $SRCS -o "$OUT/lib/libjiuwen_core_shim.z.so" \
    -L"$OUT/lib" -l:libopenjiuwen_capi.so -Wl,-rpath,'$ORIGIN' 2>&1 | head -30
RC=$?
echo "clang++ exit=$RC"
ls -l "$OUT/lib/libjiuwen_core_shim.z.so" 2>/dev/null
file "$OUT/lib/libjiuwen_core_shim.z.so" 2>/dev/null

echo
echo "=== C. symbol face ==="
"$LLVM/llvm-nm" -D --defined-only "$OUT/lib/libjiuwen_core_shim.z.so" 2>/dev/null | awk '$2=="T"||$2=="W"||$2=="V"||$2=="D"||$2=="B"||$2=="R"{print $3}' | sort -u > "$OUT/shim-exports.txt"
echo "shim exports: $(wc -l < "$OUT/shim-exports.txt")"
"$LLVM/llvm-nm" -D --undefined-only "$OUT/lib/libjiuwen_core_shim.z.so" 2>/dev/null | awk '{print $2}' | sort -u > "$OUT/shim-undefined.txt"
echo "shim undefined: $(wc -l < "$OUT/shim-undefined.txt")"
echo "--- jiuwen/common 业务符号缺失检查（应为空） ---"
grep -E '_ZN6jiuwen|_ZN6common' "$OUT/shim-undefined.txt" | head -10 || echo "(none — 业务符号全部自含)"
echo "--- openjiuwen 依赖面 ---"
grep -c 'openjiuwen' "$OUT/shim-undefined.txt"
echo "--- capi 导出面复核（60） ---"
"$LLVM/llvm-nm" -D --defined-only "$OUT/lib/libopenjiuwen_capi.so" | awk '$2=="T"{print $3}' | grep -c '^openjiuwen_'
