#!/usr/bin/env bash
# napi-tiers.sh — napi 四档 / 逐刀 / 生成物对账（CI 矩阵）
#   《jiuwen-core-feature切分-方案与计划》§13 / §16.2 / §18
#
# 干什么
#   ① 四档 host `cargo check --lib`（`l0` / `l1` / `l2` / 默认档）——napi 侧 cfg 自洽：
#      `#[cfg(feature = "F")]` 若落漏一处（少 gate 一个引用、或刀间引用没带 feature
#      依赖），host 这步就红。**注意**：注册表（`module_init`）整体 `#[cfg(target_env
#      = "ohos")]`，本步**拦不住**注册行的 cfg 错——那条只有真 OHOS 交叉编译能拦
#      （§18 ①，CI 无 OHOS SDK，故为**发布前手工线**）。
#   ② 逐刀 = **`l0` + 单刀**（O(n)，n = 13）。napi 的**底座不是一把刀**（8 文件恒在、
#      无 cfg），底座要 core 的 `l0` 面（session / context / models-core / tools-core /
#      store-core）⇒ **「刀单独开」不是合法配置**，最小可编集是 `l0 ∪ {K}`。这一臂
#      抓的是「刀 K 的文件体引用了别刀模块、feature 依赖没带上」——即 §13.4 的四条边。
#      `--quick` 跳过。
#   ③ 名字门禁 `arch_napi_naming`——含 **`generated_surfaces_match_every_tier`**：
#      逐档跑 `gen_napi_surfaces.py names --profile X`，与 `surfaces.toml` 展开的期望
#      名集两向对账（§16.2 plan A：d.ts / ets 是**生成物**，真相在 surfaces.toml）。
#
# 口径
#   * 一律 `--lib`（napi 的 test 构建会带入 `#[cfg(test)]` 段，不作数）。
#   * OHOS 侧（真 .so 逐档）**不在本脚本**：CI 不装 OHOS SDK；逐档 `.so` 体积基线
#     记录在方案 §18 ④（本机 aarch64-unknown-linux-ohos 实测）。
#
# 用法
#   scripts/ci/napi-tiers.sh            # ①②③
#   scripts/ci/napi-tiers.sh --quick    # ①③（无逐刀）
#
# 退出码：0 全绿；1 有红；2 用法错误。
set -uo pipefail
cd "$(dirname "$0")/../.."

PKG=openjiuwen-napi
quick=0
while [ $# -gt 0 ]; do
    case "$1" in
        --quick) quick=1; shift ;;
        -h | --help) sed -n '2,32p' "$0"; exit 0 ;;
        *) echo "unknown arg: $1" >&2; exit 2 ;;
    esac
done

# 13 把能力刀（与 core §3.1 严格同名；《…feature切分…》§14）。
KNIVES="react_agent controller_agent models tools store plugin memory workflow runner a2a_client a2a_server duplex_agent multi_agent"
TIERS="l0 l1 l2" # 默认档另跑（无 --no-default-features）

fail=0
run() {
    local label="$1"; shift
    if "$@" >/tmp/napi-tiers.$$.log 2>&1; then
        echo "  ok   $label"
    else
        echo "  FAIL $label"
        tail -n 20 /tmp/napi-tiers.$$.log | sed 's/^/       /'
        fail=1
    fi
}

echo "① 四档（host cargo check --lib）"
for t in $TIERS; do
    run "tier $t" cargo check -p "$PKG" --lib --no-default-features --features "$t"
done
run "tier default" cargo check -p "$PKG" --lib

if [ "$quick" -eq 0 ]; then
    echo "② 逐刀 = l0 + 单刀（host cargo check --lib）"
    for k in $KNIVES; do
        run "knife l0+$k" cargo check -p "$PKG" --lib --no-default-features --features "l0,$k"
    done
else
    echo "② 逐刀：--quick 跳过"
fi

echo "③ 名字门禁（含逐档生成物对账）"
run "arch_napi_naming" cargo test -p "$PKG" --test arch_napi_naming

rm -f /tmp/napi-tiers.$$.log
if [ "$fail" -eq 0 ]; then
    echo "napi-tiers: ALL GREEN"
else
    echo "napi-tiers: FAILURES PRESENT" >&2
fi
exit "$fail"
