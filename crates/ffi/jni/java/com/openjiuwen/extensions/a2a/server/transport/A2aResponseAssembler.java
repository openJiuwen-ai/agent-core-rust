/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.extensions.a2a.server.transport;

import com.google.gson.JsonElement;
import com.google.gson.JsonObject;
import com.google.gson.JsonParser;
import org.a2aproject.sdk.jsonrpc.common.json.JsonProcessingException;
import org.a2aproject.sdk.jsonrpc.common.json.JsonUtil;
import org.a2aproject.sdk.jsonrpc.common.wrappers.A2AErrorResponse;
import org.a2aproject.sdk.jsonrpc.common.wrappers.A2AResponse;
import org.a2aproject.sdk.jsonrpc.common.wrappers.SendStreamingMessageResponse;
import org.a2aproject.sdk.spec.A2AError;
import org.a2aproject.sdk.spec.Message;
import org.a2aproject.sdk.spec.StreamingEventKind;
import org.a2aproject.sdk.spec.Task;
import org.a2aproject.sdk.spec.TaskArtifactUpdateEvent;
import org.a2aproject.sdk.spec.TaskStatusUpdateEvent;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;

/**
 * Re-arms a Rust {@code JsonRpcResponse} JSON value (the A2A wire shape
 * produced by {@code openjiuwen_core::extension::a2a::json_rpc_dispatch}) as an SDK
 * {@link A2AResponse} the Spring demo controller can serialize — **the only
 * place the sealed {@code A2AResponse} hierarchy is entered.**
 *
 * <p>{@code A2AResponse} is sealed (its {@code permits} clause lists the SDK
 * concrete subclasses), so a free {@code RawA2aResponse} subclass is illegal.
 * Instead this assembler reuses the SDK concrete subclasses the Rust dispatch
 * maps to:
 * <ul>
 *   <li>success → {@link SendStreamingMessageResponse} carrying the
 *       {@link StreamingEventKind} rebuilt from the Rust {@code result}
 *       (dispatched on the event-kind key: {@code task}/{@code message}/
 *       {@code statusUpdate}/{@code artifactUpdate} — same keys the Rust
 *       {@code StreamResponse} serializer emits and the SDK
 *       {@code StreamingEventKindTypeAdapter} reads);</li>
 *   <li>error → {@link A2AErrorResponse} with a rebuilt {@link A2AError}
 *       (matches the SDK error wire shape so A2A clients keep parsing
 *       {@code error.code}/{@code error.message}; the Rust {@code data}
 *       detail-array is dropped, matching the prior Java SDK transport which
 *       also serialized {@code A2AError} via the SDK adapter).</li>
 * </ul>
 *
 * <p>Gson rebuilds the inner event via {@link JsonUtil#fromJson} so the
 * per-event field shape stays the A2A spec shape the Rust protojson produces
 * (camelCase; proto enums like {@code TASK_STATE_COMPLETED}; the SDK records
 * + registered adapters — {@code OffsetDateTimeTypeAdapter}, {@code PartTypeAdapter},
 * {@code StreamingEventKindTypeAdapter} — round-trip the same spec bytes).
 */
public final class A2aResponseAssembler {

    private static final Logger LOG = LoggerFactory.getLogger(A2aResponseAssembler.class);

    private A2aResponseAssembler() {
    }

    /**
     * Build an {@link A2AResponse} from one Rust {@code JsonRpcResponse} JSON.
     *
     * @param responseJson the {@code {"jsonrpc","id","result"|"error"}} bytes
     *                     (one SSE event from the Rust transport stream, or a
     *                     unary response)
     */
    public static A2AResponse<?> toResponse(String responseJson) {
        JsonObject obj = JsonParser.parseString(responseJson).getAsJsonObject();
        Object id = id(obj.get("id"));
        if (obj.has("error") && obj.get("error").isJsonObject()) {
            return new A2AErrorResponse(id, toA2AError(obj.getAsJsonObject("error")));
        }
        JsonElement result = obj.get("result");
        StreamingEventKind event = result != null && result.isJsonObject()
                ? toStreamingEvent(result.getAsJsonObject())
                : null;
        // The SendStreamingMessageResponse success constructor rejects a null
        // result ("Invalid JSON-RPC success response"). When the event rebuild
        // failed (or the Rust result was not an event envelope), fall back to a
        // minimal Task so the SSE line still carries a valid StreamingEventKind
        // rather than dropping the event (and breaking SSE framing / the JSON-RPC id).
        if (event == null) {
            LOG.warn("Falling back to minimal Task event for result: {}",
                    result != null ? result.toString() : "<absent>");
            event = Task.builder().id("unknown").contextId("unknown").build();
        }
        String jsonrpc = str(obj, "jsonrpc", "2.0");
        return new SendStreamingMessageResponse(jsonrpc, id, event, null);
    }

    /**
     * Dispatch the Rust {@code result} object (an event envelope like
     * {@code {"task":{...}}} / {@code {"artifactUpdate":{...}}}) to the SDK
     * concrete event, mirroring the SDK
     * {@code StreamingEventKindTypeAdapter.read} key table.
     */
    private static StreamingEventKind toStreamingEvent(JsonObject result) {
        StreamingEventKind knownEvent = toKnownEvent(result);
        if (knownEvent != null) {
            return knownEvent;
        }
        // Unknown event kind — emit a degenerate task so the SSE line still has
        // a valid {@code StreamingEventKind} (the SDK serializer requires one).
        LOG.warn("Unknown A2A streaming event kind: {}", result.keySet());
        return Task.builder().id("unknown").contextId("unknown").build();
    }

    /**
     * 按事件键把 Rust result 分派到 SDK 的具体事件类型。
     *
     * @param result Rust {@code result} JSON 对象
     * @return 对应的事件对象；事件键无法识别时返回 null
     */
    private static StreamingEventKind toKnownEvent(JsonObject result) {
        StreamingEventKind event = null;
        if (result.has("task")) {
            event = fromJson(result.get("task"), Task.class);
        } else if (result.has("message")) {
            event = fromJson(result.get("message"), Message.class);
        } else if (result.has("statusUpdate")) {
            event = fromJson(result.get("statusUpdate"), TaskStatusUpdateEvent.class);
        } else if (result.has("artifactUpdate")) {
            event = fromJson(result.get("artifactUpdate"), TaskArtifactUpdateEvent.class);
        } else if (result.has("id") && result.has("status")) {
            // Unary GetTask response: the JSON-RPC {@code result} IS the bare Task
            // object itself (A2A spec: tasks/get returns Task, not an event envelope
            // — unlike SendStreamingMessage which wraps in {task:{...}}). Rust
            // dispatch faithfully mirrors this (dispatch.rs GET_TASK branch returns
            // protojson_value(&r) unwrapped). Recognize the bare-Task shape (has both
            // {@code id} and {@code status}) so it round-trips with its real
            // {@code contextId}, instead of degenerating to an id/contextId-less
            // "unknown" task whose null contextId the SDK Builder then rejects
            // (Task$Builder.build Assert.checkNotNullParam → IAE 500).
            event = fromJson(result, Task.class);
        }
        return event;
    }

    /** Rebuild an {@link A2AError} from the Rust {@code error} object. */
    private static A2AError toA2AError(JsonObject error) {
        Integer code = error.has("code") && error.get("code").isJsonPrimitive()
                ? error.get("code").getAsInt() : null;
        String message = str(error, "message", "unknown error");
        // SDK A2AError carries {@code details} (Map); Rust carries {@code data}
        // (array of typed detail objects). We surface Rust's {@code data} as the
        // SDK {@code details} map under a single {@code "data"} key when present,
        // so the error is not silently truncated. Most dispatch-layer errors have
        // no {@code data}, so the wire stays {@code {code,message}}.
        java.util.Map<String, Object> details = null;
        if (error.has("data") && !error.get("data").isJsonNull()) {
            details = new java.util.LinkedHashMap<>();
            try {
                details.put("data", JsonUtil.fromJson(error.get("data").toString(), Object.class));
            } catch (JsonProcessingException e) {
                LOG.warn("Failed to parse A2A error data: {}", e.getMessage());
            }
        }
        return new A2AError(code, message, details);
    }

    private static <T> T fromJson(JsonElement element, Class<T> type) {
        try {
            return JsonUtil.fromJson(element.toString(), type);
        } catch (JsonProcessingException e) {
            LOG.warn("Failed to rebuild {} from Rust event: {}", type.getSimpleName(), e.getMessage());
            throw new IllegalStateException("fromJson() returned no value");
        }
    }

    private static String str(JsonObject obj, String key, String fallback) {
        return obj.has(key) && obj.get(key).isJsonPrimitive() ? obj.get(key).getAsString() : fallback;
    }

    /** Map the Rust JSON-RPC id (number/string/null) to a plain Java object. */
    private static Object id(JsonElement element) {
        if (element == null || element.isJsonNull()) {
            throw new IllegalStateException("id() returned no value");
        }
        if (element.isJsonPrimitive()) {
            if (element.getAsJsonPrimitive().isNumber()) {
                return element.getAsJsonPrimitive().getAsNumber();
            }
            return element.getAsString();
        }
        return element.toString();
    }
}
