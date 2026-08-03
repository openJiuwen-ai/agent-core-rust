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
     */
    @SuppressWarnings("unchecked")
    static AgentStreamEvent maybeHydrateAgentStreamEvent(Object item) {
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
