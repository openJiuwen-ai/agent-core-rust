#!/usr/bin/env bash
# 校验 graph/workflow 移植映射表（docs/align/graph_workflow_pairs.tsv）。
#
# 检查项与实现见 `validate_pairs.sh`（M22 抽出为通用校验器，本脚本是它的薄壳入口，
# 保留本路径是为了既有 openspec 规格与本表注释里的引用不失效）。
#
# 用法:
#   bash docs/align/validate_graph_workflow_pairs.sh
# 环境变量:
#   JIUWEN_PY_ROOT   Python 基准仓的 openjiuwen/core 路径
#                    默认 $HOME/code/agent-core/openjiuwen/core
set -uo pipefail

HERE="$(cd "$(dirname "$0")" && pwd)"
exec bash "$HERE/validate_pairs.sh" "$HERE/graph_workflow_pairs.tsv"
