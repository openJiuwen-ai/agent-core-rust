/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.foundation.tool.mcp.tasks;

/**
 * Sink for publishing async MCP task progress and results to the front-end channel.
 * <p>
 * Core-layer interface — implementations live in demo-layer components
 * such as {@code AsyncResultRegistry}. This avoids a core → demo dependency.
 */
public interface McpAsyncTaskResultSink {

    /**
     * Publish a piece of progress or a final message for the given session.
     *
     * @param sessionId session identifier
     * @param data      payload to publish (free-form, typed by the consumer)
     */
    void publish(String sessionId, Object data);

    /**
     * Publish an error for the given session.
     *
     * @param sessionId session identifier
     * @param error     the error to publish
     */
    void publishError(String sessionId, Throwable error);

    /**
     * Release resources associated with a session (e.g. close its SSE connection).
     *
     * @param sessionId session identifier
     */
    void close(String sessionId);
}
