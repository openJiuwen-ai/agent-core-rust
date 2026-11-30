/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.common.exception;

import com.fasterxml.jackson.core.JsonProcessingException;
import com.fasterxml.jackson.databind.ObjectMapper;

import java.util.Collections;
import java.util.HashMap;
import java.util.Map;

/**
 * Framework unified exception base class.
 *
 * <p>Key design points:</p>
 * <ul>
 *   <li>{@link StatusCode} is the primary semantic identifier</li>
 *   <li>Exception type represents control / recovery semantics</li>
 *   <li>Message rendering is template-based and lazy-safe</li>
 * </ul>
 *
 * <p>Mirrors Python's {@code BaseError} class.</p>
 */
public class BaseError extends RuntimeException {

    private final StatusCode status;
    private final int code;
    private final Map<String, Object> params;
    private final Object details;
    private final String templateMessage;
    private final String message;

    /**
     * Whether this error is recoverable (can be retried).
     * <p>Lazily derived from {@link #defaultRecoverable()} on first access: the
     * constructor must not call an overridable method (G.OBJ.02), and the
     * subclass override is only meaningful once the subclass is constructed.
     */
    private Boolean recoverable;

    /**
     * Whether this error is fatal (must abort execution).
     * <p>Lazily derived from {@link #defaultFatal()} on first access, same reason
     * as {@link #recoverable}.
     */
    private Boolean fatal;

    /**
     * Construct a new BaseError.
     *
     * @param status  the status code
     * @param msg     optional custom message (overrides template)
     * @param details optional additional details
     * @param cause   optional root cause
     * @param params  template parameters for message rendering
     */
    public BaseError(StatusCode status, String msg, Object details, Throwable cause,
                     Map<String, Object> params) {
        super(msg != null ? msg : renderMessage(status, params), cause);
        this.status = status;
        this.code = status.getCode();
        this.params = params != null ? Collections.unmodifiableMap(new HashMap<>(params)) : Collections.emptyMap();
        this.details = details;
        this.templateMessage = renderMessage(status, params);
        this.message = msg != null ? msg : this.templateMessage;
    }

    /**
     * Convenience constructor with builder-style params.
     *
     * @param status  the status code
     * @param msg     optional custom message
     * @param details optional additional details
     * @param cause   optional root cause
     */
    public BaseError(StatusCode status, String msg, Object details, Throwable cause) {
        this(status, msg, details, cause, Collections.emptyMap());
    }

    /**
     * Creates a BaseError with status and template parameters.
     *
     * @param status the status code
     * @param params template parameters for message rendering
     */
    public BaseError(StatusCode status, Map<String, Object> params) {
        this(status, null, null, null, params);
    }

    /**
     * Creates a BaseError with status only.
     *
     * @param status the status code
     */
    public BaseError(StatusCode status) {
        this(status, null, null, null, Collections.emptyMap());
    }

    // ======================== Template rendering ========================

    /**
     * Render error message from StatusCode template in a safe manner.
     * Missing placeholders are replaced with {@code <missing:key>}.
     *
     * @param status the status code containing the message template
     * @param params the parameters for template substitution
     * @return the rendered message string
     */
    static String renderMessage(StatusCode status, Map<String, Object> params) {
        if (status == null || status.getErrmsg() == null || status.getErrmsg().isEmpty()) {
            return "";
        }
        String template = status.getErrmsg();
        if (params == null || params.isEmpty()) {
            return template;
        }
        // formatTemplate 只做字符串拼接与 Map 查表，不会抛异常，无需再包一层兜底。
        return formatTemplate(template, params);
    }

    /**
     * Safe template formatting. Placeholders use {@code {key}} syntax.
     * Missing keys are replaced with {@code <missing:key>}.
     *
     * @param template the message template with {key} placeholders
     * @param params   the parameters for substitution
     * @return the formatted string
     */
    static String formatTemplate(String template, Map<String, Object> params) {
        if (template == null || template.isEmpty()) {
            return "";
        }
        StringBuilder sb = new StringBuilder(template.length() * 2);
        int i = 0;
        while (i < template.length()) {
            char c = template.charAt(i);
            if (c != '{') {
                sb.append(c);
                i++;
                continue;
            }
            int end = template.indexOf('}', i + 1);
            if (end <= i) {
                sb.append(c);
                i++;
                continue;
            }
            appendParam(sb, template.substring(i + 1, end), params);
            i = end + 1;
        }
        return sb.toString();
    }

    /** 追加单个占位符的取值；缺参时写 {@code <missing:key>}。 */
    private static void appendParam(StringBuilder sb, String key, Map<String, Object> params) {
        if (!params.containsKey(key)) {
            sb.append("<missing:").append(key).append('>');
            return;
        }
        Object val = params.get(key);
        sb.append(val != null ? val.toString() : "null");
    }

    // ======================== Structured output ========================

    /**
     * Standard structured output for API / RPC / logging.
     *
     * @return a map representation of this error
     */
    public Map<String, Object> toMap() {
        Map<String, Object> map = new HashMap<>();
        map.put("code", code);
        map.put("status", status.name());
        map.put("message", templateMessage);
        map.put("params", params);
        map.put("raw_message", message);
        map.put("details", details);
        return map;
    }

    /**
     * Serialize this error to a JSON string.
     *
     * @return JSON representation of the error
     */
    public String toJson() {
        try {
            return new ObjectMapper().writeValueAsString(toMap());
        } catch (JsonProcessingException e) {
            return toString();
        }
    }


    /**
     * Auto-generated for codecheck compliance.
     */
    public StatusCode getStatus() {
        return status;
    }

    /**
     * Auto-generated for codecheck compliance.
     */
    public int getCode() {
        return code;
    }

    /**
     * Auto-generated for codecheck compliance.
     */
    public Map<String, Object> getParams() {
        return params;
    }

    /**
     * Auto-generated for codecheck compliance.
     */
    public Object getDetails() {
        return details;
    }

    /**
     * Auto-generated for codecheck compliance.
     */
    public String getTemplateMessage() {
        return templateMessage;
    }

    @Override
    /**
     * Auto-generated for codecheck compliance.
     */
    public String getMessage() {
        return message;
    }

    /**
     * Auto-generated for codecheck compliance.
     */
    public boolean isRecoverable() {
        if (recoverable == null) {
            recoverable = defaultRecoverable();
        }
        return recoverable;
    }

    /**
     * Auto-generated for codecheck compliance.
     */
    public boolean isFatal() {
        if (fatal == null) {
            fatal = defaultFatal();
        }
        return fatal;
    }

    @Override
    /**
     * Auto-generated for codecheck compliance.
     */
    public String toString() {
        return "[" + code + "] " + message;
    }

    // ======================== Subclass overrides ========================

    /** Subclasses override to define default recoverability. */
    protected boolean defaultRecoverable() {
        return false;
    }

    /** Subclasses override to define default fatality. */
    protected boolean defaultFatal() {
        return false;
    }
}
