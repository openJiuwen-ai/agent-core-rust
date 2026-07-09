/*
 * agent-core-rust — API compatible with agent-core-java (0.1.12)
 *
 * Minimal StatusCode enum. The full agent-core-java StatusCode has 100+ codes
 * across a 494-line enum; only the codes that the slim rust jar's classes
 * actually reference are mirrored here. The Rust crate's
 * openjiuwen_core::common::exception::StatusCode is the source of truth for
 * code values — Java constants carry the matching int so the two sides agree
 * on the wire format (BaseError.code).
 *
 * Codes can be added as downstream classes need them.
 */

package com.openjiuwen.core.common.exception;

/**
 * Unified status code enum (slim subset).
 * <p>Mirrors the subset of agent-core-java's StatusCode used by the rust jar.
 * Code values MUST match {@code openjiuwen_core::common::exception::StatusCode}.
 */
public enum StatusCode {
    SUCCESS(0, "success"),
    ERROR(-1, "error"),

    // Agent 120000–129999
    AGENT_CONTROLLER_RUNTIME_ERROR(120100, "agent controller runtime error"),
    AGENT_TOOL_NOT_FOUND(120200, "agent tool not found"),

    // Model 181000–181999
    MODEL_SERVICE_CONFIG_ERROR(181000, "model service config error"),
    MODEL_PROVIDER_INVALID(181001, "model provider invalid"),
    MODEL_CALL_FAILED(181002, "model call failed"),

    // Tool 182000–182999
    TOOL_CARD_INVALID(182000, "tool card invalid"),
    TOOL_EXECUTION_ERROR(182100, "tool execution error"),

    // Common 188000–188999
    CONFIG_ERROR(188000, "config error"),
    PARAM_ERROR(188001, "param error"),

    // Session 190000–198999
    SESSION_ERROR(190000, "session error"),
    SESSION_NOT_FOUND_ERROR(190001, "session not found error"),

    // SysOperation 199000–199999
    SYS_OPERATION_ERROR(199000, "sys operation error"),
    SYS_OPERATION_CARD_PARAM_ERROR(199002, "sys operation card param error");

    private final int code;
    private final String message;

    StatusCode(int code, String message) {
        this.code = code;
        this.message = message;
    }

    public int getCode() {
        return code;
    }

    public String getMessage() {
        return message;
    }
}
