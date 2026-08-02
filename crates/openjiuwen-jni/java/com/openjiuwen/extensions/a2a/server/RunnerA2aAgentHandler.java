/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.extensions.a2a.server;

import com.openjiuwen.core.controller.schema.ControllerOutputChunk;
import com.openjiuwen.core.controller.schema.ControllerOutputPayload;
import com.openjiuwen.core.controller.schema.DataFrame;
import com.openjiuwen.core.controller.schema.EventType;
import com.openjiuwen.core.runner.Runner;
import com.openjiuwen.core.session.stream.OutputSchema;
import com.openjiuwen.core.session.stream.StreamMode;
import com.openjiuwen.core.duplexagent.schema.DeferredA2aHandoffSettle;
import com.openjiuwen.core.duplexagent.schema.InFlightDelegationKeys;

import java.util.Iterator;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.concurrent.TimeUnit;

/**
 * Default {@link A2aAgentHandler} that delegates to the local openJiuwen {@link Runner}.
 */
public class RunnerA2aAgentHandler implements A2aAgentHandler {

    private final String agentId;
    private final String agentName;
    private final String agentDescription;

    public RunnerA2aAgentHandler(String agentId) {
        this(agentId, agentId, null);
    }

    public RunnerA2aAgentHandler(String agentId, String agentName, String agentDescription) {
        this.agentId = agentId;
        this.agentName = agentName != null ? agentName : agentId;
        this.agentDescription = agentDescription;
    }

    @Override
    public String getAgentId() {
        return agentId;
    }

    @Override
    public String getAgentName() {
        return agentName;
    }

    @Override
    public String getAgentDescription() {
        return agentDescription != null ? agentDescription : "";
    }

    @Override
    @SuppressWarnings("unchecked")
    public Map<String, Object> invoke(Map<String, Object> inputs, A2aRequestContext context) throws Exception {
        String taskId = context != null ? context.getTaskId() : null;
        A2aTaskExecutionRegistry.global().register(taskId);
        DeferredA2aHandoffSettle.bindA2aTaskId(taskId);
        try {
            Object sessionParam = resolveSessionParam(context, inputs);
            Map<String, Object> invokeInputs = withDeferredA2aTaskId(inputs, taskId);
            Object result = Runner.runAgent(agentId, invokeInputs, sessionParam, null);
            if (result instanceof Map<?, ?> map) {
                return stringifyKeys(map);
            }
            return Map.of("response", result);
        } finally {
            DeferredA2aHandoffSettle.clearA2aTaskId();
            A2aTaskExecutionRegistry.global().unregister(taskId);
        }
    }

    @Override
    @SuppressWarnings("unchecked")
    public Iterator<Map<String, Object>> stream(Map<String, Object> inputs, A2aRequestContext context)
            throws Exception {
        String taskId = context != null ? context.getTaskId() : null;
        A2aTaskExecutionRegistry.global().register(taskId);
        DeferredA2aHandoffSettle.bindA2aTaskId(taskId);
        Iterator<Object> delegate;
        try {
            Object sessionParam = resolveSessionParam(context, inputs);
            Map<String, Object> streamingInputs = withDeferredA2aTaskId(inputs, taskId);
            delegate = Runner.runAgentStreaming(
                    agentId, streamingInputs, sessionParam, null, List.of(StreamMode.OUTPUT));
        } catch (Exception e) {
            DeferredA2aHandoffSettle.clearA2aTaskId();
            A2aTaskExecutionRegistry.global().unregister(taskId);
            throw e;
        }
        return new Iterator<>() {
            private boolean released;

            private void releaseIfNeeded() {
                if (!released) {
                    released = true;
                    DeferredA2aHandoffSettle.clearA2aTaskId();
                    A2aTaskExecutionRegistry.global().unregister(taskId);
                }
            }

            @Override
            public boolean hasNext() {
                boolean more = delegate.hasNext();
                if (!more) {
                    releaseIfNeeded();
                }
                return more;
            }

            @Override
            public Map<String, Object> next() {
                try {
                    Object value = delegate.next();
                    if (value instanceof OutputSchema schema) {
                        return outputSchemaToResult(schema);
                    }
                    if (value instanceof Map<?, ?> map) {
                        Map<String, Object> normalized = stringifyKeys(map);
                        Map<String, Object> fromSchema = tryNormalizeOutputSchemaMap(normalized);
                        return fromSchema != null ? fromSchema : normalized;
                    }
                    return Map.of("output", String.valueOf(value));
                } catch (RuntimeException | Error e) {
                    releaseIfNeeded();
                    throw e;
                }
            }
        };
    }

    static Map<String, Object> outputSchemaToResult(OutputSchema schema) {
        if (schema instanceof ControllerOutputChunk chunk) {
            Map<String, Object> taskResult = extractReactTaskResult(chunk);
            if (taskResult != null) {
                return taskResult;
            }
        }
        if (schema.getPayload() instanceof Map<?, ?> payloadMap) {
            Map<String, Object> payload = stringifyKeys(payloadMap);
            Object resultType = payload.get("result_type");
            if ("input_required".equalsIgnoreCase(String.valueOf(resultType))) {
                Map<String, Object> result = new LinkedHashMap<>(payload);
                Object output = result.get("output");
                if (output == null || String.valueOf(output).isBlank()) {
                    Object response = result.get("response");
                    if (response != null && !String.valueOf(response).isBlank()) {
                        result.put("output", String.valueOf(response));
                    } else {
                        result.putIfAbsent("output", "");
                    }
                }
                return result;
            }
            Object output = payload.get("output");
            if (output != null && !String.valueOf(output).isBlank()) {
                return payload;
            }
            if (payload.get("content") != null) {
                String content = String.valueOf(payload.get("content"));
                if (isInternalAgentStreamEventText(content)) {
                    return Map.of("output", "");
                }
                Map<String, Object> result = new LinkedHashMap<>();
                result.put("output", content);
                copyUiStreamMetadata(payload, result);
                return result;
            }
        }
        return Map.of("output", "");
    }

    private static Map<String, Object> extractReactTaskResult(ControllerOutputChunk chunk) {
        ControllerOutputPayload payload = chunk.getControllerPayload();
        if (payload == null || !EventType.TASK_COMPLETION.getValue().equals(payload.getType())) {
            return null;
        }
        if (payload.getData() == null) {
            return null;
        }
        for (DataFrame frame : payload.getData()) {
            if (frame instanceof DataFrame.JsonDataFrame jsonFrame && jsonFrame.data() != null) {
                Map<String, Object> data = new LinkedHashMap<>();
                jsonFrame.data().forEach((key, value) -> data.put(String.valueOf(key), value));
                data.putIfAbsent("result_type", "answer");
                return data;
            }
        }
        return null;
    }

    private static boolean isInternalAgentStreamEventText(String text) {
        return text != null && text.startsWith("AgentStreamEvent{");
    }

    private static void copyUiStreamMetadata(Map<String, Object> payload, Map<String, Object> result) {
        Map<String, Object> metadata = new LinkedHashMap<>();
        Object displayStyle = payload.get("display_style");
        if (displayStyle != null && !String.valueOf(displayStyle).isBlank()) {
            metadata.put("display_style", String.valueOf(displayStyle));
        }
        if (!metadata.isEmpty()) {
            result.put("metadata", metadata);
        }
    }

    private static Map<String, Object> tryNormalizeOutputSchemaMap(Map<String, Object> map) {
        if (!map.containsKey("type") || !map.containsKey("payload")) {
            return null;
        }
        OutputSchema schema = OutputSchema.fromMap(map);
        return outputSchemaToResult(schema);
    }

    @Override
    public void cancel(String taskId) {
        A2aTaskExecutionRegistry.global().cancel(taskId);
    }

    @Override
    public boolean hasPendingDeferredHandoff(String a2aTaskId) {
        return DeferredA2aHandoffSettle.hasPending(a2aTaskId);
    }

    @Override
    public Map<String, Object> awaitDeferredHandoff(
            String a2aTaskId, long timeout, TimeUnit unit) {
        return DeferredA2aHandoffSettle.await(a2aTaskId, timeout, unit);
    }

    @Override
    public void rearmDeferredHandoff(String a2aTaskId) {
        DeferredA2aHandoffSettle.register(a2aTaskId);
    }

    private static Map<String, Object> stringifyKeys(Map<?, ?> map) {
        Map<String, Object> result = new java.util.LinkedHashMap<>();
        for (Map.Entry<?, ?> entry : map.entrySet()) {
            result.put(String.valueOf(entry.getKey()), entry.getValue());
        }
        return result;
    }

    private static Map<String, Object> withDeferredA2aTaskId(Map<String, Object> inputs, String a2aTaskId) {
        Map<String, Object> copy = new LinkedHashMap<>();
        if (inputs != null) {
            copy.putAll(inputs);
        }
        if (a2aTaskId != null && !a2aTaskId.isBlank()) {
            copy.put(InFlightDelegationKeys.METADATA_EVENT_DEFERRED_A2A_TASK_ID, a2aTaskId);
        }
        return copy;
    }

    private static Object resolveSessionParam(A2aRequestContext context, Map<String, Object> inputs) {
        if (context != null && context.getSessionId() != null && !context.getSessionId().isBlank()) {
            return context.getSessionId();
        }
        if (inputs != null) {
            Object conversationId = inputs.get("conversation_id");
            if (conversationId instanceof String s && !s.isBlank()) {
                return s;
            }
            Object sessionId = inputs.get("sessionId");
            if (sessionId instanceof String s && !s.isBlank()) {
                return s;
            }
        }
        return null;
    }
}
