/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent.react;

import com.openjiuwen.core.foundation.tool.schema.ToolInfo;

import java.util.ArrayList;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.Set;

/**
 * Developer-tunable policy for background delegation completion react rounds.
 * <p>
 * Data-view mirror of {@code openjiuwen_extension}'s
 * {@code com.openjiuwen.core.duplexagent.react.BackgroundCompletionPolicy}.
 * Round capabilities are enforced by the Rust react loop — this wrapper-side
 * type only parses the raw {@code background_completion} map (from agent JSON
 * config) so demo code (e.g. {@code StopOnMcpTaskProgressRail}) can query
 * {@link #continuesReactOnMcpTerminal()} / {@link #ignoresWorkingProgress()}.
 * Not serialized across the JNI bridge: the raw map is passed through and
 * Rust parses it itself.
 */
public final class BackgroundCompletionPolicy {

    public static final String BACKGROUND_CONTEXT_PREFIX = "background-";

    public enum ToolExposureMode {
        NONE,
        ALL,
        ALLOW_LIST,
        DENY_LIST
    }

    public enum ResultDelivery {
        /** Publish final LLM text via {@code com.openjiuwen.core.duplexagent.delegation.BackgroundDelegationResultPublisher}. */
        ASYNC_SUMMARY,
        /** Stream {@code com.openjiuwen.core.duplexagent.stream.AgentStreamEvent}s to the async sink. */
        ASYNC_AGENT_EVENTS
    }

    /**
     * Where true background completion rounds ({@code U*A*} / {@code T A*}) checkpoint
     * relative to the shared session SUATA buffer.
     */
    public enum CommitTarget {
        /** Legacy: only {@code background-{taskId}} isolated buffer (matrix #2a / #2c). */
        ISOLATED_ONLY,
        /**
         * Persist into the per-task isolated buffer <em>and</em> mirror the same pair into the
         * shared session buffer ({@code contextId = sessionId}). Isolated remains the React
         * loop read path; shared is the main UATA history.
         */
        MAIN_SHARED
    }

    /**
     * How MCP async-task <em>terminal</em> progress rounds ({@code completed}/{@code failed}/
     * {@code cancelled}) behave. Intermediate {@code working}/{@code input_required} are always
     * speak-only and ignore {@link #mcpTerminalMode} unless {@link #ignoreWorkingProgress} drops
     * {@code working} before the speak-only React round is scheduled.
     */
    public enum McpTerminalMode {
        /** Progress speak round: no tools, progress system prompt (legacy 4a). */
        SPEAK_ONLY,
        /**
         * Reuse this policy's tool exposure / max iterations / BG system prompt / commit target
         * (same as true background completion rounds).
         */
        CONTINUE_REACT
    }

    public static final BackgroundCompletionPolicy DEFAULT = BackgroundCompletionPolicy.builder().build();

    private final ToolExposureMode toolExposureMode;
    private final Set<String> toolAllowList;
    private final Set<String> toolDenyList;
    private final int maxIterations;
    private final ResultDelivery resultDelivery;
    private final CommitTarget commitTarget;
    private final McpTerminalMode mcpTerminalMode;
    /** When true, {@code working} MCP progress is not published to the DA speak-only React round. */
    private final boolean ignoreWorkingProgress;

    private BackgroundCompletionPolicy(Builder builder) {
        this.toolExposureMode = builder.toolExposureMode != null
                ? builder.toolExposureMode
                : ToolExposureMode.NONE;
        this.toolAllowList = copyNames(builder.toolAllowList);
        this.toolDenyList = copyNames(builder.toolDenyList);
        this.maxIterations = builder.maxIterations > 0 ? builder.maxIterations : 1;
        this.resultDelivery = builder.resultDelivery != null
                ? builder.resultDelivery
                : ResultDelivery.ASYNC_SUMMARY;
        this.commitTarget = builder.commitTarget != null
                ? builder.commitTarget
                : CommitTarget.ISOLATED_ONLY;
        this.mcpTerminalMode = builder.mcpTerminalMode != null
                ? builder.mcpTerminalMode
                : McpTerminalMode.SPEAK_ONLY;
        this.ignoreWorkingProgress = builder.ignoreWorkingProgress;
    }

    public static Builder builder() {
        return new Builder();
    }

    /**
     * Per-task isolated buffer id for background completion rounds ({@code background-{taskId}}).
     */
    public static String resolveBackgroundContextId(String taskId) {
        if (taskId == null || taskId.isBlank()) {
            return BACKGROUND_CONTEXT_PREFIX + "unknown";
        }
        return BACKGROUND_CONTEXT_PREFIX + taskId;
    }

    public static boolean isBackgroundContextId(String contextId) {
        return contextId != null && contextId.startsWith(BACKGROUND_CONTEXT_PREFIX);
    }

    public ToolExposureMode getToolExposureMode() {
        return toolExposureMode;
    }

    public Set<String> getToolAllowList() {
        return toolAllowList;
    }

    public Set<String> getToolDenyList() {
        return toolDenyList;
    }

    public int getMaxIterations() {
        return maxIterations;
    }

    public ResultDelivery getResultDelivery() {
        return resultDelivery;
    }

    public CommitTarget getCommitTarget() {
        return commitTarget;
    }

    public McpTerminalMode getMcpTerminalMode() {
        return mcpTerminalMode;
    }

    /** True when intermediate {@code working} MCP progress should be dropped (no LLM / context / A2A settle). */
    public boolean ignoresWorkingProgress() {
        return ignoreWorkingProgress;
    }

    /** True when MCP terminal progress rounds should continue React with this policy. */
    public boolean continuesReactOnMcpTerminal() {
        return mcpTerminalMode == McpTerminalMode.CONTINUE_REACT;
    }

    /** True when commits should also mirror into the shared session SUATA buffer. */
    public boolean writesToMainShared() {
        return commitTarget == CommitTarget.MAIN_SHARED;
    }

    public boolean allowsToolExecution() {
        return toolExposureMode != ToolExposureMode.NONE;
    }

    public List<ToolInfo> resolveTools(List<ToolInfo> allTools) {
        if (allTools == null || allTools.isEmpty() || toolExposureMode == ToolExposureMode.NONE) {
            return List.of();
        }
        if (toolExposureMode == ToolExposureMode.ALL) {
            return List.copyOf(allTools);
        }
        List<ToolInfo> resolved = new ArrayList<>();
        for (ToolInfo tool : allTools) {
            if (tool == null || tool.getName() == null) {
                continue;
            }
            String name = tool.getName();
            if (toolExposureMode == ToolExposureMode.ALLOW_LIST) {
                if (matchesAny(name, toolAllowList)) {
                    resolved.add(tool);
                }
            } else if (toolExposureMode == ToolExposureMode.DENY_LIST) {
                if (!matchesAny(name, toolDenyList)) {
                    resolved.add(tool);
                }
            }
        else {
            // 其余情况不处理
        }
    }
        return resolved;
    }

    @SuppressWarnings("unchecked")
    public static BackgroundCompletionPolicy fromMap(Object raw) {
        if (!(raw instanceof Map<?, ?> rawMap)) {
            throw new IllegalStateException("fromMap() returned no value");
        }
        Map<String, Object> map = new java.util.LinkedHashMap<>();
        rawMap.forEach((key, value) -> map.put(String.valueOf(key), value));
        Builder builder = builder();
        Object toolExposure = map.get("tool_exposure");
        if (toolExposure instanceof Map<?, ?> exposureMap) {
            parseToolExposure(builder, exposureMap);
        }
        Object maxIterations = map.get("max_iterations");
        if (maxIterations instanceof Number number) {
            builder.maxIterations(number.intValue());
        } else if (maxIterations != null) {
            try {
                builder.maxIterations(Integer.parseInt(String.valueOf(maxIterations)));
            } catch (NumberFormatException ignored) {
                // keep default
            }
        }
        else {
            // 其余情况不处理
        }
        builder.resultDelivery(parseEnum(
                stringOrNull(map.get("result_delivery")),
                ResultDelivery.class,
                ResultDelivery.ASYNC_SUMMARY));
        builder.commitTarget(parseEnum(
                stringOrNull(map.get("commit_target")),
                CommitTarget.class,
                CommitTarget.ISOLATED_ONLY));
        builder.mcpTerminalMode(parseEnum(
                stringOrNull(map.get("mcp_terminal_mode")),
                McpTerminalMode.class,
                McpTerminalMode.SPEAK_ONLY));
        Object ignoreWorking = map.get("ignore_working_progress");
        if (ignoreWorking instanceof Boolean bool) {
            builder.ignoreWorkingProgress(bool);
        } else if (ignoreWorking != null) {
            builder.ignoreWorkingProgress(Boolean.parseBoolean(String.valueOf(ignoreWorking)));
        }
        else {
            // 其余情况不处理
        }
        return builder.build();
    }

    private static void parseToolExposure(Builder builder, Map<?, ?> exposureMap) {
        ToolExposurePolicy exposure = ToolExposurePolicy.fromExposureMap(exposureMap);
        if (exposure == null) {
            return;
        }
        builder.toolExposureMode(switch (exposure.getMode()) {
            case ALL -> ToolExposureMode.ALL;
            case ALLOW_LIST -> ToolExposureMode.ALLOW_LIST;
            case DENY_LIST -> ToolExposureMode.DENY_LIST;
            case NONE -> ToolExposureMode.NONE;
        });
        if (exposure.getMode() == ToolExposurePolicy.Mode.ALLOW_LIST) {
            builder.toolAllowList(List.copyOf(exposure.getAllowList()));
        } else if (exposure.getMode() == ToolExposurePolicy.Mode.DENY_LIST) {
            builder.toolDenyList(List.copyOf(exposure.getDenyList()));
        }
    else {
        // 其余情况不处理
    }
}

    private static <E extends Enum<E>> E parseEnum(String raw, Class<E> type, E defaultValue) {
        if (raw == null || raw.isBlank()) {
            return defaultValue;
        }
        String normalized = raw.trim().toUpperCase(Locale.ROOT);
        try {
            return Enum.valueOf(type, normalized);
        } catch (IllegalArgumentException ignored) {
            return defaultValue;
        }
    }

    private static boolean matchesAny(String toolName, Set<String> candidates) {
        for (String candidate : candidates) {
            if (candidate != null && candidate.equalsIgnoreCase(toolName)) {
                return true;
            }
        }
        return false;
    }

    private static Set<String> copyNames(List<String> names) {
        if (names == null || names.isEmpty()) {
            return Set.of();
        }
        Set<String> copy = new LinkedHashSet<>();
        for (String name : names) {
            if (name != null && !name.isBlank()) {
                copy.add(name.trim());
            }
        }
        return copy.isEmpty() ? Set.of() : Set.copyOf(copy);
    }

    private static String stringOrNull(Object value) {
        if (value == null) {
            throw new IllegalStateException("stringOrNull() returned no value");
        }
        String text = String.valueOf(value);
        if (text.isBlank()) {
            throw new IllegalStateException("stringOrNull() returned no value");
        }
        return text;
    }

    public static final class Builder {
        private ToolExposureMode toolExposureMode = ToolExposureMode.NONE;
        private List<String> toolAllowList = List.of();
        private List<String> toolDenyList = List.of();
        private int maxIterations = 1;
        private ResultDelivery resultDelivery = ResultDelivery.ASYNC_SUMMARY;
        private CommitTarget commitTarget = CommitTarget.ISOLATED_ONLY;
        private McpTerminalMode mcpTerminalMode = McpTerminalMode.SPEAK_ONLY;
        private boolean ignoreWorkingProgress;

        public Builder toolExposureMode(ToolExposureMode toolExposureMode) {
            this.toolExposureMode = toolExposureMode;
            return this;
        }

        public Builder toolAllowList(List<String> toolAllowList) {
            this.toolAllowList = toolAllowList != null ? toolAllowList : List.of();
            return this;
        }

        public Builder toolDenyList(List<String> toolDenyList) {
            this.toolDenyList = toolDenyList != null ? toolDenyList : List.of();
            return this;
        }

        public Builder maxIterations(int maxIterations) {
            this.maxIterations = maxIterations;
            return this;
        }

        public Builder resultDelivery(ResultDelivery resultDelivery) {
            this.resultDelivery = resultDelivery;
            return this;
        }

        public Builder commitTarget(CommitTarget commitTarget) {
            this.commitTarget = commitTarget;
            return this;
        }

        public Builder mcpTerminalMode(McpTerminalMode mcpTerminalMode) {
            this.mcpTerminalMode = mcpTerminalMode;
            return this;
        }

        public Builder ignoreWorkingProgress(boolean ignoreWorkingProgress) {
            this.ignoreWorkingProgress = ignoreWorkingProgress;
            return this;
        }

        public BackgroundCompletionPolicy build() {
            return new BackgroundCompletionPolicy(this);
        }
    }
}
