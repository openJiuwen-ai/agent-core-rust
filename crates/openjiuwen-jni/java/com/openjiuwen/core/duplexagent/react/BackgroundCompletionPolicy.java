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
 * Context storage and read-path visibility are framework conventions plus optional
 * {@link AgentRail}s ({@link BackgroundHistoryRail}); only round capabilities are configured here.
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
        /** Publish final LLM text via {@link com.openjiuwen.core.duplexagent.delegation.BackgroundDelegationResultPublisher}. */
        ASYNC_SUMMARY,
        /** Stream {@link com.openjiuwen.core.duplexagent.stream.AgentStreamEvent}s to the async sink. */
        ASYNC_AGENT_EVENTS
    }

    public static final BackgroundCompletionPolicy DEFAULT = BackgroundCompletionPolicy.builder().build();

    private final ToolExposureMode toolExposureMode;
    private final Set<String> toolAllowList;
    private final Set<String> toolDenyList;
    private final int maxIterations;
    private final ResultDelivery resultDelivery;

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
        }
        return resolved;
    }

    @SuppressWarnings("unchecked")
    public static BackgroundCompletionPolicy fromMap(Object raw) {
        if (!(raw instanceof Map<?, ?> rawMap)) {
            return null;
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
        builder.resultDelivery(parseEnum(
                stringOrNull(map.get("result_delivery")),
                ResultDelivery.class,
                ResultDelivery.ASYNC_SUMMARY));
        return builder.build();
    }

    private static void parseToolExposure(Builder builder, Map<?, ?> exposureMap) {
        String mode = stringOrNull(exposureMap.get("mode"));
        if (mode == null) {
            return;
        }
        builder.toolExposureMode(switch (mode.toLowerCase(Locale.ROOT)) {
            case "all" -> ToolExposureMode.ALL;
            case "allow_list" -> ToolExposureMode.ALLOW_LIST;
            case "deny_list" -> ToolExposureMode.DENY_LIST;
            default -> ToolExposureMode.NONE;
        });
        Object tools = exposureMap.get("tools");
        if (tools instanceof Iterable<?> iterable) {
            List<String> names = new ArrayList<>();
            for (Object item : iterable) {
                if (item != null) {
                    String text = String.valueOf(item).trim();
                    if (!text.isEmpty()) {
                        names.add(text);
                    }
                }
            }
            if (builder.toolExposureMode == ToolExposureMode.ALLOW_LIST) {
                builder.toolAllowList(names);
            } else if (builder.toolExposureMode == ToolExposureMode.DENY_LIST) {
                builder.toolDenyList(names);
            }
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
            return null;
        }
        String text = String.valueOf(value);
        return text.isBlank() ? null : text;
    }

    public static final class Builder {
        private ToolExposureMode toolExposureMode = ToolExposureMode.NONE;
        private List<String> toolAllowList = List.of();
        private List<String> toolDenyList = List.of();
        private int maxIterations = 1;
        private ResultDelivery resultDelivery = ResultDelivery.ASYNC_SUMMARY;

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

        public BackgroundCompletionPolicy build() {
            return new BackgroundCompletionPolicy(this);
        }
    }
}
