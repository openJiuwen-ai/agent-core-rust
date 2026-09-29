#!/usr/bin/env bash
# 对照：旧库（libjiuwen_core.z.so）导出面 vs shim（libjiuwen_core_shim.z.so）导出面
# 输出：交集覆盖率 + 旧库有而 shim 无的差集（按类聚合，评估 tvservice 是否需要）
# 外部路径（环境变量可覆盖，默认值对应 limeijie 构建机）：
#   OHOS_LLVM     —— OHOS prebuilts clang 根（取 bin/llvm-nm）
#   SHIM_OLD_LIB  —— 旧版 libjiuwen_core.z.so（deploy-pkg 里的原厂库）
#   SHIM_NEW_LIB  —— 新 shim 产物（默认取本目录 build-ohos/lib/，先跑 wsl-shim-ohos.sh）
set -uo pipefail
OHLLVM=${OHOS_LLVM:-/home/limeijie/project/ohos_build/oh_5_0_3/openharmony/prebuilts/clang/ohos/linux-x86_64/llvm}
NM="$OHLLVM/bin/llvm-nm"
OLD=${SHIM_OLD_LIB:-/mnt/c/Users/lee/jiuwen-hiagent/deploy-pkg/vendor/lib64/libjiuwen_core.z.so}
STAGE=$(cd "$(dirname "$0")" && pwd)
NEW=${SHIM_NEW_LIB:-$STAGE/build-ohos/lib/libjiuwen_core_shim.z.so}
OUT=${SHIM_OUT:-$STAGE/build-ohos}

"$NM" -D --defined-only "$OLD" | awk 'NF>=3{print $3}' | sort -u > "$OUT/old-exports.txt"
"$NM" -D --defined-only "$NEW" | awk 'NF>=3{print $3}' | sort -u > "$OUT/new-exports.txt"
OLDN=$(wc -l < "$OUT/old-exports.txt")
NEWN=$(wc -l < "$OUT/new-exports.txt")
echo "old exports: $OLDN / shim exports: $NEWN"

comm -12 "$OUT/old-exports.txt" "$OUT/new-exports.txt" > "$OUT/covered.txt"
comm -23 "$OUT/old-exports.txt" "$OUT/new-exports.txt" > "$OUT/missing.txt"
echo "covered (old ∩ shim): $(wc -l < "$OUT/covered.txt")  ($(( $(wc -l < "$OUT/covered.txt") * 100 / OLDN ))%)"
echo "missing (old - shim): $(wc -l < "$OUT/missing.txt")"

echo
echo "=== missing 按类聚合（demangle，去 STL 展开噪音） ==="
"$NM" -D --defined-only --demangle "$OLD" 2>/dev/null | grep -F -f <(sed 's/^/^/;s/$/$/' "$OUT/missing.txt") 2>/dev/null | head -0 || true
# 直接 demangle missing 列表
cat "$OUT/missing.txt" | c++filt | sed 's/(std::__h::[^)]*)/(...)/g; s/(.*//' | sort | uniq -c | sort -rn | head -40
