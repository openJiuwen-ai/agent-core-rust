#!/usr/bin/env bash
# 已停用（2026-10-05）：不要运行。产物 java_rust_pairs.tsv 已删除，且本脚本
# 的 JAVA_ROOT/RUST_ROOT/OUT_* 仍指向 caoxiya 的旧路径（外机/旧仓），运行只会
# 写坏别处或直接失败。留档仅供追溯 java_rust_align.md 的生成方式。
#
# 生成 java(rust 镜像) 对齐库存:
#   docs/align/java_rust_align.md  — 全量表格(含 no-mirror 行)
#   docs/align/java_rust_pairs.tsv — 仅镜像对: java<TAB>rust<TAB>status (loop 消费)
# 匹配策略: java 文件名 CamelCase → 去下划线小写归一化, 与 rust 文件名归一化比对
# (对 ReAct/A2a/OpenJiuwen 等缩写分词无歧义); 归一化重名时按包镜像规则优先,
# 仍无法判定则标记 ambiguous.
set -euo pipefail

JAVA_ROOT=/home/caoxiya/code/Jiuwen-BBP/openjiuwen_extension/src/main/java/com/openjiuwen
RUST_ROOT=/home/caoxiya/code/agent-core-rust/crates/openjiuwen-core/src
OUT_MD=/home/caoxiya/code/agent-core-rust/docs/align/java_rust_align.md
OUT_TSV=/home/caoxiya/code/agent-core-rust/docs/align/java_rust_pairs.tsv
RUST_INDEX=$(mktemp)

# 归一化: 去掉下划线并小写
norm() { echo "$1" | tr -d '_' | tr '[:upper:]' '[:lower:]'; }

# rust 文件名归一化索引 (norm<TAB>rel-path)
find "$RUST_ROOT" -name '*.rs' -not -path '*/target/*' | while read -r p; do
    rel=${p#"$RUST_ROOT"/}
    base=$(basename "$rel" .rs)
    [ "$base" = "mod" ] && continue
    printf '%s\t%s\n' "$(norm "$base")" "$rel" >> "$RUST_INDEX"
done

# 已对齐清单 (本会话 + 早前会话完成的对) — 仅作初始状态; 若 tsv 已有记录则以 tsv 为准.
ALIGNED_RAW="PendingRemoteDelegationStore RemoteA2aProgressEventParser RemoteA2aProgressSpeakBridge RemoteAgentDelegationRail RemoteDelegationMcpTaskLifecycleRegistry RemoteDelegationProgressEventPublisher SupersededHostTaskStore MatcherResultHandler MatcherToolCallUtils BackgroundCompletionPolicy ContextWritePhase ReactContextWriteSupport ReactRoundPolicy BackgroundDelegationCompletionPayload BackgroundDelegationHandoff GatedToolBargeCancelSupport GatedToolCallKeys GatedToolCallRegistry GatedToolCancelTaFormatter MessageStamper PendingRemoteDelegationKeys ReactRoundContext RemoteDelegationProgressPayload RemoteDelegationProgressQueryFormatter McpTaskJsonRpc McpTaskState A2aHttpClients A2aEventResultMerger SessionHistoryLoader"
ALIGNED=$(for a in $ALIGNED_RAW; do norm "$a"; done)

# 持久化状态: tsv 里的既有状态优先 (循环期间手工更新 tsv 后重跑生成器不会回退)
STATUS_MAP=$(mktemp)
if [ -f "$OUT_TSV" ]; then
    while IFS=$'\t' read -r j r s; do
        [ -n "$s" ] && printf '%s\t%s\n' "$(norm "$(basename "$j" .java)")" "$s" >> "$STATUS_MAP"
    done < "$OUT_TSV"
fi

{
echo "# Java ↔ Rust 对齐进度"
echo
echo "生成时间: $(date '+%F %T')。unchecked=待逐对对比, aligned=已对齐, adaptation=已对齐(有文档化适配), ambiguous=归一化重名待人工确认, no-mirror=rust 无镜像。"
echo
echo "| # | java 文件 | rust 文件 | 状态 |"
echo "|---|-----------|-----------|------|"
} > "$OUT_MD"
: > "$OUT_TSV"

find "$JAVA_ROOT" -name '*.java' | sort | while read -r j; do
    rel=${j#"$JAVA_ROOT"/}
    base=$(basename "$rel" .java)
    n=$(norm "$base")
    hits=$(grep -P "^$n\t" "$RUST_INDEX" | cut -f2 || true)
    if [ -z "$hits" ]; then
        printf '| - | `%s` | - | no-mirror |\n' "$rel" >> "$OUT_MD"
        continue
    fi
    n_hits=$(echo "$hits" | wc -l)
    if [ "$n_hits" -gt 1 ]; then
        # 包路径镜像规则优先: core/X/... -> X/... (含例外表)
        dir=$(dirname "$rel")
        case "$dir" in
            core/context/*) want="context_engine";;
            core/singleagent/*) want="single_agent";;
            extensions/*) want="extension/$(echo "$dir" | sed 's|^extensions/||')";;
            core/*) want=$(echo "$dir" | sed 's|^core/||');;
        esac
        pick=$(echo "$hits" | grep -P "^${want}/" | head -1 || true)
        if [ -z "$pick" ]; then pick=$(echo "$hits" | head -1); fi
    else
        pick=$hits
    fi
    st="unchecked"
    persisted=$(grep -P "^$n\t" "$STATUS_MAP" | cut -f2 | head -1 || true)
    if [ -n "$persisted" ]; then
        st="$persisted"
    else
        for a in $ALIGNED; do [ "$a" = "$n" ] && st="aligned" && break; done
    fi
    printf '| - | `%s` | `%s` | %s |\n' "$rel" "$pick" "$st" >> "$OUT_MD"
    printf '%s\t%s\t%s\n' "$rel" "$pick" "$st" >> "$OUT_TSV"
done

rm -f "$RUST_INDEX" "$STATUS_MAP"
echo "written: $OUT_MD / $OUT_TSV ($(wc -l < "$OUT_TSV") mirror pairs)"
