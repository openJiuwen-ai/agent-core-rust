/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.singleagent.delegation;

/**
 * Session state and message metadata keys for in-flight remote delegations.
 */
public final class InFlightDelegationKeys {

    public static final String STATE_KEY = "in_flight_delegations";

    /**
     * Session state: host React task ids / tool call ids superseded when a newer user turn
     * commits in-flight placeholders ({@link SupersededHostTaskStore}).
     */
    public static final String SUPERSEDED_HOST_STATE_KEY = "superseded_host_tasks";

    /** ToolMessage metadata: synthetic placeholder for a running delegation. */
    public static final String METADATA_SYNTHETIC = "synthetic";
    public static final String METADATA_IN_FLIGHT = "in_flight";
    public static final String METADATA_DELEGATION_STATUS = "delegation_status";
    public static final String METADATA_DELEGATION_STATUS_EXECUTING = "executing";
    public static final String METADATA_TOOL_NAME = "tool_name";

    /** ctx.extra: skip persisting tool result into the originating react loop. */
    public static final String SUPPRESS_TOOL_RESULT = "_background_delegation_suppress_tool_result";

    public static final String METADATA_BACKGROUND_COMPLETION = "background_completion";

    /** {@link com.openjiuwen.core.controller.schema.InputEvent} metadata for synthetic completion rounds. */
    public static final String METADATA_EVENT_BACKGROUND_COMPLETION = "background_delegation_complete";
    public static final String METADATA_EVENT_CALL_ID = "background_delegation_call_id";
    public static final String METADATA_EVENT_HOST_TASK_ID = "background_delegation_host_task_id";
    public static final String METADATA_EVENT_TOOL_NAME = "background_delegation_tool_name";
    /**
     * A2A task id of the superseded host that handed off and is waiting for U*d → A*d to settle.
     */
    public static final String METADATA_EVENT_DEFERRED_A2A_TASK_ID = "background_delegation_a2a_task_id";

    /**
     * Session state: {@code Map<hostReactTaskId, a2aTaskId>} claimed when a React host starts from
     * an inbound A2A invoke (see {@link com.openjiuwen.core.controller.modules.executor.ReActTaskExecutor}).
     */
    public static final String STATE_HOST_A2A_TASK_MAP = "host_a2a_task_map";

    /** {@link com.openjiuwen.core.controller.schema.InputEvent} metadata for remote MCP progress rounds. */
    public static final String METADATA_EVENT_REMOTE_DELEGATION_PROGRESS = "remote_delegation_progress";
    public static final String METADATA_EVENT_PROGRESS_STAGE = "remote_delegation_progress_stage";
    public static final String METADATA_EVENT_MCP_TASK_ID = "remote_delegation_mcp_task_id";
    public static final String METADATA_EVENT_CORRELATION_ID = "remote_delegation_correlation_id";
    public static final String METADATA_EVENT_A2A_TASK_ID = "remote_delegation_a2a_task_id";
    /** Full progress payload snapshot copied from the routing event onto the react task. */
    public static final String METADATA_EVENT_REMOTE_DELEGATION_PAYLOAD = "remote_delegation_payload";

    /** {@link com.openjiuwen.core.controller.schema.InputEvent} metadata for DA MCP async task progress. */
    public static final String METADATA_EVENT_MCP_ASYNC_TASK_PROGRESS = "mcp_async_task_progress";
    public static final String METADATA_EVENT_SA_SESSION_ID = "mcp_async_task_sa_session_id";
    /** Full notify payload snapshot copied from the routing event onto the react task. */
    public static final String METADATA_EVENT_MCP_ASYNC_TASK_PAYLOAD = "mcp_async_task_payload";

    private InFlightDelegationKeys() {
    }
}
