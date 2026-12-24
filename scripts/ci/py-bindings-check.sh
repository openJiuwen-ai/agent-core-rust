#!/usr/bin/env bash
# py-bindings-check.sh — `crates/ffi/py`（openjiuwen-py）门禁
#
# 三档断言，按环境可用的工具逐级降级：
#   ① 编译：`cargo check -p openjiuwen-py --locked`（任何环境都必须过）
#   ② 格式：`rustfmt --edition 2021 --check`（只检查指定绑定模块，不自动改）
#   ③ 行为：`maturin develop` + `pytest -q`（没有 maturin / Python 环境时跳过；
#      **构建失败算红**，只有「没装工具链」才跳过）
#
# 用法
#   scripts/ci/py-bindings-check.sh           # ①+②，有 Python 环境时再加 ③
#   scripts/ci/py-bindings-check.sh --no-test # 只跑 ①+②（无 conda / 无 maturin 的 CI）
#   PYTHON=/path/to/python scripts/ci/py-bindings-check.sh
#
# 说明：workspace 钉 PyO3 0.22（最高支持 Python 3.13），Python 3.14 需要
# `PYO3_USE_ABI3_FORWARD_COMPATIBILITY=1`；本脚本会按解释器版本自动补上。
#
# 退出码：0 全过；1 有断言红；2 用法错误。
set -uo pipefail
cd "$(dirname "$0")/../.."

do_test=1
for arg in "$@"; do
    case "$arg" in
        --no-test) do_test=0 ;;
        -h|--help) sed -n '2,20p' "$0"; exit 0 ;;
        *) echo "usage: $0 [--no-test]" >&2; exit 2 ;;
    esac
done

fail=0
step() { printf '\n== %s\n' "$1"; }

step "① cargo check -p openjiuwen-py --locked"
if ! cargo check -p openjiuwen-py --locked; then
    echo "FAIL: cargo check"
    fail=1
fi

step "② rustfmt --check (Python 绑定模块)"
# 本 crate 的既有文件（store.rs / workflow.rs / memory）尚未 rustfmt-clean，
# 这里只对新增且要求保持干净的模块做硬断言，避免历史差异把门禁变红。
fmt_targets="src/agent.rs src/bridge.rs src/context.rs src/errors.rs src/model.rs src/model_bridge.rs src/rail_bridge.rs src/session.rs src/tool_bridge.rs src/util.rs"
pushd crates/ffi/py >/dev/null || exit 2
if ! rustfmt --edition 2021 --check ${fmt_targets}; then
    echo "FAIL: rustfmt diff in ${fmt_targets}"
    fail=1
fi
popd >/dev/null || true

if [[ "${do_test}" -eq 0 ]]; then
    echo
    echo "== ③ skipped (--no-test)"
    exit "${fail}"
fi

PYTHON_BIN="${PYTHON:-$(command -v python || command -v python3 || true)}"
if [[ -z "${PYTHON_BIN}" ]]; then
    echo
    echo "== ③ skipped (no python interpreter; set PYTHON=/path/to/python to enable)"
    exit "${fail}"
fi
if ! command -v maturin >/dev/null 2>&1; then
    echo
    echo "== ③ skipped (maturin not installed; PyO3 extension tests need \`maturin develop\`)"
    exit "${fail}"
fi

if ! py_minor="$("${PYTHON_BIN}" -c 'import sys; print(sys.version_info.minor)')"; then
    echo "FAIL: cannot run ${PYTHON_BIN}" >&2
    exit 1
fi
# 在构建前确认解释器和 maturin 的目标环境一致，不能靠编译器报错内容判断环境。
env_dir="${VIRTUAL_ENV:-${CONDA_PREFIX:-}}"
if [[ -z "${env_dir}" && -d .venv ]]; then
    env_dir="$PWD/.venv"
fi
if [[ -z "${env_dir}" ]]; then
    echo "== ③ skipped (no active virtualenv or conda environment)"
    exit "${fail}"
fi
if ! "${PYTHON_BIN}" -c 'import os, sys; sys.exit(not os.path.samefile(sys.prefix, sys.argv[1]))' "${env_dir}"; then
    echo "FAIL: ${PYTHON_BIN} does not belong to ${env_dir}" >&2
    exit 1
fi
if [[ "${py_minor}" -ge 14 ]]; then
    export PYO3_USE_ABI3_FORWARD_COMPATIBILITY=1
fi

step "③ maturin develop && pytest -q (python: ${PYTHON_BIN})"
pushd crates/ffi/py >/dev/null || exit 2
if ! maturin develop --locked --quiet; then
    echo "FAIL: maturin develop (build error)" >&2
    exit 1
fi
if ! "${PYTHON_BIN}" -m pytest -q; then
    echo "FAIL: pytest"
    fail=1
fi
popd >/dev/null || true

exit "${fail}"
