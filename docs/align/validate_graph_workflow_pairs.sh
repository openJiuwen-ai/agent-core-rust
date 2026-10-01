#!/usr/bin/env bash
# 校验 graph/workflow 移植映射表（docs/align/graph_workflow_pairs.tsv）。
#
# 检查三件事:
#   1. 表格式合法（3 列、状态取值在允许集内）
#   2. python_rel 在 Python 基准仓里真实存在（除非为 `-`）
#   3. rust_rel 要么已存在（则状态不应是 planned），要么不存在（则状态不应是 aligned）
#
# 用法:
#   bash docs/align/validate_graph_workflow_pairs.sh
# 环境变量:
#   PY_ROOT   Python 基准仓的 openjiuwen/core 路径
#             默认 $HOME/code/agent-core/openjiuwen/core
#             （可用 JIUWEN_PY_ROOT 覆盖；未设置且路径不存在时跳过第 2 项检查）
set -uo pipefail

HERE="$(cd "$(dirname "$0")" && pwd)"
ROOT="$(cd "$HERE/../.." && pwd)"
PAIRS="$HERE/graph_workflow_pairs.tsv"
RUST_ROOT="$ROOT/crates/openjiuwen-core/src"
PY_ROOT="${JIUWEN_PY_ROOT:-$HOME/code/agent-core/openjiuwen/core}"

[ -f "$PAIRS" ] || { echo "missing $PAIRS" >&2; exit 1; }

err=0
n_total=0 n_py_ok=0 n_rust_ok=0 n_noport=0
declare -A STATUS_COUNT=()

echo "== graph/workflow 移植映射校验 =="
echo "   pairs : $PAIRS"
echo "   rust  : $RUST_ROOT"
if [ -d "$PY_ROOT" ]; then
    echo "   python: $PY_ROOT"
    CHECK_PY=1
else
    echo "   python: (未找到 $PY_ROOT，跳过 Python 侧存在性检查)"
    echo "           设置 JIUWEN_PY_ROOT 可启用，例如:"
    echo "           JIUWEN_PY_ROOT=/path/to/agent-core/openjiuwen/core bash $0"
    CHECK_PY=0
fi
echo

while IFS=$'\t' read -r py rust st; do
    # The TSV may be checked out with CRLF on Windows (git autocrlf); strip the
    # stray CR and any trailing blanks so the status comparison is exact.
    py="${py%$'\r'}"
    rust="${rust%$'\r'}"
    st="${st%$'\r'}"
    py="${py%"${py##*[![:space:]]}"}"
    rust="${rust%"${rust##*[![:space:]]}"}"
    st="${st%"${st##*[![:space:]]}"}"

    # 跳过注释与空行
    case "${py:-}" in ''|'#'*) continue;; esac
    [ -n "${rust:-}" ] || { echo "✗ 列数不足: [$py]"; err=1; continue; }

    n_total=$((n_total + 1))
    STATUS_COUNT["$st"]=$(( ${STATUS_COUNT["$st"]:-0} + 1 ))

    case "$st" in
        planned|aligned|superseded|noport) ;;
        *) echo "✗ 非法状态 '$st' (行: $py -> $rust)"; err=1;;
    esac

    # 1. Python 侧存在性
    if [ "$CHECK_PY" = 1 ] && [ "$py" != "-" ]; then
        if [ -f "$PY_ROOT/$py" ]; then
            n_py_ok=$((n_py_ok + 1))
        else
            echo "✗ Python 侧不存在: $py"
            err=1
        fi
    fi

    # 2. Rust 侧存在性与状态一致性
    if [ "$rust" != "-" ]; then
        if [ -f "$RUST_ROOT/$rust" ]; then
            n_rust_ok=$((n_rust_ok + 1))
            if [ "$st" = "planned" ]; then
                echo "⚠ 状态滞后: $rust 已存在，但标记为 planned（实施后应改为 aligned）"
            fi
        else
            if [ "$st" = "aligned" ]; then
                echo "✗ 标记 aligned 但 Rust 侧文件不存在: $rust"
                err=1
            fi
        fi
    fi

    [ "$st" = "noport" ] && n_noport=$((n_noport + 1))
done < "$PAIRS"

echo "---- 统计 ----"
echo "   总条目   : $n_total"
[ "$CHECK_PY" = 1 ] && echo "   Python 侧存在: $n_py_ok"
echo "   Rust 侧存在  : $n_rust_ok"
echo "   noport      : $n_noport"
echo "   状态分布:"
for k in planned aligned superseded noport; do
    [ -n "${STATUS_COUNT[$k]:-}" ] && printf '     %-11s %s\n' "$k" "${STATUS_COUNT[$k]}"
done

if [ "$err" = 0 ]; then
    echo
    echo "✓ 校验通过"
else
    echo
    echo "✗ 存在问题（见上方 ✗ 行）" >&2
fi
exit "$err"
