#!/usr/bin/env bash
# feature-matrix.sh — feature 组合的 CI 矩阵
#   《jiuwen-core-feature切分-方案与计划》§7.2
#
# 干什么
#   把「切刀之后每个组合都还能编」变成一条可复跑的命令。三段：
#     ① `full` 覆盖断言（**结构性**，零编译）：`full` 的传递闭包必须覆盖
#        除六个 `max_level_*`（正交的日志轴）与四个 bundle 名
#        （`default`/`l0`/`l1`/`l2`，它们反过来依赖 `full` 或就是 `default`）之外的
#        **全部** feature。这条断言防的是「新刀忘了进 `full`」——那会让 `default`
#        （= `full`）静默缩水，而这正是 P2–P4 期间必须手列五条临时项的原因。
#     ② 四档画像 + 底座 + 默认档逐个 `cargo check --lib`。
#     ③ 逐刀单独开（O(n)，n = 42）——每把刀都能**单独**编过（刀格自洽）。
#
# 口径（两条硬约束，见 §6 P3 行注 / 修订二十三）
#   * **一律 `--lib`**：本 crate 的 **test 构建恒是 `full`**（dev-dep `jiuwen_ctx` 钉
#     `features = ["full"]`，resolver 2 并入其 demand）⇒ `--tests` 的 feature 面
#     永远全量，**不作数**；`--lib` 才是真刀态。
#   * **不用 `--all-features`**：六个 `max_level_*` 互斥，`log` crate 直接
#     `compile_error!("multiple max_level_* features set")`。全量口径一律用 `full`。
#     故本脚本**有意跳过**六个 `max_level_*`（它们是另一条轴，逐档由各宿主 manifest
#     的 `max_level_*` passthrough feature 覆盖）。
#
# 用法
#   scripts/ci/feature-matrix.sh            # 全量（①+②+③+④ FFI 四桥）
#   scripts/ci/feature-matrix.sh --quick    # 只跑 ①+②（四档 + 底座 + 默认档），无逐刀
#   scripts/ci/feature-matrix.sh --no-ffi   # ①+②+③（逐刀）但不跑 ④——CI 里逐刀单列一个 job
#
# 退出码：0 全绿；1 有红；2 用法错误。
set -uo pipefail
cd "$(dirname "$0")/../.."

PKG=openjiuwen-core
quick=0
ffi=1
while [ $# -gt 0 ]; do
    case "$1" in
        --quick) quick=1; shift ;;
        --no-ffi) ffi=0; shift ;;
        -h | --help) sed -n '2,40p' "$0"; exit 0 ;;
        *)
            echo "feature-matrix.sh: 未知参数 $1" >&2
            exit 2
            ;;
    esac
done

fail=0

run() { # $1=label, 余下=cargo 参数
    local label="$1"
    shift
    local out rc n
    out=$(cargo check -p "$PKG" --lib "$@" 2>&1)
    rc=$?
    n=$(printf '%s' "$out" | grep -c '^error' || true)
    if [ "$rc" -eq 0 ]; then
        printf '  ✓ %-40s\n' "$label"
    else
        printf '  ✗ %-40s rc=%s errors=%s\n' "$label" "$rc" "$n"
        printf '%s\n' "$out" | grep -E '^error' | head -6 | sed 's/^/        /'
        fail=1
    fi
}

# ── ① `full` 覆盖断言（结构性，零编译） ─────────────────────────────────────
echo "== ① full 覆盖断言 =="
if python3 - <<'EOF'
import re, sys
txt = open('crates/openjiuwen-core/Cargo.toml').read()
m = list(re.finditer(r'^\[features\]', txt, re.M))
start = m[-1].end()
rest = txt[start:]
nxt = re.search(r'^\s*\[[a-z]', rest, re.M)
sec = rest[:nxt.start()] if nxt else rest
defs = dict(re.findall(r'^([A-Za-z0-9_-]+)\s*=\s*\[(.*?)\]', sec, re.M))

def closure(seeds):
    seen, stack = set(), list(seeds)
    while stack:
        x = stack.pop()
        if x in seen:
            continue
        seen.add(x)
        for item in re.findall(r'"([^"]+)"', defs.get(x, '')):
            t = item[4:] if item.startswith('dep:') else item
            if '/' in t:          # dep:crate/feature —— 外部 crate 的 feature，非本表
                continue
            if t in defs:
                stack.append(t)
    return seen

names = sorted(defs)
nonlog = [n for n in names if not n.startswith('max_level_')]
# 四个 bundle 名不进 full 的闭包（full 覆盖的是"面"，bundle 是它的消费者）
bundles = {'default', 'l0', 'l1', 'l2'}
missing = [n for n in nonlog if n not in bundles and n not in closure(['full'])]
log_in_full = [n for n in names if n.startswith('max_level_') and n in closure(['full'])]
print(f"  feature 总数 {len(names)}（其中 max_level_* {len(names)-len(nonlog)}）")
print(f"  full 传递闭包 {len(closure(['full']))} 项")
if missing:
    print(f"  ✗ 未进 full 闭包：{missing}", file=sys.stderr)
    sys.exit(1)
if log_in_full:
    print(f"  ✗ full 里混进了日志轴：{log_in_full}", file=sys.stderr)
    sys.exit(1)
print("  ✓ full 覆盖全部非日志 feature（bundles 除外），且不含 max_level_*")
EOF
then :; else fail=1; fi

# ── ② 四档画像 + 底座 + 默认档 ──────────────────────────────────────────────
echo "== ② 四档 + 底座 + 默认档 =="
run "底座（--no-default-features 裸配）" --no-default-features
for t in l0 l1 l2 full; do
    run "$t" --no-default-features --features "$t"
done
run "默认档（不带参数 = default = [max_level_debug, full]）"

# ── ③ 逐刀单独开 ────────────────────────────────────────────────────────────
if [ "$quick" = 1 ]; then
    echo "== ③ 逐刀（--quick，跳过）=="
else
    echo "== ③ 逐刀单独开 =="
    knifes=$(python3 - <<'EOF'
import re
txt = open('crates/openjiuwen-core/Cargo.toml').read()
m = list(re.finditer(r'^\[features\]', txt, re.M))
start = m[-1].end()
rest = txt[start:]
nxt = re.search(r'^\s*\[[a-z]', rest, re.M)
sec = rest[:nxt.start()] if nxt else rest
names = re.findall(r'^([A-Za-z0-9_-]+)\s*=', sec, re.M)
skip = {'default', 'l0', 'l1', 'l2', 'full'}
print('\n'.join(n for n in names
                if n not in skip and not n.startswith('max_level_')))
EOF
)
    printf '  （%s 把刀）\n' "$(printf '%s\n' "$knifes" | grep -c .)"
    while IFS= read -r k; do
        [ -z "$k" ] && continue
        run "$k" --no-default-features --features "$k"
    done <<<"$knifes"
fi

# ── ④ FFI 四桥（必须与今天行为一致） ────────────────────────────────────────
if [ "$ffi" = 1 ]; then
    echo "== ④ FFI 四桥（各宿主 manifest 显式钉 features = [\"full\"]） =="
    ffi_out=$(cargo check -p openjiuwen-py -p openjiuwen-jni -p openjiuwen-napi -p openjiuwen-capi 2>&1)
    if [ $? -eq 0 ]; then
        echo "  ✓ py / jni / napi / capi"
    else
        echo "  ✗ py / jni / napi / capi"
        printf '%s\n' "$ffi_out" | grep -E '^error' | head -6 | sed 's/^/        /'
        fail=1
    fi
fi

echo
if [ "$fail" = 1 ]; then
    echo "✗ feature 矩阵有红（见上）。口径提醒：一律 --lib；--tests 恒在 full，不作数。"
    exit 1
fi
echo "✓ feature 矩阵全绿。"
