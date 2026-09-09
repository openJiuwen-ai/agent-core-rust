#!/usr/bin/env bash
# 生成 java(rust 镜像) 对齐库存清单 docs/align/java_rust_align.md
# 匹配策略: java 文件名 CamelCase → 去下划线小写归一化, 与 rust 文件名归一化比对
# (对 ReAct/A2a/OpenJiuwen 等缩写分词无歧义); 包路径按镜像规则优先, 找不到再全局唯一命中.
set -euo pipefail

JAVA_ROOT=/home/caoxiya/code/Jiuwen-BBP/openjiuwen_extension/src/main/java/com/openjiuwen
RUST_ROOT=/home/caoxiya/code/agent-core-rust/crates/openjiuwen-core/src
OUT=/home/caoxiya/code/agent-core-rust/docs/align/java_rust_align.md
RUST_INDEX=$(mktemp)
JAVA_LIST=$(mktemp)

# 归一化: 去掉下划线并小写
norm() { echo "$1" | tr -d '_' | tr '[:upper:]' '[:lower:]'; }

# rust 文件名归一化索引 (rel-path)
find "$RUST_ROOT" -name '*.rs' -not -path '*/target/*' | while read -r p; do
    rel=${p#"$RUST_ROOT"/}
    base=$(basename "$rel" .rs)
    [ "$base" = "mod" ] && continue
    printf '%s\t%s\n' "$(norm "$base")" "$rel" >> "$RUST_INDEX"
done

# 已对齐清单 (本会话 + 早前会话完成的对)
ALIGNED_RAW="PendingRemoteDelegationStore RemoteA2aProgressEventParser RemoteA2aProgressSpeakBridge RemoteAgentDelegationRail RemoteDelegationMcpTaskLifecycleRegistry RemoteDelegationProgressEventPublisher SupersededHostTaskStore MatcherResultHandler MatcherToolCallUtils BackgroundCompletionPolicy ContextWritePhase ReactContextWriteSupport ReactRoundPolicy BackgroundDelegationCompletionPayload BackgroundDelegationHandoff GatedToolBargeCancelSupport GatedToolCallKeys GatedToolCallRegistry GatedToolCancelTaFormatter MessageStamper PendingRemoteDelegationKeys ReactRoundContext RemoteDelegationProgressPayload RemoteDelegationProgressQueryFormatter McpTaskJsonRpc McpTaskState A2aHttpClients A2aEventResultMerger SessionHistoryLoader"
ALIGNED=$(for a in $ALIGNED_RAW; do norm "$a"; done)

{
echo "# Java ↔ Rust 对齐进度"
echo
echo "生成时间: $(date '+%F %T')。unchecked=待逐对对比, aligned=已对齐, adaptation=已对齐(有文档化适配), no-mirror=rust 无镜像。"
echo
echo "| # | java 文件 | rust 文件 | 状态 |"
echo "|---|-----------|-----------|------|"
} > "$OUT"

find "$JAVA_ROOT" -name '*.java' | sort | while read -r j; do
    rel=${j#"$JAVA_ROOT"/}
    base=$(basename "$rel" .java)
    n=$(norm "$base")
    hits=$(grep -P "^$n\t" "$RUST_INDEX" | cut -f2 || true)
    if [ -z "$hits" ]; then
        printf '| - | `%s` | — | no-mirror |\n' "$rel" >> "$OUT"
        continue
    fi
    n_hits=$(echo "$hits" | wc -l)
    if [ "$n_hits" -gt 1 ]; then
        # 包路径镜像规则优先: core/X/... -> X/... (含 context->context_engine 等例外)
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
    for a in $ALIGNED; do [ "$a" = "$n" ] && st="aligned" && break; done
    printf '| - | `%s` | `%s` | %s |\n' "$rel" "$pick" "$st" >> "$OUT"
done

rm -f "$RUST_INDEX" "$JAVA_LIST"
echo "written: $OUT"
