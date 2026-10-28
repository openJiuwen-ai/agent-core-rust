package com.openjiuwen.core.multiagent;

/** Error returned by {@link MultiAgentTeam} / the JNI team bridge. */
public final class MultiAgentException extends RuntimeException {

    private final int code;
    private final String status;

    public MultiAgentException(int code, String status, String message) {
        super(message);
        this.code = code;
        this.status = status == null ? "" : status;
    }

    /**
     * Async-runtime errors carry a stable string code ({@code TEAM_BUSY},
     * {@code LAT_TEAM_NOT_FOUND}, …) rather than the sync bridge's numeric code.
     * That code is exposed through {@link #status()} and {@link #getStatus()}.
     */
    public MultiAgentException(String code, String message) {
        this(0, code, message);
    }

    public int code() {
        return code;
    }

    public int getCode() {
        return code;
    }

    public String status() {
        return status;
    }

    public String getStatus() {
        return status;
    }
}
