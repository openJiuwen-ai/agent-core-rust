/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.singleagent.delegation;

/**
 * Session / callback keys for suspended remote-agent delegations.
 */
public final class PendingRemoteDelegationKeys {

    public static final String STATE_KEY = "openjiuwen.pending_remote_delegation";

    public static final String PROMPT_INJECTED_EXTRA = "pending_delegation_prompt_injected";

    public static final String DELEGATE_SESSION_INFIX = ":delegate:";

    /** Map key for the remote agent service base URL used on the delegation turn (sticky resume). */
    public static final String REMOTE_BASE_URL = "remote_base_url";

    /** Legacy SA tool argument; stripped on dispatch and ignored. */
    public static final String RESUME_ARG = "resume";

    /** Child conversation id used on the most recent remote delegation dispatch (for pending save). */
    public static final String ACTIVE_CHILD_CONVERSATION_KEY = "active_child_conversation_id";

    /** Set on {@code beforeToolCall} when resuming an async MCP pending remote delegation. */
    public static final String RESUME_CALL_EXTRA = "pending_delegation_resume_call";

    private PendingRemoteDelegationKeys() {
    }
}
