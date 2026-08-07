/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent;

import com.openjiuwen.core.common.logging.Loggers;
import com.openjiuwen.core.controller.schema.ControllerOutputChunk;
import com.openjiuwen.core.controller.schema.ControllerOutputPayload;
import com.openjiuwen.core.controller.schema.DataFrame;
import com.openjiuwen.core.duplexagent.stream.AgentStreamEvent;

import java.util.ArrayList;
import java.util.LinkedHashMap;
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
     * <p>Two shapes are recognized, tried in order:
     * <ol>
     *   <li><b>Single-layer (rust live path)</b> — rust
     *       {@code AgentStreamEvent::to_output_schema} emits
     *       {@code {type:"agent_stream_event", index:0, payload: <event to_map>}},
     *       where {@code payload} IS the event map
     *       ({@code {type:"AGENT_START", reply_id, payload}}). The event's
     *       {@code payload.type} is the event name, NOT "agent_stream_event".</li>
     *   <li><b>Triple-nested (legacy shape)</b> — an
     *       {@code AgentStreamEvent} folded inside a
     *       {@code ControllerOutputChunk → payload → DataFrame::Json → event map}
     *       ({@code {payload:{type:"agent_stream_event", data:[{type:"json",
     *       data: <event map>}]}}}). No current producer emits this; kept for
     *       compatibility with an assumed older Java fold.</li>
     * </ol>
     */
    @SuppressWarnings("unchecked")
    static AgentStreamEvent maybeHydrateAgentStreamEvent(Object item) {
        if (!(item instanceof Map<?, ?> raw)) {
            return null;
        }
        Map<String, Object> map = (Map<String, Object>) raw;

        // 1) Single-layer: outer frame type == "agent_stream_event", payload IS
        //    the event map ({type:"AGENT_START", reply_id, payload}).
        String outerType = firstString(map.get("type"), map.get("type_"));
        if ("agent_stream_event".equals(outerType)) {
            Object payloadObj = map.get("payload");
            if (payloadObj instanceof Map<?, ?> payloadRaw) {
                try {
                    AgentStreamEvent event = AgentStreamEvent.fromMap(
                            (Map<String, Object>) payloadRaw);
                    if (event != null) {
                        return event;
                    }
                } catch (Exception e) {
                    Loggers.AGENT.warning(
                            "ControllerStreamHydrator agent_stream_event (single-layer) parse error: "
                                    + e.getMessage());
                }
            }
            return null;
        }

        // 2) Legacy triple-nested: payload.type == "agent_stream_event" +
        //    payload.data[0].data == event map (DataFrame::Json fold).
        Object payloadObj = map.get("payload");
        if (!(payloadObj instanceof Map<?, ?> payloadRaw)) {
            return null;
        }
        Map<String, Object> payloadMap = (Map<String, Object>) payloadRaw;
        String payloadType = firstString(payloadMap.get("type"), payloadMap.get("type_"));
        if (!"agent_stream_event".equals(payloadType)) {
            return null;
        }
        Object dataObj = payloadMap.get("data");
        if (!(dataObj instanceof List<?> data) || data.isEmpty()) {
            return null;
        }
        Object frameObj = data.get(0);
        if (!(frameObj instanceof Map<?, ?> frameRaw)) {
            return null;
        }
        Map<String, Object> frameMap = (Map<String, Object>) frameRaw;
        Object eventDataObj = frameMap.get("data");
        if (!(eventDataObj instanceof Map<?, ?> eventRaw)) {
            return null;
        }
        try {
            return AgentStreamEvent.fromMap((Map<String, Object>) eventRaw);
        } catch (Exception e) {
            Loggers.AGENT.warning("ControllerStreamHydrator agent_stream_event parse error: " + e.getMessage());
            return null;
        }
    }

    /**
     * Rebuild a typed {@link ControllerOutputChunk} from the rust serde JSON map.
     */
    @SuppressWarnings("unchecked")
    static ControllerOutputChunk hydrateControllerChunk(Object item) {
        if (!(item instanceof Map<?, ?> raw)) {
            return null;
        }
        Map<String, Object> map = (Map<String, Object>) raw;
        Object payloadObj = map.get("payload");
        if (!(payloadObj instanceof Map<?, ?> payloadRaw)) {
            return null;
        }
        Map<String, Object> payloadMap = (Map<String, Object>) payloadRaw;
        String payloadType = firstString(payloadMap.get("type"), payloadMap.get("type_"));
        if (payloadType == null || payloadType.isBlank()) {
            return null;
        }
        List<DataFrame> frames = hydrateDataFrames(payloadMap.get("data"));
        Map<String, Object> metadata = null;
        Object metaObj = payloadMap.get("metadata");
        if (metaObj instanceof Map<?, ?> metaMap) {
            metadata = new LinkedHashMap<>((Map<String, Object>) metaMap);
        }
        ControllerOutputPayload payload = metadata == null
                ? new ControllerOutputPayload(payloadType, frames)
                : new ControllerOutputPayload(payloadType, frames, metadata);
        int index = 0;
        Object indexObj = map.get("index");
        if (indexObj instanceof Number n) {
            index = n.intValue();
        }
        boolean lastChunk = Boolean.TRUE.equals(map.get("last_chunk"))
                || Boolean.TRUE.equals(map.get("lastChunk"));
        return new ControllerOutputChunk(index, payload, lastChunk);
    }

    @SuppressWarnings("unchecked")
    private static List<DataFrame> hydrateDataFrames(Object dataObj) {
        if (!(dataObj instanceof List<?> list)) {
            return List.of();
        }
        List<DataFrame> frames = new ArrayList<>();
        for (Object frameObj : list) {
            if (!(frameObj instanceof Map<?, ?> frameMapRaw)) {
                continue;
            }
            Map<String, Object> frameMap = (Map<String, Object>) frameMapRaw;
            String frameType = firstString(frameMap.get("type"), frameMap.get("type_"));
            if ("text".equalsIgnoreCase(frameType)) {
                Object text = frameMap.get("text");
                if (text != null) {
                    frames.add(new DataFrame.TextDataFrame(String.valueOf(text)));
                }
            } else if ("json".equalsIgnoreCase(frameType)) {
                Object data = frameMap.get("data");
                if (data instanceof Map<?, ?> dataMap) {
                    frames.add(new DataFrame.JsonDataFrame(new LinkedHashMap<>((Map<String, Object>) dataMap)));
                } else if (data != null) {
                    Map<String, Object> wrap = new LinkedHashMap<>();
                    wrap.put("value", data);
                    frames.add(new DataFrame.JsonDataFrame(wrap));
                }
            }
        }
        return frames;
    }

    private static String firstString(Object a, Object b) {
        if (a != null) {
            String s = String.valueOf(a);
            if (!s.isBlank() && !"null".equals(s)) {
                return s;
            }
        }
        if (b != null) {
            String s = String.valueOf(b);
            if (!s.isBlank() && !"null".equals(s)) {
                return s;
            }
        }
        return null;
    }
}
