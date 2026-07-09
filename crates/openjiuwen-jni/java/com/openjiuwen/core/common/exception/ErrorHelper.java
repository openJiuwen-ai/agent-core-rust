/*
 * agent-core-rust — API compatible with agent-core-java (0.1.12)
 *
 * Minimal ErrorHelper. agent-core-java's ErrorHelper delegates to a
 * StatusMapping that resolves each StatusCode to a specific BaseError subclass
 * and renders template messages. The slim rust jar only needs the shape used
 * by SysOperationCard.validateMode (buildError(status, kvPairs) where kvPairs
 * populates template params like {error_msg}). Message rendering here does
 * simple {key} substitution from params — enough for the validateMode path.
 *
 * The Rust crate's openjiuwen_core::common::exception::build_error remains the
 * semantic core; this Java helper is the throwable projection for the JVM.
 */

package com.openjiuwen.core.common.exception;

import java.util.LinkedHashMap;
import java.util.Map;

/**
 * Framework error helper (slim).
 */
public final class ErrorHelper {

    private ErrorHelper() {
    }

    /** Build an error with no params. */
    public static BaseError buildError(StatusCode status) {
        return new BaseError(status, status != null ? status.getMessage() : null);
    }

    /**
     * Build an error from alternating key/value string pairs.
     * Pairs populate the error's params map; the template message
     * (e.g. "...reason: {error_msg}") is rendered by substituting {key}.
     */
    public static BaseError buildError(StatusCode status, String... kvPairs) {
        if (kvPairs == null || kvPairs.length == 0) {
            return buildError(status);
        }
        Map<String, Object> params = new LinkedHashMap<>();
        for (int i = 0; i + 1 < kvPairs.length; i += 2) {
            params.put(kvPairs[i], kvPairs[i + 1]);
        }
        return buildError(status, null, null, null, params);
    }

    /**
     * Build an error with custom message and details.
     */
    public static BaseError buildError(StatusCode status, String msg, Object details,
                                       Throwable cause, Map<String, Object> params) {
        String message = msg != null ? msg : renderMessage(status, params);
        return new BaseError(status, message, cause, params);
    }

    /** Throw immediately. */
    public static void raiseError(StatusCode status) {
        throw buildError(status);
    }

    /** Render the status's template message by substituting {key} from params. */
    private static String renderMessage(StatusCode status, Map<String, Object> params) {
        String template = status != null ? status.getMessage() : "";
        if (template == null || template.isEmpty() || params == null || params.isEmpty()) {
            return template;
        }
        String rendered = template;
        for (Map.Entry<String, Object> e : params.entrySet()) {
            String placeholder = "{" + e.getKey() + "}";
            String value = e.getValue() != null ? String.valueOf(e.getValue()) : "";
            rendered = rendered.replace(placeholder, value);
        }
        return rendered;
    }
}
