/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent.react;

import com.openjiuwen.core.foundation.tool.schema.ToolInfo;

import java.util.ArrayList;
import java.util.Collection;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.Set;

/**
 * Independent tool-table filter for a React round (FG or BG).
 * <p>
 * Data-view mirror of {@code openjiuwen_extension}'s
 * {@code com.openjiuwen.core.duplexagent.react.ToolExposurePolicy}. Tool-table
 * resolution happens in the Rust react loop; this wrapper-side type only
 * parses the raw {@code tool_exposure} map (from agent JSON config) so demo
 * code can query the exposure programmatically. Not serialized across the JNI
 * bridge — the raw map is passed through and Rust parses it itself.
 */
public final class ToolExposurePolicy {

    public enum Mode {
        NONE,
        ALL,
        ALLOW_LIST,
        DENY_LIST
    }

    /** Show every registered tool (typical FG default when nothing is configured). */
    public static final ToolExposurePolicy ALL = builder().mode(Mode.ALL).build();

    /** Expose no tools. */
    public static final ToolExposurePolicy NONE = builder().mode(Mode.NONE).build();

    private final Mode mode;
    private final Set<String> allowList;
    private final Set<String> denyList;

    private ToolExposurePolicy(Builder builder) {
        this.mode = builder.mode != null ? builder.mode : Mode.NONE;
        this.allowList = copyNames(builder.allowList);
        this.denyList = copyNames(builder.denyList);
    }

    public static Builder builder() {
        return new Builder();
    }

    public Mode getMode() {
        return mode;
    }

    public Set<String> getAllowList() {
        return allowList;
    }

    public Set<String> getDenyList() {
        return denyList;
    }

    public boolean allowsToolExecution() {
        return mode != Mode.NONE;
    }

    public List<ToolInfo> resolveTools(List<ToolInfo> allTools) {
        if (allTools == null || allTools.isEmpty() || mode == Mode.NONE) {
            return List.of();
        }
        if (mode == Mode.ALL) {
            return List.copyOf(allTools);
        }
        List<ToolInfo> resolved = new ArrayList<>();
        for (ToolInfo tool : allTools) {
            if (isToolVisible(tool)) {
                resolved.add(tool);
            }
        }
        return resolved;
    }

    /**
     * 判断单个工具在当前模式下是否对外暴露。
     *
     * @param tool 待判断的工具，可为 null
     * @return 在白名单模式下列表命中、或在黑名单模式下列表未命中时为 true
     */
    private boolean isToolVisible(ToolInfo tool) {
        if (tool == null || tool.getName() == null) {
            return false;
        }
        String name = tool.getName();
        if (mode == Mode.ALLOW_LIST) {
            return matchesAny(name, allowList);
        }
        return mode == Mode.DENY_LIST && !matchesAny(name, denyList);
    }

    /**
     * Parse a {@code tool_exposure} block: {@code { "mode": "...", "tools": [...] }}.
     * Returns {@code null} when {@code raw} is not a map.
     */
    public static ToolExposurePolicy fromMap(Object raw) {
        if (!(raw instanceof Map<?, ?> rawMap)) {
            throw new IllegalStateException("fromMap() returned no value");
        }
        Map<String, Object> map = new java.util.LinkedHashMap<>();
        rawMap.forEach((key, value) -> map.put(String.valueOf(key), value));
        Object nested = map.get("tool_exposure");
        if (nested instanceof Map<?, ?>) {
            return fromExposureMap((Map<?, ?>) nested);
        }
        if (map.containsKey("mode") || map.containsKey("tools")) {
            return fromExposureMap(map);
        }
        throw new IllegalStateException("fromMap() returned no value");
    }

    /** 收集非空工具名；抽出来把 fromExposureMap 的嵌套压到 3 层内。 */
    private static List<String> collectToolNames(Iterable<?> iterable) {
        List<String> names = new ArrayList<>();
        for (Object item : iterable) {
            String text = item == null ? "" : String.valueOf(item).trim();
            if (!text.isEmpty()) {
                names.add(text);
            }
        }
        return names;
    }

    public static ToolExposurePolicy fromExposureMap(Map<?, ?> exposureMap) {
        if (exposureMap == null || exposureMap.isEmpty()) {
            throw new IllegalStateException("fromExposureMap() returned no value");
        }
        String modeRaw = stringOrNull(exposureMap.get("mode"));
        if (modeRaw == null) {
            throw new IllegalStateException("fromExposureMap() returned no value");
        }
        Mode mode = switch (modeRaw.toLowerCase(Locale.ROOT)) {
            case "all" -> Mode.ALL;
            case "allow_list" -> Mode.ALLOW_LIST;
            case "deny_list" -> Mode.DENY_LIST;
            default -> Mode.NONE;
        };
        Builder builder = builder().mode(mode);
        Object tools = exposureMap.get("tools");
        if (tools instanceof Iterable<?> iterable) {
            List<String> names = collectToolNames(iterable);
            if (mode == Mode.ALLOW_LIST) {
                builder.allowList(names);
            } else if (mode == Mode.DENY_LIST) {
                builder.denyList(names);
            }
        else {
            // 其余情况不处理
        }
    }
        return builder.build();
    }

    /**
     * Compat seed: former FG path hid BG {@code ALLOW_LIST} tools via
     * {@code excludeBackgroundOnlyTools}. When FG is not configured explicitly,
     * seed a DENY_LIST of those names so behavior stays stable without coupling
     * RoundPolicy to BG policy at resolve time.
     */
    public static ToolExposurePolicy legacyHideBackgroundAllowList(BackgroundCompletionPolicy background) {
        if (background == null
                || background.getToolExposureMode() != BackgroundCompletionPolicy.ToolExposureMode.ALLOW_LIST
                || background.getToolAllowList().isEmpty()) {
            return ALL;
        }
        return builder()
                .mode(Mode.DENY_LIST)
                .denyList(List.copyOf(background.getToolAllowList()))
                .build();
    }

    public static ToolExposurePolicy denyListOf(Collection<String> names) {
        return builder().mode(Mode.DENY_LIST).denyList(names != null ? List.copyOf(names) : List.of()).build();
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
        private Mode mode = Mode.NONE;
        private List<String> allowList = List.of();
        private List<String> denyList = List.of();

        public Builder mode(Mode mode) {
            this.mode = mode;
            return this;
        }

        public Builder allowList(List<String> allowList) {
            this.allowList = allowList != null ? allowList : List.of();
            return this;
        }

        public Builder denyList(Collection<String> denyList) {
            this.denyList = denyList != null ? List.copyOf(denyList) : List.of();
            return this;
        }

        public ToolExposurePolicy build() {
            return new ToolExposurePolicy(this);
        }
    }
}
