package com.openjiuwen.core.duplexagent.sessionadapter;

import java.util.*;
import com.openjiuwen.jni.JniSession;

/** 只有对端同时声明幂等性和操作键支持时才允许安全重试。 */
public record McpToolDescriptor(Map<String,Object> raw) {
    public McpToolDescriptor {
        raw=Collections.unmodifiableMap(new LinkedHashMap<>(raw));
        if (!(raw.get("name") instanceof String name) || name.isBlank())
            throw new IllegalArgumentException("missing tool name");
    }

    @SuppressWarnings("unchecked")
    public static McpToolDescriptor parse(String json) {
        return new McpToolDescriptor(McpPayload.ARGUMENTS.fromJson(json,LinkedHashMap.class));
    }

    public String name() { return (String)raw.get("name"); }
    public String description() { return Objects.toString(raw.get("description"),""); }

    @SuppressWarnings("unchecked")
    public Map<String,Object> inputSchema() {
        return (Map<String,Object>)raw.getOrDefault("inputSchema",Map.of());
    }

    public boolean supportsDeduplication() {
        return JniSession.sync(0, "deduplication", raw, Boolean.class);
    }
}
