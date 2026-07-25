/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.extensions.a2a.common;

import java.util.List;

/**
 * Shared constants for openJiuwen A2A client and server.
 */
public final class A2aConstants {

    public static final String JSON_RPC_PATH = "/a2a/jsonrpc";

    public static final String WELL_KNOWN_AGENT_CARD_PATH = "/.well-known/agent-card.json";

    public static final String TRANSPORT_JSONRPC = "JSONRPC";

    public static final String DEFAULT_VERSION = "1.0.0";

    public static final List<String> DEFAULT_INPUT_MODES = List.of("text/plain", "application/json");

    public static final List<String> DEFAULT_OUTPUT_MODES = List.of("text/plain", "application/json");

    public static final String AGENT_EVENT_KIND = "event_kind";

    public static final String AGENT_EVENT_ARTIFACT_DELTA = "artifact_delta";

    /**
     * Mid-flight progress while a deferred A2A handoff is still pending.
     * Keep identical to core {@code DeferredA2aHandoffSettle.RESULT_TYPE_DELEGATION_PROGRESS}.
     */
    public static final String RESULT_TYPE_DELEGATION_PROGRESS = "delegation_progress";

    /**
     * System property for deferred A2A handoff settle timeout (seconds).
     * Keep identical to core {@code DeferredA2aHandoffSettle.DEFERRED_HANDOFF_TIMEOUT_PROPERTY}.
     */
    public static final String DEFERRED_HANDOFF_TIMEOUT_PROPERTY =
            "openjiuwen.a2a.deferred-handoff-timeout-seconds";

    private static final long DEFAULT_DEFERRED_HANDOFF_TIMEOUT_SECONDS = 600L;

    private A2aConstants() {
    }

    public static boolean isDelegationProgressType(Object resultType) {
        return resultType != null
                && RESULT_TYPE_DELEGATION_PROGRESS.equalsIgnoreCase(String.valueOf(resultType).trim());
    }

    /** Timeout used when the A2A executor waits for a deferred handoff settle. */
    public static long resolveDeferredHandoffTimeoutSeconds() {
        String configured = System.getProperty(DEFERRED_HANDOFF_TIMEOUT_PROPERTY);
        if (configured != null && !configured.isBlank()) {
            try {
                return Long.parseLong(configured.trim());
            } catch (NumberFormatException ignored) {
                // fall through
            }
        }
        return DEFAULT_DEFERRED_HANDOFF_TIMEOUT_SECONDS;
    }
}
