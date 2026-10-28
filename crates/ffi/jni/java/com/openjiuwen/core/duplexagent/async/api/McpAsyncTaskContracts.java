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
    /** Thin-shell: concrete {@code DuplexController} (rust core owns publish). */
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

    // --- duplex delegation wire keys (consolidated from schema/InFlightDelegationKeys) ---

    /** ToolMessage metadata: synthetic placeholder for a running delegation. */
    public static final String METADATA_SYNTHETIC = "synthetic";
    public static final String METADATA_IN_FLIGHT = "in_flight";

    /** ctx.extra: skip persisting tool result into the originating react loop. */
    public static final String SUPPRESS_TOOL_RESULT = "_background_delegation_suppress_tool_result";

    /**
     * {@link com.openjiuwen.core.controller.schema.InputEvent} metadata for synthetic
     * completion rounds.
     */
    public static final String METADATA_EVENT_BACKGROUND_COMPLETION = "background_delegation_complete";
    public static final String METADATA_EVENT_CALL_ID = "background_delegation_call_id";
    public static final String METADATA_EVENT_HOST_TASK_ID = "background_delegation_host_task_id";
    public static final String METADATA_EVENT_TOOL_NAME = "background_delegation_tool_name";
    /**
     * A2A task id of the superseded host that handed off and is waiting for U*d → A*d to settle.
     */
    public static final String METADATA_EVENT_DEFERRED_A2A_TASK_ID = "background_delegation_a2a_task_id";

    /**
     * {@link com.openjiuwen.core.controller.schema.InputEvent} metadata for remote MCP progress
     * rounds.
     */
    public static final String METADATA_EVENT_REMOTE_DELEGATION_PROGRESS = "remote_delegation_progress";
    public static final String METADATA_EVENT_PROGRESS_STAGE = "remote_delegation_progress_stage";
    public static final String METADATA_EVENT_MCP_TASK_ID = "remote_delegation_mcp_task_id";
    public static final String METADATA_EVENT_CORRELATION_ID = "remote_delegation_correlation_id";
    public static final String METADATA_EVENT_A2A_TASK_ID = "remote_delegation_a2a_task_id";
    /** Full progress payload snapshot copied from the routing event onto the react task. */
    public static final String METADATA_EVENT_REMOTE_DELEGATION_PAYLOAD = "remote_delegation_payload";

    /**
     * {@link com.openjiuwen.core.controller.schema.InputEvent} metadata for DA MCP async task
     * progress.
     */
    public static final String METADATA_EVENT_MCP_ASYNC_TASK_PROGRESS = "mcp_async_task_progress";
    public static final String METADATA_EVENT_SA_SESSION_ID = "mcp_async_task_sa_session_id";
    /** Full notify payload snapshot copied from the routing event onto the react task. */
    public static final String METADATA_EVENT_MCP_ASYNC_TASK_PAYLOAD = "mcp_async_task_payload";

    private McpAsyncTaskContracts() {
    }
}
