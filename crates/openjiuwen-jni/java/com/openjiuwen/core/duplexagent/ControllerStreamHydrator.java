/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent;

import com.openjiuwen.core.common.logging.Loggers;
import com.openjiuwen.core.common.schema.BridgeMappers;
import com.openjiuwen.core.controller.schema.ControllerOutputChunk;
import com.openjiuwen.core.controller.schema.ControllerOutputPayload;
import com.openjiuwen.core.controller.schema.DataFrame;
import com.openjiuwen.core.duplexagent.stream.AgentStreamEvent;
import com.openjiuwen.core.session.stream.OutputSchema;

import java.util.ArrayList;
import java.util.List;
import java.util.Map;

/**
 * Rebuild typed stream chunks from rust serde JSON maps (JNI callback / collect-all).
 */
final class ControllerStreamHydrator {

    private ControllerStreamHydrator() {
    }

    /**
     * Detect an {@code agent_stream_event} wrapper chunk and rebuild
     * {@link AgentStreamEvent}; returns {@code null} when not that shape.
     *
     * <p>Wire contract is rust snake_case (rust defines it, java adapts): the type
     * key is always {@code "type"} and the final-chunk flag is always
     * {@code "last_chunk"} — the former {@code type_} / {@code lastChunk}
     * camelCase fallbacks were removed once the rust contract was fixed.</p>
     *
     * <p>Single-layer shape (rust live path): rust
     * {@code AgentStreamEvent::to_output_schema} emits
     * {@code {type:"agent_stream_event", index:0, payload: <event to_map>}},
     * where {@code payload} IS the event map
     * ({@code {type:"AGENT_START", reply_id, payload}}). The event's
     * {@code payload.type} is the event name, NOT "agent_stream_event".
     * The former triple-nested legacy shape (a {@code ControllerOutputChunk →
     * payload → DataFrame::Json → event map} fold) had no current producer and
     * was removed; the event map itself is rebuilt by Jackson
     * ({@code AgentStreamEvent.fromWire}, {@code BridgeMappers.SNAKE}).
     */
    @SuppressWarnings("unchecked")
    static AgentStreamEvent maybeHydrateAgentStreamEvent(Object item) {
        if (!(item instanceof Map<?, ?> raw)) {
            return null;
        }
        Map<String, Object> map = (Map<String, Object>) raw;

        // Single-layer: outer frame type == "agent_stream_event", payload IS
        // the event map ({type:"AGENT_START", reply_id, payload}).
        String outerType = stringValue(map.get("type"));
        if (!"agent_stream_event".equals(outerType)) {
            return null;
        }
        Object payloadObj = map.get("payload");
        if (!(payloadObj instanceof Map<?, ?> payloadRaw)) {
            return null;
        }
        try {
            return BridgeMappers.SNAKE.convertValue(payloadRaw, AgentStreamEvent.class);
        } catch (Exception e) {
            Loggers.AGENT.warning(
                    "ControllerStreamHydrator agent_stream_event (single-layer) parse error: "
                            + e.getMessage());
            return null;
        }
    }

    /**
     * Rebuild a raw {@link OutputSchema} frame; returns {@code null} when the map
     * is not that shape.
     *
     * <p>Java's {@code ParallelControllerStreamIterator} yields
     * {@code Iterator<Object>}: a {@link ControllerOutputChunk} for
     * {@code controller_output} frames and the <b>raw {@code OutputSchema}</b> for
     * everything else ({@code nextItem = item} with no rebuild). Downstream
     * consumers branch on that runtime type — {@code
     * SystemAgentService.extractClientStreamEvent} drops a round's token deltas
     * with {@code rawChunk instanceof OutputSchema && "llm_output".equals(
     * schema.getType())}, so the visible SSE bubble comes from
     * {@link AgentStreamEvent} only.
     *
     * <p>Rust's {@code ParallelControllerStream::next_frame} preserves the same
     * distinction ({@code StreamFrame::Raw}) and the JNI bridge ships the whole
     * {@code {type_, index, payload}} envelope. Without this branch the frame
     * would arrive as a bare {@code LinkedTreeMap}, fail the {@code instanceof},
     * and surface the background-completion round as a spurious
     * {@code System Agent} bubble.
     *
     * <p>Rust serializes the field as {@code type_} (no serde rename), so both
     * spellings are accepted via {@link #firstString}.
     */
    @SuppressWarnings("unchecked")
    static OutputSchema maybeHydrateOutputSchema(Object item) {
        if (!(item instanceof Map<?, ?> raw)) {
            return null;
        }
        Map<String, Object> map = (Map<String, Object>) raw;
        String type = firstString(map.get("type"), map.get("type_"));
        if (type == null || type.isBlank()) {
            return null;
        }
        // `controller_output` belongs to hydrateControllerChunk;
        // `agent_stream_event` to maybeHydrateAgentStreamEvent.
        if ("controller_output".equals(type) || "agent_stream_event".equals(type)) {
            return null;
        }
        if (!map.containsKey("payload")) {
            return null;
        }
        int index = 0;
        Object indexObj = map.get("index");
        if (indexObj instanceof Number n) {
            index = n.intValue();
        }
        return new OutputSchema(type, index, map.get("payload"));
    }

    /**
     * Rebuild a typed {@link ControllerOutputChunk} from the rust serde JSON map.
     *
     * <p>Jackson (SNAKE_CASE + {@code DataFrame} {@code @JsonTypeInfo}) rebuilds
     * the chunk; the hand-written {@code map.get} version was replaced once the
     * polymorphic deserialization was verified equivalent (class-3 unification).
     * Semantics preserved: a missing/blank payload type yields {@code null}
     * (same as the original guard).
     */
    @SuppressWarnings("unchecked")
    static ControllerOutputChunk hydrateControllerChunk(Object item) {
        if (item == null) {
            return null;
        }
        try {
            ControllerOutputChunk chunk = BridgeMappers.SNAKE.convertValue(item, ControllerOutputChunk.class);
            if (chunk == null || chunk.getControllerPayload() == null) {
                return null;
            }
            String payloadType = chunk.getControllerPayload().getType();
            if (payloadType == null || payloadType.isBlank()) {
                return null;
            }
            return chunk;
        } catch (Exception e) {
            Loggers.AGENT.warning("ControllerStreamHydrator hydrateControllerChunk parse error: " + e.getMessage());
            return null;
        }
    }

    @SuppressWarnings("unchecked")
    private static List<DataFrame> hydrateDataFrames(Object dataObj) {
        if (!(dataObj instanceof List<?> list)) {
            return List.of();
        }
        List<DataFrame> frames = new ArrayList<>();
        for (Object frameObj : list) {
            try {
                DataFrame frame = BridgeMappers.SNAKE.convertValue(frameObj, DataFrame.class);
                if (frame != null) {
                    frames.add(frame);
                }
            } catch (Exception e) {
                // JsonDataFrame with a non-object `data` (rust Json{data: Value}
                // can carry a scalar/array): Jackson cannot bind it to the
                // record's Map field — preserve the original wrap compatibility.
                if (frameObj instanceof Map<?, ?> frameMap) {
                    Object data = frameMap.get("data");
                    if (data != null && !(data instanceof Map<?, ?>)) {
                        Map<String, Object> wrap = new java.util.LinkedHashMap<>();
                        wrap.put("value", data);
                        frames.add(new DataFrame.JsonDataFrame(wrap));
                    }
                }
            }
        }
        return frames;
    }

    private static String stringValue(Object v) {
        if (v == null) {
            return null;
        }
        String s = String.valueOf(v);
        if (s.isBlank() || "null".equals(s)) {
            return null;
        }
        return s;
    }

    /**
     * Pick the first non-blank string from two candidates — Rust serde fields
     * serialize as {@code type_} while Java consumers may carry {@code type}.
     */
    private static String firstString(Object a, Object b) {
        String s = stringValue(a);
        return s != null ? s : stringValue(b);
    }
}
