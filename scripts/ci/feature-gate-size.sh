#!/usr/bin/env bash
# feature-gate-size.sh — 设备侧体积基线「钉线」脚本
#   《jiuwen-core-feature切分-方案与计划》§7.3 ② / §8-7
#
# 口径
#   量的是**四宿主的真实设备产物**：`cargo build --release` 出的 cdylib `.so`，
#   即 `libopenjiuwen_capi.so` / `libjiuwenrust_core.so`(py) /
#   `libjiuwenrust_jni.so` / `libjiuwenrust_napi.so`。
#   这就是设备侧主口径（§2.4(b)），也是 §7.3「每档 × 每宿主」里「宿主」那一维。
#
#   本脚本当前钉的是**默认档**（各宿主 manifest 各自声明的 core features——
#   四家一律 `default-features = false, features = ["full"]`，P1.0 起；P8 再把档位显式化）。
#   **L0/L1 自 P5 起已能编过**（`duplex_agent` 刀收口：`pub mod duplexagent;` 整模块门控 +
#   runner 的 team 面随 `multi_agent` + a2a/server 的宿主执行器一簇随 `a2a_server`），
#   故 §8-7 原定的「先钉 `l0` 单线」可续做——本脚本仍只钉默认档，L0/L1/L2 的线为后续回填
#   （待办记在 §8-7）。
#
#   体积**不含符号表**：`[profile.release] strip = "symbols"`（P0.1）已在 profile 里，
#   所以本线是 strip 后的线。strip 前的历史值见 §2.4(b) 第 4 条——
#   **两者不可混算**（strip 占 21–23%，混算会把 strip 的收益记到 feature 头上）。
#
# 用法
#   scripts/ci/feature-gate-size.sh                 # 比对（≥+2% 告警；仅 --strict 下失败）
#   scripts/ci/feature-gate-size.sh --strict        # ≥+2% 即失败
#   scripts/ci/feature-gate-size.sh --record        # 重新记录基线（四个宿主全量）
#   scripts/ci/feature-gate-size.sh --hosts capi,py # 只跑部分宿主（本机快跑；不得用于 --record）
#
# 阈值为什么是「2% 告警 / 10% 失败」
#   2% 是 §8-7 定的**回归线**：只表达「比上一版大了」，用来在日志里留下趋势。
#   10% 才是**实质失败线**——判据不是拍出来的：strip 的量子就是 21–23%，
#   所以一次 ≥10% 的跳变只可能是两个原因之一：① 符号表回来了（profile 被改回去，
#   或构建后 strip 被去掉）；② 某把刀没生效/依赖被拉回（重依赖重新进图）。
#   两类都是「真的坏了」，值得让 CI 红；2~10% 之间的漂移多为代码增长，只告警。
#
# 退出码：0 正常；1 实质失败（--strict 下的超线 / 产物缺失）；2 用法错误。
set -euo pipefail
cd "$(dirname "$0")/../.."

HOSTS_ALL=(capi py jni napi)
BASELINE="scripts/ci/feature-gate-size.baseline"

record=0
strict=0
hosts=("${HOSTS_ALL[@]}")

usage() { sed -n '2,48p' "$0"; }

while [ $# -gt 0 ]; do
    case "$1" in
        --record) record=1; shift ;;
        --strict) strict=1; shift ;;
        --hosts)
            IFS=, read -r -a hosts <<<"$2"
            shift 2
            ;;
        -h | --help)
            usage
            exit 0
            ;;
        *)
            echo "feature-gate-size.sh: 未知参数 $1" >&2
            usage >&2
            exit 2
            ;;
    esac
done

if [ "$record" = 1 ] && [ "${#hosts[@]}" != "${#HOSTS_ALL[@]}" ]; then
    echo "feature-gate-size.sh: --record 必须跑全四个宿主（收到的：${hosts[*]}）" >&2
    exit 2
fi

artifact() {
    case "$1" in
        capi) echo target/release/libopenjiuwen_capi.so ;;
        py) echo target/release/libjiuwenrust_core.so ;;
        jni) echo target/release/libjiuwenrust_jni.so ;;
        napi) echo target/release/libjiuwenrust_napi.so ;;
        *)
            echo "unknown host: $1" >&2
            exit 2
            ;;
    esac
}

pkgs=()
for h in "${hosts[@]}"; do pkgs+=(-p "openjiuwen-$h"); done

echo "== 构建四宿主（release，profile 已含 strip = \"symbols\"）=="
cargo build --locked --release "${pkgs[@]}"

# 段分解：只取与设备侧体积直接相关的几段（§2.4(b) 的同名口径）。
# `.text` 是自有+依赖的代码；`.rodata`/`.gcc_except_table`/`.eh_frame` 是只读数据
# 与展开表（轻档位里这些"固定税"占比更高，§2.4(b) 第 2 条）。
SEGS='.text .rodata .gcc_except_table .eh_frame .bss'
seg_of() { # $1=so  $2=section
    size -A "$1" | awk -v want="$2" '$1 == want { print $2; found = 1 } END { if (!found) print 0 }'
}

bytes_of() { stat -c%s "$1"; }

line() { printf '%s\t%s' "$1" "$2"; }

if [ "$record" = 1 ]; then
    rustc_v=$(rustc --version)
    triple=$(rustc -vV | awk '/^host:/ {print $2}')
    {
        echo "# scripts/ci/feature-gate-size.baseline — 由 feature-gate-size.sh --record 生成"
        echo "#"
        echo "# 口径：四宿主 release cdylib（设备真实产物），[profile.release] strip = \"symbols\"（P0.1）"
        echo "#       ——即 **strip 后**的线；strip 前的历史值见方案 §2.4(b) 第 4 条，两者不可混算。"
        echo "# 宿主档位：默认（各宿主 manifest 声明 default-features = false, features = [\"duplex\"]；P8 起为 full）"
        echo "# 记录于：$(date -u +%Y-%m-%dT%H:%M:%SZ)  host=$triple"
        echo "# rustc：$rustc_v"
        echo "# 行格式：host<TAB>bytes<TAB>.text<TAB>.rodata<TAB>.gcc_except_table<TAB>.eh_frame<TAB>.bss"
        echo "#"
        echo "# 版本漂移提醒：换 rustc / 换 binutils 都可能让数字小幅变动。2% 只告警、10% 才失败（见脚本头），"
        echo "# 就是为了让这类漂移不误伤；确认漂移无害后跑一次 --record 把基线抬到新工具链上。"
        for h in "${HOSTS_ALL[@]}"; do
            so=$(artifact "$h")
            [ -f "$so" ] || {
                echo "feature-gate-size.sh: 缺产物 $so" >&2
                exit 1
            }
            row=$(line "$h" "$(bytes_of "$so")")
            for s in $SEGS; do row="$row"$'\t'"$(seg_of "$so" "$s")"; done
            echo "$row"
        done
    } >"$BASELINE.tmp"
    mv "$BASELINE.tmp" "$BASELINE"
    echo "已记录基线 → $BASELINE"
    if command -v column >/dev/null 2>&1; then
        column -t -s$'\t' "$BASELINE" | sed 's/^/  /'
    else
        sed 's/^/  /' "$BASELINE"
    fi
    exit 0
fi

[ -f "$BASELINE" ] || {
    echo "feature-gate-size.sh: 无基线文件 $BASELINE（先跑 --record）" >&2
    exit 1
}

if [ -n "$(sed -n 's/^# rustc：//p' "$BASELINE")" ]; then
    rec_v=$(sed -n 's/^# rustc：//p' "$BASELINE")
    cur_v=$(rustc --version)
    [ "$rec_v" = "$cur_v" ] || echo "⚠ 工具链与基线不同：基线 $rec_v / 当前 $cur_v（漂移请见脚本头）"
fi

echo
echo "== 设备侧体积（默认档 × 四宿主；基线 → 当前）=="
printf '%-6s %14s %14s %9s  %s\n' host baseline current delta verdict

worst=""
failed=0
for h in "${hosts[@]}"; do
    so=$(artifact "$h")
    [ -f "$so" ] || {
        echo "feature-gate-size.sh: 缺产物 $so" >&2
        exit 1
    }
    cur=$(bytes_of "$so")
    prev=$(awk -F'\t' -v h="$h" '$1 == h { print $2 }' "$BASELINE")
    if [ -z "$prev" ]; then
        printf '%-6s %14s %14s %9s  %s\n' "$h" '-' "$cur" '-' '无基线（该宿主未记录）'
        continue
    fi
    read -r delta verdict <<<"$(awk -v c="$cur" -v p="$prev" -v strict="$strict" 'BEGIN {
        d = (c - p) * 100.0 / p
        v = (d >= 10.0) ? "FAIL(≥10%：符号表回来了 / 依赖被拉回)" \
          : (d >= 2.0) ? ((strict == 1) ? "FAIL(--strict：超回归线)" : "warn(超回归线)") \
          : (d <= -2.0) ? "smaller(变小——确认不是刀掉了一半)" : "ok"
        printf "%+.2f%% %s", d, v
    }')"
    printf '%-6s %14s %14s %9s  %s\n' "$h" "$prev" "$cur" "$delta" "$verdict"
    case "$verdict" in FAIL*) failed=1 ;; esac
done

echo
if [ "$failed" = 1 ]; then
    echo "✗ 体积门禁失败（实质跳变，不是工具链漂移）——先看是符号表回来了还是某刀没生效。"
    exit 1
fi
echo "✓ 体积线在回归线内（≥+2% 的项已在上面标 warn）。"
