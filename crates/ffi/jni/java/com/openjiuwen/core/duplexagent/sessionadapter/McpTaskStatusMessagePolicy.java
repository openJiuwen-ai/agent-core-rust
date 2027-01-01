package com.openjiuwen.core.duplexagent.sessionadapter;

import com.openjiuwen.core.foundation.tool.mcp.task.McpTaskStatusMessages;
import java.util.Objects;
import java.util.function.UnaryOperator;

/** 单个客户端的进度判定规则，仅解释 working 消息，保留原始任务及业务话术。 */
public record McpTaskStatusMessagePolicy(String queued, String activeRunning, String activeResumed,
                                         UnaryOperator<String> tokenExtractor) {
    private static final McpTaskStatusMessagePolicy DEFAULTS = new McpTaskStatusMessagePolicy(
            McpTaskStatusMessages.DEFAULT_QUEUED, McpTaskStatusMessages.DEFAULT_ACTIVE_RUNNING,
            McpTaskStatusMessages.DEFAULT_ACTIVE_RESUMED);

    /** 使用原始消息作为状态标识。 */
    public McpTaskStatusMessagePolicy(String queued, String running, String resumed) {
        this(queued, running, resumed, UnaryOperator.identity());
    }

    /** 标识必须非空，排队标识不得与执行中的标识冲突。 */
    public McpTaskStatusMessagePolicy {
        queued = required(queued);
        activeRunning = required(activeRunning);
        activeResumed = required(activeResumed);
        Objects.requireNonNull(tokenExtractor);
        if (queued.equalsIgnoreCase(activeRunning) || queued.equalsIgnoreCase(activeResumed)) {
            throw new IllegalArgumentException("queued and active tokens must differ");
        }
    }

    /** 返回固定的默认策略，不读取进程级动态配置。 */
    public static McpTaskStatusMessagePolicy defaults() {
        return DEFAULTS;
    }

    /** 空值和无法识别的消息保留 working 进度。 */
    public boolean isQueued(String message) {
        String token = message == null ? null : tokenExtractor.apply(message);
        return token != null && queued.equalsIgnoreCase(token.strip());
    }

    private static String required(String value) {
        if (value == null || value.isBlank()) {
            throw new IllegalArgumentException("blank task status message token");
        }
        return value.strip();
    }
}
