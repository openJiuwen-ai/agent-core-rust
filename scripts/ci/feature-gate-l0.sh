#!/usr/bin/env bash
# feature-gate-l0.sh — L0 档四项门禁
#   《jiuwen-core-feature切分-方案与计划》§7.3 / §8-7（首版四项，平台无关，本机与 CI 同一份）
#
# 四项断言（编号沿用 §8-7）
#   ① **依赖图断言**：l0 的 `cargo tree -e normal` 里不得出现"不该在的重物"——
#      `rmcp`（tools-mcp）/ `tiktoken-rs`（tokenizer-tiktoken）/ `rusqlite` +
#      `libsqlite3-sys`（store-sqlite）/ `redis`（store-redis），以及 P7a/P7b 出的
#      a2a 整链（`a2a-client-lf` / `a2a-server-lf` / `tonic` / `axum` / `h2` /
#      `prost` / `pbjson` / `aws-lc-*` / `reqwest v0.13`）。
#      **正对照必须同时成立**：同一条命令在 `l1` 上必须**非零**（否则是量法坏了，
#      不是刀生效了）。§8-7 记的实测基线：l0 **164** / l1 **227** / l2·full **244**。
#      `-e normal` **不可省**——本 crate 的 dev-dep `jiuwen_ctx` 钉 `full`，
#      `cargo tree` 默认并入 dev-dep demand ⇒ 不加就永远显示全量图（修订二十三）。
#   ② **体积线**：**默认档 × 四宿主**（P0.3 起的线，本脚本**委托**
#      `feature-gate-size.sh` 复跑，不重复实现）。**每档 × 每宿主**的 `.so` 线
#      （§7.3 ② 的完整形态）**暂缺**——四宿主的 core 依赖是硬钉 `features = ["full"]`
#      （P1.0），`--features openjiuwen-core/l0` 只会做并集（= full），**拿不到真 l0 的
#      `.so`**。该线要等宿主有各自的 `l0`/`l1`/`l2` 透传 feature——**属第二阶段
#      napi 的 NB7**（§13.2 已定四档同名）。故此处只记"代理线"：l0 的**依赖图计数**
#      回归线（`feature-gate-l0.baseline`）。
#   ③ **RSS 线**：l0 空跑 + 一段合成对话（真 l0 链接，见 `l0-rss-probe/`），
#      `VmRSS` **≤ 128MB**（§5.4 绝对上限）。
#   ④ **tiktoken 单例回归**（P0.5）：跑 core 内既有用例
#      `single_agent::runtime::budget::tests::bpe_table_is_shared_per_tokenizer_name`
#      ——钉住"同名共享一份表"（两份 o200k = 105MB，单这一项即击穿 128MB）。注意它
#      **不在 l0 档内**（l0 默认不开 `tokenizer-tiktoken`，§3.4 硬约束 2），故这一条按
#      `full`（= 测试口径，dev-dep 恒全量）跑，钉的是**行为**而非 L0 产物。
#
# 用法
#   scripts/ci/feature-gate-l0.sh                # 四项全跑
#   scripts/ci/feature-gate-l0.sh --no-size      # 跳过 ②（本机快跑；CI 不要跳）
#   scripts/ci/feature-gate-l0.sh --no-rss       # 跳过 ③（探针要 build release）
#   scripts/ci/feature-gate-l0.sh --record       # 重记 ② 的依赖图基线（需先跑 ①）
#
# 退出码：0 全过；1 有断言红；2 用法错误。
set -uo pipefail
cd "$(dirname "$0")/../.."

BASELINE="scripts/ci/feature-gate-l0.baseline"
PROBE_DIR="scripts/ci/l0-rss-probe"
do_size=1
do_rss=1
record=0
while [ $# -gt 0 ]; do
    case "$1" in
        --no-size) do_size=0; shift ;;
        --no-rss) do_rss=0; shift ;;
        --record) record=1; shift ;;
        -h | --help) sed -n '2,42p' "$0"; exit 0 ;;
        *)
            echo "feature-gate-l0.sh: 未知参数 $1" >&2
            exit 2
            ;;
    esac
done

fail=0

# 依赖图（去重后的 `name vX.Y.Z` 行）——`-e normal` 必需，见脚本头。
graph() { # $1 = feature 档
    cargo tree -e normal -p openjiuwen-core --no-default-features --features "$1" \
        --prefix none 2>/dev/null | sed 's/ (\*)$//' | sort -u
}

echo "== ① 依赖图断言（l0）=="
g0=$(graph l0)
n0=$(printf '%s\n' "$g0" | grep -c .)
n1=$(graph l1 | grep -c .)
n2=$(graph l2 | grep -c .)
echo "  档位依赖图计数：l0=$n0  l1=$n1  l2=$n2"

FORBIDDEN='rmcp|tiktoken-rs|rusqlite|libsqlite3-sys|redis|a2a-client-lf|a2a-server-lf|tonic|axum|h2|prost|pbjson|aws-lc|shadow-rs'
bad=$(printf '%s\n' "$g0" | grep -E "^(rmcp|tiktoken-rs|rusqlite|libsqlite3-sys|redis|a2a-client-lf|a2a-server-lf|tonic|axum|h2|prost(-derive)?|pbjson(-types)?|aws-lc-[a-z-]+) v" || true)
# reqwest 两个版本并存：0.12 是 core 直接依赖（L0 恒在），0.13 是 SDK 面（须出图）
req13=$(printf '%s\n' "$g0" | grep -E '^reqwest v0\.13' || true)
if [ -n "$bad$req13" ]; then
    echo "  ✗ l0 仍带不该在的依赖："
    printf '%s\n%s\n' "$bad" "$req13" | grep . | sed 's/^/      /'
    fail=1
else
    echo "  ✓ l0 零命中：$FORBIDDEN（含 reqwest v0.13）"
fi

echo "  · 正对照（同一条量法在 l1 上必须非零）"
ctrl=$(graph l1 | grep -Ec '^(a2a-client-lf|tonic|axum|h2|prost) v' || true)
if [ "${ctrl:-0}" -gt 0 ]; then
    echo "  ✓ l1 命中 $ctrl 项（量法有效：l0 的零命中是真零命中）"
else
    echo "  ✗ l1 也零命中 —— 是量法坏了（`-e normal` 漏了？），不是刀生效了"
    fail=1
fi

echo
echo "== ② 体积线 =="
if [ "$record" = 1 ]; then
    {
        echo "# scripts/ci/feature-gate-l0.baseline — 由 feature-gate-l0.sh --record 生成"
        echo "#"
        echo '# 口径：cargo tree -e normal --prefix none | sort -u | grep -c .（-e normal 必需，'
        echo '#       否则 dev-dep jiuwen_ctx（钉 full）会把图污染成全量；修订二十三）'
        echo "# 记录于：$(date -u +%Y-%m-%dT%H:%M:%SZ)  host=$(rustc -vV | awk '/^host:/ {print $2}')"
        echo "# rustc：$(rustc --version)"
        echo "# 阈值：+2% 告警、+10% 失败（同 feature-gate-size.sh 的理由：一次 ≥10% 的跳变只可能是"
        echo "#       「重依赖被拉回图里」或「某刀没生效」，都该让 CI 红）"
        echo "# 行格式：tier<TAB>node_count"
        printf 'l0\t%s\nl1\t%s\nl2\t%s\n' "$n0" "$n1" "$n2"
    } >"$BASELINE.tmp"
    mv "$BASELINE.tmp" "$BASELINE"
    echo "  已记录依赖图基线 → $BASELINE（l0=$n0 l1=$n1 l2=$n2）"
else
    if [ -f "$BASELINE" ]; then
        printf '  %-5s %10s %10s %9s  %s\n' tier baseline current delta verdict
        while IFS=$'\t' read -r tier prev; do
            case "$tier" in '' | '#'*) continue ;; esac
            case "$tier" in l0) cur=$n0 ;; l1) cur=$n1 ;; l2) cur=$n2 ;; *) continue ;; esac
            read -r delta verdict <<<"$(awk -v c="$cur" -v p="$prev" 'BEGIN {
                d = (c - p) * 100.0 / p
                v = (d >= 10.0) ? "FAIL(≥10%：重依赖回图 / 刀没生效)" \
                  : (d >= 2.0) ? "warn(超回归线)" \
                  : (d <= -3.0) ? "smaller(变小——确认不是刀掉了一半)" : "ok"
                printf "%+.2f%% %s", d, v
            }')"
            printf '  %-5s %10s %10s %9s  %s\n' "$tier" "$prev" "$cur" "$delta" "$verdict"
            case "$verdict" in FAIL*) fail=1 ;; esac
        done <"$BASELINE"
    else
        echo "  无基线文件 $BASELINE（跑一次 --record 建）；本次仅打印计数。"
    fi
fi

echo "  · 每档 × 每宿主 .so 线：**暂缺**（宿主硬钉 full，见脚本头 ② 与 §8-7）——属第二阶段 napi NB7"
if [ "$do_size" = 1 ]; then
    echo "  · 默认档 × 四宿主 .so 线：委托 feature-gate-size.sh"
    if bash scripts/ci/feature-gate-size.sh; then :; else
        echo "  ✗ 体积线失败（详见上）"
        fail=1
    fi
fi

echo
echo "== ③ RSS 线（l0 空跑 + 合成对话，≤ 128MB）=="
if [ "$do_rss" = 0 ]; then
    echo "  （--no-rss，跳过）"
else
    # 分两步：先 `build`（**吞掉编译期噪声**——l0 档有 600+ 条 warning，混进来会把
    # 门禁输出淹掉），再**直接跑产物**。产物落在根 target（复用工作区的 release 缓存）。
    if build_log=$(CARGO_TARGET_DIR="$PWD/target" cargo build --release --quiet \
        --manifest-path "$PROBE_DIR/Cargo.toml" 2>&1); then
        if probe_out=$("$PWD/target/release/l0-rss-probe" 2>&1); then
            printf '%s\n' "$probe_out" | sed 's/^/  /'
        else
            printf '%s\n' "$probe_out" | sed 's/^/  /'
            echo "  ✗ RSS 探针超线（见上）"
            fail=1
        fi
    else
        echo "  ✗ RSS 探针编译失败："
        printf '%s\n' "$build_log" | grep -E '^error' | head -8 | sed 's/^/      /'
        fail=1
    fi
fi

echo
echo "== ④ tiktoken 单例回归（P0.5 的行为线；按 full 跑，见脚本头）=="
t_out=$(cargo test -p openjiuwen-core --lib --quiet \
    single_agent::runtime::budget::tests::bpe_table_is_shared_per_tokenizer_name 2>&1)
if printf '%s' "$t_out" | grep -q "test result: ok"; then
    printf '%s\n' "$t_out" | grep -E "test result" | sed 's/^/  ✓ /'
else
    echo "  ✗ 用例未通过："
    printf '%s\n' "$t_out" | tail -12 | sed 's/^/      /'
    fail=1
fi

echo
if [ "$fail" = 1 ]; then
    echo "✗ L0 门禁有红（见上）。"
    exit 1
fi
echo "✓ L0 门禁四项全过。"
