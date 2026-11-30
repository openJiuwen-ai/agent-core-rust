package com.openjiuwen.jni;

import com.fasterxml.jackson.databind.ObjectMapper;
import com.openjiuwen.core.controller.ControllerConfig;
import com.openjiuwen.core.controller.modules.TaskFilter;
import com.openjiuwen.core.controller.modules.TaskManagerState;
import com.openjiuwen.core.controller.schema.Task;
import com.openjiuwen.core.controller.schema.TaskStatus;
import com.openjiuwen.core.foundation.llm.schema.ToolCall;

import java.util.ArrayList;
import java.util.List;
import java.util.Map;
import com.fasterxml.jackson.core.JsonProcessingException;

/**
 * JNI bridge for Rust {@code AsyncTaskManager} (the controller task store).
 *
 * <p>The actual task-management behavior (add/get/update/pop/remove, priority index,
 * parent-child hierarchy, deep-copy snapshots) lives in Rust at
 * {@code controller/modules/task_manager.rs}. The Java side is a thin delegation
 * shell: it serializes {@link Task} / {@link TaskManagerState} to JSON, calls the
 * native method with a registry handle, and deserializes the result. No behavioral
 * logic lives in Java (core rule: Rust implements behavior, Java is a thin
 * delegation glue layer).
 *
 * <p>Registry-id model: {@link #nativeCreate(String)} returns a process-unique
 * String id (the Rust side keeps an {@code Arc<AsyncTaskManager>} in a global
 * registry). All subsequent calls take that id. {@link #nativeDispose(String)}
 * drops the entry.
 *
 * <p>The native methods are registered by Rust {@code JNI_OnLoad}. Until wired
 * (step 3c Rust follow-up), calls raise {@link UnsatisfiedLinkError}.
 *
 * <p>Only the production-exercised subset is bridged:
 * {@code addTask}, {@code getTask}, {@code updateTaskStatus} (2+3-arg),
 * {@code getState}, {@code loadState}. The unused {@code popTask}/{@code updateTask}/
 * {@code removeTask}/{@code getChildTask}/{@code setPriority}/{@code clearState}/
 * {@code getConfig}/{@code setConfig} are not bridged (Rust has them or they're unused).
 */
public final class JniTaskManager {

    // SNAKE_CASE so Java camelCase fields (sessionId, taskId, priorityIndex, ...)
    // align with Rust's snake_case serde fields across the JSON boundary.
    private static final ObjectMapper MAPPER = new ObjectMapper()
            .setPropertyNamingStrategy(
                    com.fasterxml.jackson.databind.PropertyNamingStrategies.SNAKE_CASE);

    static {
        NativeLibLoader.load();
    }

    private JniTaskManager() {
    }

    /** Create a Rust {@code AsyncTaskManager} from a {@link ControllerConfig} JSON. */
    public static native String nativeCreate(String configJson);

    public static native void nativeDispose(String handle);

    public static native void nativeAddTask(String handle, String taskJson);

    public static native String nativeGetTask(String handle, String filterJson);

    public static native void nativeRemoveTask(String handle, String filterJson);

    public static native void nativeUpdateTaskStatus(String handle, String taskId, String newStatus);

    public static native void nativeUpdateTaskStatusWithErr(String handle, String taskId, String newStatus, String errorMessage);

    public static native String nativeGetState(String handle);

    public static native void nativeLoadState(String handle, String stateJson);

    // --- Java-friendly wrappers ---

    public static String create(ControllerConfig config) {
        try {
            return nativeCreate(MAPPER.writeValueAsString(config));
        } catch (JsonProcessingException e) {
            throw com.openjiuwen.core.common.exception.ErrorHelper.buildError(com.openjiuwen.core.common.exception.StatusCode.COMMON_JSON_EXECUTION_PROCESS_ERROR,
                    "JniTaskManager.create serialize config failed: " + e.getMessage(), null, e, java.util.Map.of());
        }
    }

    public static void addTask(String handle, Task task) {
        try {
            nativeAddTask(handle, MAPPER.writeValueAsString(task));
        } catch (JsonProcessingException e) {
            throw com.openjiuwen.core.common.exception.ErrorHelper.buildError(com.openjiuwen.core.common.exception.StatusCode.COMMON_JSON_EXECUTION_PROCESS_ERROR,
                    "JniTaskManager.addTask serialize task failed: " + e.getMessage(), null, e, java.util.Map.of());
        }
    }

    public static List<Task> getTask(String handle, TaskFilter filter) {
        try {
            String filterJson = MAPPER.writeValueAsString(filter);
            String json = nativeGetTask(handle, filterJson);
            List<Task> tasks = MAPPER.readValue(json,
                    MAPPER.getTypeFactory().constructCollectionType(List.class, Task.class));
            restoreTypedInputs(tasks);
            return tasks;
        } catch (JsonProcessingException e) {
            throw com.openjiuwen.core.common.exception.ErrorHelper.buildError(com.openjiuwen.core.common.exception.StatusCode.ERROR,
                    "JniTaskManager.getTask failed: " + e.getMessage(), null, e, java.util.Map.of());
        }
    }

    /**
     * Cross-boundary type restoration for {@code task.inputs}.
     * <p>
     * A matcher ToolCall round-trips through Rust ({@code Vec<DataFrame>} stores it
     * as {@code DataFrame::Json}, and {@code denormalize_task_inputs} unwraps it back
     * to its raw JSON) and is deserialised here as a generic {@code Map}
     * ({@code {type:"function", name, arguments}}), losing the {@link ToolCall} type.
     * Consumers that branch on {@code instanceof ToolCall} (e.g. the demo
     * {@code CarControlTaskExecutor}) then fall through to the Map branch and read
     * the wrapper fields instead of {@code arguments}. Restoring the ToolCall
     * instance here keeps the JNI boundary transparent so Java callers see the same
     * typed objects they stored (as under agent-core-java's in-JVM identity).
     * Non-ToolCall elements (params Maps, etc.) are left untouched.
     */
    private static void restoreTypedInputs(List<Task> tasks) {
        if (tasks == null) {
            return;
        }
        for (Task task : tasks) {
            List<Object> inputs = task.getInputs();
            if (inputs == null || inputs.isEmpty()) {
                continue;
            }
            List<Object> restored = new ArrayList<>(inputs.size());
            for (Object elem : inputs) {
                restored.add(restoreTypedInput(elem));
            }
            task.setInputs(restored);
        }
    }

    private static Object restoreTypedInput(Object elem) {
        if (elem instanceof ToolCall) {
            return elem;
        }
        if (elem instanceof Map<?, ?> map) {
            // Restore ToolCall fidelity (case 2 fix, 4b37f03): a ToolCall that
            // round-trips through Rust loses its type and comes back as a
            // {type:"function", name, arguments} Map.
            if ("function".equals(map.get("type"))
                    && map.get("name") != null
                    && map.get("arguments") != null) {
                try {
                    return MAPPER.convertValue(map, ToolCall.class);
                } catch (IllegalArgumentException ignored) {
                    // leave as Map if conversion fails
                }
            }
        }
        return elem;
    }

    public static void removeTask(String handle, TaskFilter filter) {
        try {
            String filterJson = filter != null ? MAPPER.writeValueAsString(filter) : "{}";
            nativeRemoveTask(handle, filterJson);
        } catch (JsonProcessingException e) {
            throw com.openjiuwen.core.common.exception.ErrorHelper.buildError(com.openjiuwen.core.common.exception.StatusCode.COMMON_JSON_EXECUTION_PROCESS_ERROR,
                    "JniTaskManager.removeTask serialize filter failed: " + e.getMessage(), null, e, java.util.Map.of());
        }
    }

    public static void updateTaskStatus(String handle, String taskId, TaskStatus newStatus) {
        nativeUpdateTaskStatus(handle, taskId, newStatus.name());
    }

    public static void updateTaskStatus(String handle, String taskId, TaskStatus newStatus, String errorMessage) {
        nativeUpdateTaskStatusWithErr(handle, taskId, newStatus.name(), errorMessage);
    }

    public static TaskManagerState getState(String handle) {
        String json = nativeGetState(handle);
        try {
            return MAPPER.readValue(json, TaskManagerState.class);
        } catch (JsonProcessingException e) {
            throw com.openjiuwen.core.common.exception.ErrorHelper.buildError(com.openjiuwen.core.common.exception.StatusCode.COMMON_JSON_EXECUTION_PROCESS_ERROR,
                    "JniTaskManager.getState deserialize failed: " + e.getMessage(), null, e, java.util.Map.of());
        }
    }

    public static void loadState(String handle, TaskManagerState state) {
        try {
            nativeLoadState(handle, MAPPER.writeValueAsString(state));
        } catch (JsonProcessingException e) {
            throw com.openjiuwen.core.common.exception.ErrorHelper.buildError(com.openjiuwen.core.common.exception.StatusCode.COMMON_JSON_EXECUTION_PROCESS_ERROR,
                    "JniTaskManager.loadState serialize failed: " + e.getMessage(), null, e, java.util.Map.of());
        }
    }
}
