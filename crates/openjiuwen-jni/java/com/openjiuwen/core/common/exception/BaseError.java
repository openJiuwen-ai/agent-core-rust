/*
 * agent-core-rust — API compatible with agent-core-java (0.1.12)
 *
 * Minimal BaseError. agent-core-java's BaseError is a rich RuntimeException
 * subclass with template-message rendering, recoverable/fatal flags, and a
 * StatusMapping-driven class hierarchy. The slim rust jar only needs the
 * shape that SysOperationCard.validateMode throws (and jiuwen_sa_java never
 * triggers that path), so this mirrors the public surface: status + code +
 * message + params, extends RuntimeException. The Rust crate's
 * openjiuwen_core::common::exception::BaseError remains the semantic source;
 * this Java class is the throwable projection for the JVM side.
 */

package com.openjiuwen.core.common.exception;

import java.util.Collections;
import java.util.HashMap;
import java.util.Map;

/**
 * Framework unified exception base (slim).
 */
public class BaseError extends RuntimeException {

    private final StatusCode status;
    private final int code;
    private final Map<String, Object> params;

    public BaseError(StatusCode status, String message) {
        this(status, message, null, Collections.emptyMap());
    }

    public BaseError(StatusCode status, String message, Map<String, Object> params) {
        this(status, message, null, params);
    }

    public BaseError(StatusCode status, String message, Throwable cause, Map<String, Object> params) {
        super(message != null ? message : (status != null ? status.getMessage() : ""), cause);
        this.status = status != null ? status : StatusCode.ERROR;
        this.code = this.status.getCode();
        this.params = params != null
                ? Collections.unmodifiableMap(new HashMap<>(params))
                : Collections.emptyMap();
    }

    public StatusCode getStatus() {
        return status;
    }

    public int getCode() {
        return code;
    }

    public Map<String, Object> getParams() {
        return params;
    }

    public boolean isRecoverable() {
        // Execution-class codes are recoverable in the Rust model; mirror that.
        return status == StatusCode.AGENT_CONTROLLER_RUNTIME_ERROR
                || status == StatusCode.MODEL_CALL_FAILED
                || status == StatusCode.TOOL_EXECUTION_ERROR
                || status == StatusCode.SYS_OPERATION_ERROR;
    }

    public boolean isFatal() {
        // Framework/validation codes are non-recoverable; treat everything not
        // recoverable as fatal for the slim jar's purposes.
        return !isRecoverable() && status != StatusCode.SUCCESS;
    }
}
