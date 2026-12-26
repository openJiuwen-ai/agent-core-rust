package com.openjiuwen.core.duplexagent.sessionadapter;

import com.openjiuwen.jni.JniSession;
import java.util.Optional;

/** 优先使用结构化结果，其次为单个文本片段。 */
public record McpResult(Optional<String> structured, Optional<String> singleText) {
    public static McpResult parse(String json) {
        return JniSession.sync(0, "mcpResult", json, McpResult.class);
    }
}
