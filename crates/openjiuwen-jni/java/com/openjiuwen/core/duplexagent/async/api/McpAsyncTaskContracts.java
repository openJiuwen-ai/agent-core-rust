/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent.async.api;

/**
 * Shared constants for async MCP task invocation and input-response handling.
 */
public final class McpAsyncTaskContracts {

    public static final String REQUEST_META_KWARG = "mcp_request_meta";
    public static final String RESPONSE_META_SINK_KWARG = "mcp_response_meta_sink";
    public static final String MCP_ASYNC_TASK_CONTROLLER_KWARG = "_mcp_async_task_controller";
    /** Thin-shell: {@link com.openjiuwen.core.duplexagent.base.DuplexControllerApi} for progress publish. */
    public static final String MCP_ASYNC_TASK_DUPLEX_API_KWARG = "_mcp_async_task_duplex_api";
    /**
     * Thin-shell Phase-3: host {@link com.openjiuwen.core.singleagent.BaseAgent} for LLM
     * continuation rounds via {@code agent.stream} (avoids Java controller EQ).
     */
    public static final String MCP_ASYNC_TASK_HOST_AGENT_KWARG = "_mcp_async_task_host_agent";
    public static final String MCP_ASYNC_TASK_SINK_KWARG = "_mcp_async_task_sink";
    public static final String MCP_ASYNC_TASK_PROMPTS_KWARG = "_mcp_async_task_prompts";
    public static final String ASYNC_TASK_ID_KEY = "async_task_id";
    public static final String SUBMIT_MCP_INPUT_RESP_TOOL = "submit_mcp_input_resp";
    public static final String RESULT_TYPE_HANDOFF = "background_delegation_handoff";
    public static final String MCP_RESUME_HINT_INJECTED = "_mcp_resume_hint_injected";
    public static final String TASK_LOST_MESSAGE = "MCP 服务重启导致任务丢失，请重新发起";
    public static final String CONNECTION_LOST_MESSAGE = "MCP 服务连接中断，请检查服务是否正常运行后重试";
    /** Shown when resume targets a terminal or unreachable MCP task. */
    public static final String TASK_UNAVAILABLE_MESSAGE = "MCP 任务已结束或不可用，请重新发起";

    private McpAsyncTaskContracts() {
    }
}
