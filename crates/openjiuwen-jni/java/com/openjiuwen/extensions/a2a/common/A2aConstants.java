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

    private A2aConstants() {
    }
}
