/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent.matcher;

import com.google.gson.Gson;
import com.google.gson.GsonBuilder;
import com.openjiuwen.core.controller.ControllerConfig;
import com.openjiuwen.core.controller.modules.TaskExecutor;
import com.openjiuwen.core.controller.modules.TaskExecutorDependencies;
import com.openjiuwen.core.controller.modules.TaskManager;
import com.openjiuwen.core.controller.schema.ControllerOutputChunk;
import com.openjiuwen.core.controller.schema.ControllerOutputPayload;
import com.openjiuwen.core.controller.schema.DataFrame;
import com.openjiuwen.core.controller.schema.Task;
import com.openjiuwen.core.context.ContextEngine;
import com.openjiuwen.core.foundation.llm.schema.ToolCall;
import com.openjiuwen.core.session.AgentSessionApi;
import com.openjiuwen.jni.JniDuplexTaskExecutor;

import java.util.ArrayList;
import java.util.Iterator;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.function.Function;

/**
 * Wraps a Java {@link TaskExecutor} factory as {@link JniDuplexTaskExecutor}.
 * <p>
 * Rust passes a task snapshot JSON so the factory can build an executor against
 * a one-shot {@link TaskManager} seeded with that task (CarControl and peers
 * look up the task by id).
 */
public final class JniDuplexTaskExecutorAdapter implements JniDuplexTaskExecutor {

    private static final Gson GSON = new GsonBuilder().disableHtmlEscaping().create();

    private final Function<TaskExecutorDependencies, TaskExecutor> factory;
    private final ControllerConfig config;
    private final Object abilityManager;
    private final ContextEngine contextEngine;

    public JniDuplexTaskExecutorAdapter(
            Function<TaskExecutorDependencies, TaskExecutor> factory,
            ControllerConfig config,
            Object abilityManager,
            ContextEngine contextEngine) {
        this.factory = factory;
        this.config = config;
        this.abilityManager = abilityManager;
        this.contextEngine = contextEngine;
    }

    @Override
    public String executeAbility(String taskId, String sessionId, String taskJson) {
        TaskManager taskManager = new TaskManager(config != null ? config : new ControllerConfig());
        if (taskJson != null && !taskJson.isBlank()) {
            Task task = hydrateTask(taskJson, taskId, sessionId);
            if (task != null) {
                taskManager.addTask(task);
            }
        }
        TaskExecutorDependencies deps = new TaskExecutorDependencies(
                config != null ? config : new ControllerConfig(),
                abilityManager,
                contextEngine,
                taskManager,
                null);
        TaskExecutor executor = factory.apply(deps);
        AgentSessionApi session = sessionId != null
                ? new AgentSessionApi(sessionId)
                : new AgentSessionApi();
        Iterator<ControllerOutputChunk> it = executor.executeAbility(taskId, session);
        List<Map<String, Object>> wireChunks = new ArrayList<>();
        if (it != null) {
            while (it.hasNext()) {
                wireChunks.add(toWireChunk(it.next()));
            }
        }
        // Must match rust serde for ControllerOutputChunk / DataFrame
        // ({index, type, payload:{type,data:[{type,...}]}, last_chunk}).
        // Raw Gson on Java beans omits DataFrame type tags and uses lastChunk.
        return GSON.toJson(wireChunks);
    }

    private static Map<String, Object> toWireChunk(ControllerOutputChunk chunk) {
        Map<String, Object> wire = new LinkedHashMap<>();
        wire.put("index", chunk.getIndex());
        String type = chunk.getType();
        wire.put("type", type != null && !type.isBlank()
                ? type
                : ControllerOutputChunk.CONTROLLER_OUTPUT_TYPE);
        wire.put("controller_payload", toWirePayload(chunk.getControllerPayload()));
        wire.put("last_chunk", chunk.isLastChunk());
        return wire;
    }

    private static Map<String, Object> toWirePayload(ControllerOutputPayload payload) {
        Map<String, Object> wire = new LinkedHashMap<>();
        if (payload == null) {
            wire.put("type", ControllerOutputPayload.TASK_PROCESSING);
            wire.put("data", List.of());
            return wire;
        }
        wire.put("type", payload.getType() != null ? payload.getType() : "");
        List<Map<String, Object>> data = new ArrayList<>();
        if (payload.getData() != null) {
            for (DataFrame frame : payload.getData()) {
                // toWireDataFrame 只返回转换结果或抛异常，不会返回 null。
                data.add(toWireDataFrame(frame));
            }
        }
        wire.put("data", data);
        if (payload.getMetadata() != null) {
            wire.put("metadata", payload.getMetadata());
        }
        return wire;
    }

    private static Map<String, Object> toWireDataFrame(DataFrame frame) {
        if (frame == null) {
            return new LinkedHashMap<>();
        }
        Map<String, Object> wire = new LinkedHashMap<>();
        wire.put("type", frame.getType());
        putFramePayload(wire, frame);
        return wire;
    }

    /**
     * 按帧的具体类型把载荷字段写入 wire 结构。
     *
     * @param wire  已完成 type 字段填充的 wire 结构，原地写入
     * @param frame 非 null 的帧对象
     */
    private static void putFramePayload(Map<String, Object> wire, DataFrame frame) {
        if (frame instanceof DataFrame.TextDataFrame text) {
            wire.put("text", text.text() != null ? text.text() : "");
            return;
        }
        if (frame instanceof DataFrame.JsonDataFrame json) {
            wire.put("data", json.data() != null ? json.data() : Map.of());
            return;
        }
        if (frame instanceof DataFrame.FileDataFrame file) {
            putFileFramePayload(wire, file);
        }
    }

    /**
     * 写入文件帧的名称、MIME 类型以及可选的内容与 URI。
     *
     * @param wire 待填充的 wire 结构，原地写入
     * @param file 非 null 的文件帧
     */
    private static void putFileFramePayload(Map<String, Object> wire, DataFrame.FileDataFrame file) {
        wire.put("name", file.name() != null ? file.name() : "");
        wire.put("mime_type", file.mimeType() != null ? file.mimeType() : "");
        if (file.bytes() != null) {
            wire.put("bytes", file.bytes());
        }
        if (file.uri() != null) {
            wire.put("uri", file.uri());
        }
    }

    @SuppressWarnings("unchecked")
    private static Task hydrateTask(String taskJson, String taskId, String sessionId) {
        Map<String, Object> raw = GSON.fromJson(taskJson, Map.class);
        if (raw == null) {
            throw new IllegalStateException("hydrateTask() returned no value");
        }
        // Rust TaskStatus is kebab-case ("submitted"); Java enum valueOf wants SUBMITTED.
        // Drop status before fromMap and leave the Java default.
        Map<String, Object> copy = new java.util.LinkedHashMap<>(raw);
        copy.remove("status");
        Task task = Task.fromMap(copy);
        if (task.getTaskId() == null || task.getTaskId().isBlank()) {
            task.setTaskId(taskId);
        }
        if (task.getSessionId() == null || task.getSessionId().isBlank()) {
            task.setSessionId(sessionId);
        }
        if (task.getTaskType() == null || task.getTaskType().isBlank()) {
            Object tt = raw.get("task_type");
            if (tt != null) {
                task.setTaskType(String.valueOf(tt));
            }
        }
        Object inputsRaw = raw.get("inputs");
        if (inputsRaw instanceof List<?> list) {
            List<Object> inputs = new ArrayList<>();
            for (Object frame : list) {
                Object hydrated = hydrateInputFrame(frame);
                if (hydrated != null) {
                    inputs.add(hydrated);
                }
            }
            task.setInputs(inputs);
        }
        return task;
    }

    @SuppressWarnings("unchecked")
    private static Object hydrateInputFrame(Object frame) {
        if (!(frame instanceof Map<?, ?> frameMap)) {
            return frame;
        }
        Map<String, Object> map = (Map<String, Object>) frameMap;
        Object type = map.get("type");
        if (!"json".equalsIgnoreCase(String.valueOf(type)) || !(map.get("data") instanceof Map<?, ?> data)) {
            return map;
        }
        return toToolCallOrData((Map<String, Object>) data);
    }

    /**
     * 把 json 帧的 data 转换成 ToolCall；不含 name/arguments 时原样返回 data。
     *
     * @param dataMap 帧内 data 字段对应的 Map
     * @return 组装好的 ToolCall，或原始 data Map
     */
    private static Object toToolCallOrData(Map<String, Object> dataMap) {
        if (!dataMap.containsKey("name") && !dataMap.containsKey("arguments")) {
            return dataMap;
        }
        ToolCall call = new ToolCall();
        Object id = dataMap.get("id");
        if (id != null) {
            call.setId(String.valueOf(id));
        }
        Object name = dataMap.get("name");
        if (name != null) {
            call.setName(String.valueOf(name));
        }
        Object args = dataMap.get("arguments");
        if (args instanceof String s) {
            call.setArguments(s);
        } else if (args != null) {
            call.setArguments(GSON.toJson(args));
        }
        return call;
    }

    @Override
    public String canPause(String taskId, String sessionId) {
        return "{\"can\":false,\"reason\":\"pause not supported\"}";
    }

    @Override
    public boolean pause(String taskId, String sessionId) {
        return false;
    }

    @Override
    public String canCancel(String taskId, String sessionId) {
        return "{\"can\":false,\"reason\":\"cancel not supported\"}";
    }

    @Override
    public boolean cancel(String taskId, String sessionId) {
        return false;
    }
}
