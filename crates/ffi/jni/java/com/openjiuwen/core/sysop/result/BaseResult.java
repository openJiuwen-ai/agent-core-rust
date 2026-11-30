/*
 * agent-core-rust — API compatible with agent-core-java (0.1.12)
 */
package com.openjiuwen.core.sysop.result;

import lombok.Data;
import lombok.experimental.SuperBuilder;

/**
 * Base result for sysop operations.
 * <p>
 * Mirrors agent-core-java's {@code BaseResult<T>}. The harness tools read
 * {@code code}/{@code message}/{@code data} reflectively (via
 * {@code AbstractHarnessTool.readIntField/readField/readStringField}), so the
 * Lombok-generated getters must expose those exact field names. {@code code}
 * is {@code 0} on success (matches {@code StatusCode.SUCCESS.getCode()}).
 *
 * <p>Uses {@code @SuperBuilder} so concrete subclasses' {@code @SuperBuilder}
 * can extend this builder. Subclasses also declare an explicit
 * {@code (int, String, T)} ctor for the static {@code success/failure}
 * factories.
 *
 * @param <T> the data payload type
 */
@Data
@SuperBuilder
public abstract class BaseResult<T extends Object> {
    /** 0 = success, non-zero = failure (matches StatusCode.SUCCESS.getCode() = 0). */
    private int code;
    private String message;
    private T data;

    protected BaseResult() {
    }

    protected BaseResult(int code, String message, T data) {
        this.code = code;
        this.message = message;
        this.data = data;
    }
}
