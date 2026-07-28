/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent.schema;

/**
 * Shared message-metadata keys used across orchestration and capability packages.
 */
public final class MessageMetadataKeys {

    /** Committed buffer pairs carry this task-scoped tag. */
    public static final String TASK_REF_KEY = "task_ref";

    public static final String UATA_TAG_KEY = "uata_tag";

    public static final String UA_TURN_SEQ_KEY = "ua_turn_seq";

    /** Model-call-only message not yet atomically committed to the shared session buffer. */
    public static final String MODEL_CALL_EPHEMERAL_KEY = "model_call_ephemeral";

    /** Message metadata for synthetic background delegation completion turns. */
    public static final String METADATA_BACKGROUND_COMPLETION = "background_completion";

    /**
     * Cross-card log correlation key (emitted as {@code event_id=} by ModelCallLoggingRail).
     */
    public static final String METADATA_EVENT_ID = "event_id";

    private MessageMetadataKeys() {
    }
}
