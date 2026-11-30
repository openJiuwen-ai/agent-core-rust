package com.openjiuwen.jni;

import com.fasterxml.jackson.databind.JsonNode;
import com.fasterxml.jackson.databind.ObjectMapper;

/**
 * Typed view of a {@code nativeStart} response
 * ({@code {"ok":true,"taskId":"lat_...","status":"STARTED"}}).
 */
public final class LocalAsyncToolHandle {

    private static final ObjectMapper MAPPER = new ObjectMapper();

    private final String taskId;
    private final LocalAsyncToolStatus status;

    public LocalAsyncToolHandle(String taskId, LocalAsyncToolStatus status) {
        this.taskId = taskId;
        this.status = status;
    }

    public String taskId() {
        return taskId;
    }

    public LocalAsyncToolStatus status() {
        return status;
    }

    public boolean accepted() {
        return taskId != null && !taskId.isEmpty();
    }

    /**
     * Parse a native start response.
     *
     * @throws IllegalStateException when the response is malformed or
     *         {@code ok=false}; the message carries the {@code LAT_*} error code
     */
    public static LocalAsyncToolHandle fromJson(String responseJson) {
        try {
            JsonNode root = MAPPER.readTree(responseJson);
            if (root == null || !root.path("ok").asBoolean(false)) {
                String code = root == null
                        ? "LAT_INVALID_RESPONSE"
                        : root.path("error").path("code").asText("LAT_ERROR");
                String message = root == null
                        ? String.valueOf(responseJson)
                        : root.path("error").path("message").asText("");
                throw new IllegalStateException(
                        code + (message.isEmpty() ? "" : ": " + message));
            }
            return new LocalAsyncToolHandle(
                    root.path("taskId").asText(null),
                    LocalAsyncToolStatus.fromWire(root.path("status").asText(null)));
        } catch (IllegalStateException e) {
            throw e;
        } catch (com.fasterxml.jackson.core.JsonProcessingException e) {
            throw new IllegalStateException(
                    "invalid local async tool response: " + responseJson, e);
        }
    }

    @Override
    public String toString() {
        return "LocalAsyncToolHandle{taskId='" + taskId + "', status=" + status + '}';
    }
}
