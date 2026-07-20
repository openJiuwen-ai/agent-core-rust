/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.foundation.tool.mcp.tasks;

import com.openjiuwen.core.foundation.tool.mcp.CockpitMcpClientCapabilities;
import com.openjiuwen.core.foundation.tool.mcp.McpClient;
import com.openjiuwen.core.foundation.tool.mcp.McpServerConfig;
import io.modelcontextprotocol.spec.McpSchema;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;

import java.lang.reflect.InvocationTargetException;
import java.lang.reflect.Method;
import java.util.HashSet;
import java.util.List;
import java.util.Map;
import java.util.Optional;
import java.util.Set;
import java.util.concurrent.TimeUnit;

/**
 * Cockpit capabilities adapter backed by the Rust MCP kernel.
 *
 * <p>Implements {@link CockpitMcpClientCapabilities} by delegating each JSON-RPC
 * send to the underlying {@link McpClient}'s {@code sendCustomRequest} method
 * (added by agent-core-rust — routes through the rmcp peer). Task payload
 * construction and state parsing reuse {@link McpTaskJsonRpc}'s package-private
 * builders, so the wire shape is identical to the Java SDK path
 * ({@link com.openjiuwen.core.foundation.tool.mcp.sdk.CockpitSdkMcpClient}).
 *
 * <p><b>Reflection for {@code sendCustomRequest}.</b> The core {@link McpClient}
 * interface (mirroring agent-core-java) does NOT declare {@code sendCustomRequest};
 * only agent-core-rust's {@code JniMcpClient} adds it as a public method. To keep
 * this class compilable under <em>both</em> cores (agent-core-java has no
 * {@code JniMcpClient} on its classpath), the send is invoked reflectively:
 * {@code client.getClass().getMethod("sendCustomRequest", ...)}. Under
 * agent-core-java the wrapper is never injected (no {@code ResourceMgr.MCP_TOOL_WRAPPER}
 * field — see the boot injection), so this adapter is never instantiated and the
 * reflection never fires.
 *
 * <p><b>Scope.</b> The synchronous tool path ({@link #callTool(String, Map, Map, float)},
 * {@link #createTask}, {@link #getTask}, {@link #submitTaskResult},
 * {@link #fetchFinalResult}) is implemented — enough for cases 3/4/5 (echo /
 * search_poi / slow_task, which are plain synchronous tools).
 * {@link #callToolWithTasks(String, Map, Map, McpTaskInputHandler, float)} (the
 * full INPUT_REQUIRED poll loop, used by ui-agent-mcp real task RPC) is also
 * implemented, ported from {@link McpTaskPoller} onto this adapter's
 * {@code send} leg (Rust kernel) — the wire shape is identical to the SDK path.
 */
public final class RustCapabilitiesMcpClient implements McpClient, CockpitMcpClientCapabilities {

    private static final Logger LOG = LoggerFactory.getLogger(RustCapabilitiesMcpClient.class);

    /** Default no-timeout sentinel mirroring {@link McpServerConfig#NO_TIMEOUT}. */
    private static final float NO_TIMEOUT = -1.0f;

    private static final long DEFAULT_TASK_TTL_MS = McpTaskRpcSteps.DEFAULT_TASK_TTL_MS;

    private final McpClient rust;

    /** Cached {@code sendCustomRequest} method (resolved once per client class). */
    private final Method sendCustomRequestMethod;

    public RustCapabilitiesMcpClient(McpClient rust) {
        this.rust = rust;
        this.sendCustomRequestMethod = resolveSendCustomRequest(rust);
    }

    private static Method resolveSendCustomRequest(McpClient client) {
        if (client == null) {
            throw new IllegalArgumentException("rust McpClient must not be null");
        }
        try {
            // Only agent-core-rust's JniMcpClient declares this public method.
            // Look up the implementation chain in case a wrapper sits in front.
            Class<?> cls = client.getClass();
            while (cls != null) {
                try {
                    Method m = cls.getDeclaredMethod(
                            "sendCustomRequest", String.class, Map.class, float.class);
                    m.setAccessible(true);
                    return m;
                } catch (NoSuchMethodException ignored) {
                    cls = cls.getSuperclass();
                }
            }
            throw new IllegalStateException(
                    "Underlying McpClient " + client.getClass().getName()
                            + " does not expose sendCustomRequest(String, Map, float) — "
                            + "is this running against agent-core-rust?");
        } catch (SecurityException e) {
            throw new IllegalStateException(
                    "Cannot access sendCustomRequest on " + client.getClass().getName(), e);
        }
    }

    // -------------------- McpClient passthrough --------------------

    @Override
    public boolean connect(int retryTimes, float timeout) throws Exception {
        return rust.connect(retryTimes, timeout);
    }

    @Override
    public boolean disconnect(float timeout) throws Exception {
        return rust.disconnect(timeout);
    }

    @Override
    public List<Object> listTools(float timeout) throws Exception {
        return rust.listTools(timeout);
    }

    @Override
    public Object callTool(String toolName, Map<String, Object> arguments, float timeout) throws Exception {
        return rust.callTool(toolName, arguments, timeout);
    }

    @Override
    public Optional<Object> getToolInfo(String toolName, float timeout) throws Exception {
        return rust.getToolInfo(toolName, timeout);
    }

    @Override
    public String getServerPath() {
        return rust.getServerPath();
    }

    // -------------------- CockpitMcpClientCapabilities --------------------

    /**
     * Synchronous tool call with optional request {@code _meta}.
     *
     * <p>Builds the task-augmented {@code tools/call} payload (the capability
     * declaration under {@code _meta} + a {@code task:{ttl}} marker) and sends it
     * via the Rust kernel. Synchronous servers (e.g. demo echo / search_poi)
     * ignore the {@code task} field and return a direct {@code CallToolResult},
     * which {@link McpTaskJsonRpc#isDirectToolResult} detects — the raw response
     * map is returned as-is. If the server instead returns a task state, the
     * {@code finalResult} of the (terminal) state is returned.
     */
    @Override
    @SuppressWarnings("unchecked")
    public Object callTool(String toolName, Map<String, Object> arguments,
                           Map<String, Object> meta, float timeout) throws Exception {
        Map<String, Object> params = McpTaskJsonRpc.buildTaskToolCallParams(
                toolName, arguments, DEFAULT_TASK_TTL_MS, meta);
        Map<String, Object> response = send("tools/call", params, timeout);
        if (McpTaskJsonRpc.isDirectToolResult(response)) {
            return response;
        }
        McpTaskState state = McpTaskJsonRpc.parseTaskState(response);
        return state.finalResult();
    }

    @Override
    public Object callToolWithTasks(String toolName, Map<String, Object> arguments,
                                    Map<String, Object> meta,
                                    McpTaskInputHandler inputHandler, float timeout) throws Exception {
        long deadlineNanos = timeout > 0
                ? System.nanoTime() + TimeUnit.SECONDS.toNanos((long) timeout)
                : Long.MAX_VALUE;

        McpTaskState task = createTask(toolName, arguments, meta, timeout);
        LOG.info("[MCP-TASK] created taskId={}, status={}", task.taskId(), task.status());

        McpTaskInputContext.bind(inputHandler);
        // inputRequest keys already fulfilled via tasks/update; tracked across polls so
        // the same elicitation is not surfaced twice (spec: deduplicate inputRequests).
        Set<String> fulfilledKeys = new HashSet<>();
        try {
            while (!task.status().isTerminal()) {
                assertNotTimedOut(deadlineNanos, task.taskId());

                if (task.status() == McpTaskStatus.INPUT_REQUIRED) {
                    task = handleInputRequired(task, inputHandler, fulfilledKeys, deadlineNanos);
                    continue;
                }

                sleep(task.pollIntervalMs());
                task = getTask(task.taskId());
                LOG.debug("[MCP-TASK] taskId={} status={}", task.taskId(), task.status());
            }

            return fetchFinalResult(task);
        } finally {
            McpTaskInputContext.clear();
        }
    }

    @Override
    public McpTaskState createTask(String toolName, Map<String, Object> arguments,
                                   Map<String, Object> meta, float timeout) throws Exception {
        Map<String, Object> params = McpTaskJsonRpc.buildTaskToolCallParams(
                toolName, arguments, DEFAULT_TASK_TTL_MS, meta);
        Map<String, Object> response = send("tools/call", params, timeout);
        if (McpTaskJsonRpc.isDirectToolResult(response)) {
            return directAsCompletedState(response);
        }
        return McpTaskJsonRpc.parseTaskState(response);
    }

    @Override
    public McpTaskState getTask(String taskId) throws Exception {
        Map<String, Object> response = send("tasks/get",
                McpTaskJsonRpc.buildGetTaskParams(taskId), NO_TIMEOUT);
        return McpTaskJsonRpc.parseTaskState(response);
    }

    @Override
    public McpTaskState submitTaskResult(String taskId, Map<String, Object> responsePayload) throws Exception {
        // tasks/update returns an empty ack — re-query getTask for the latest state.
        send("tasks/update",
                McpTaskJsonRpc.buildTaskUpdateParams(taskId, responsePayload), NO_TIMEOUT);
        return getTask(taskId);
    }

    @Override
    public McpSchema.CallToolResult fetchFinalResult(String taskId) throws Exception {
        Map<String, Object> response = send("tasks/result",
                McpTaskJsonRpc.buildTaskResultParams(taskId), NO_TIMEOUT);
        return McpTaskJsonRpc.toCallToolResult(response);
    }

    // -------------------- callToolWithTasks poll loop --------------------
    // Mirrors McpTaskPoller (McpSyncClient path); each McpSdkRpcSupport.sendRequest
    // is replaced by this adapter's send() (Rust kernel via sendCustomRequest).

    /**
     * Handles {@code input_required}: surfaces the first outstanding elicitation to
     * the user via the input handler, then submits the response through
     * {@code tasks/update} (via {@link #submitTaskResult}). Falls back to the legacy
     * {@code tasks/result} path when no spec-compliant {@code inputRequests} is
     * present.
     */
    private McpTaskState handleInputRequired(
            McpTaskState task,
            McpTaskInputHandler inputHandler,
            Set<String> fulfilledKeys,
            long deadlineNanos) throws Exception {
        assertNotTimedOut(deadlineNanos, task.taskId());

        McpTaskJsonRpc.InputRequestEntry elicitation =
                McpTaskJsonRpc.firstElicitationRequest(task.inputRequests());
        if (elicitation == null) {
            LOG.info("[MCP-TASK] taskId={} input_required without elicitation, "
                    + "falling back to tasks/result", task.taskId());
            return awaitTaskInteraction(task.taskId(), deadlineNanos);
        }
        if (!fulfilledKeys.add(elicitation.key())) {
            // Already responded to this key in a prior poll; server re-sent the same
            // snapshot. Skip re-prompting and just re-poll.
            LOG.debug("[MCP-TASK] taskId={} inputRequest key={} already fulfilled, re-polling",
                    task.taskId(), elicitation.key());
            sleep(task.pollIntervalMs());
            return getTask(task.taskId());
        }

        McpSchema.ElicitRequest elicitRequest = buildElicitRequest(elicitation, task);
        McpSchema.ElicitResult elicitResult =
                invokeInputHandler(inputHandler, elicitRequest, task.taskId());

        Map<String, Object> inputResponses = Map.of(elicitation.key(),
                McpTaskJsonRpc.elicitResultToInputResponse(elicitResult));
        McpTaskState updated = submitTaskResult(task.taskId(), inputResponses);
        LOG.info("[MCP-TASK] taskId={} submitted tasks/update for key={}, action={}",
                task.taskId(), elicitation.key(),
                elicitResult != null && elicitResult.action() != null ? elicitResult.action() : "null");
        return updated;
    }

    /**
     * Legacy fallback: opens {@code tasks/result} for servers that complete the
     * interaction server-side, then re-queries {@code tasks/get} for the new state.
     */
    private McpTaskState awaitTaskInteraction(String taskId, long deadlineNanos) throws Exception {
        assertNotTimedOut(deadlineNanos, taskId);
        send("tasks/result", McpTaskJsonRpc.buildTaskResultParams(taskId), NO_TIMEOUT);
        return getTask(taskId);
    }

    /**
     * Reads the terminal {@link McpSchema.CallToolResult}. Spec-compliant servers
     * inline the result in the last {@code tasks/get} state, so the inlined
     * {@code finalResult} is preferred; only older servers with no inlined result
     * fall back to a {@code tasks/result} round-trip.
     */
    private McpSchema.CallToolResult fetchFinalResult(McpTaskState task) throws Exception {
        if (task.status() == McpTaskStatus.FAILED || task.status() == McpTaskStatus.CANCELLED) {
            String message = task.statusMessage() != null && !task.statusMessage().isBlank()
                    ? task.statusMessage()
                    : "MCP task " + task.status().value();
            return McpSchema.CallToolResult.builder()
                    .isError(true)
                    .addTextContent(message)
                    .build();
        }
        Object finalResult = task.finalResult();
        if (finalResult instanceof Map<?, ?> resultMap && !resultMap.isEmpty()) {
            return McpTaskJsonRpc.toCallToolResult(McpSdkRpcSupport.toPlainMap(resultMap));
        }
        if (finalResult != null) {
            return McpSchema.CallToolResult.builder()
                    .isError(false)
                    .addTextContent(String.valueOf(finalResult))
                    .build();
        }
        // No inlined result (older server); fall back to tasks/result.
        return fetchFinalResult(task.taskId());
    }

    private McpSchema.ElicitRequest buildElicitRequest(
            McpTaskJsonRpc.InputRequestEntry elicitation, McpTaskState task) {
        Map<String, Object> params = elicitation.params();
        String message = params.get("message") instanceof String msg && !msg.isBlank()
                ? msg
                : "MCP task " + task.taskId() + " requires input";
        Object schemaRaw = params.get("requestedSchema");
        Map<String, Object> requestedSchema = schemaRaw instanceof Map<?, ?> schemaMap
                ? McpSdkRpcSupport.toPlainMap(schemaMap)
                : Map.of();
        return McpElicitSupport.formRequest(message, requestedSchema);
    }

    private McpSchema.ElicitResult invokeInputHandler(
            McpTaskInputHandler inputHandler,
            McpSchema.ElicitRequest elicitRequest,
            String taskId) {
        if (inputHandler == null) {
            LOG.warn("[MCP-TASK] taskId={} input_required but no input handler bound; declining", taskId);
            return McpElicitSupport.decline();
        }
        try {
            return inputHandler.handle(elicitRequest);
        } catch (Exception error) {
            LOG.warn("[MCP-TASK] taskId={} input handler failed: {}", taskId, error.getMessage());
            return McpElicitSupport.decline();
        }
    }

    private static void sleep(long pollIntervalMs) throws InterruptedException {
        Thread.sleep(Math.max(pollIntervalMs, 200L));
    }

    private static void assertNotTimedOut(long deadlineNanos, String taskId) {
        if (System.nanoTime() > deadlineNanos) {
            throw new IllegalStateException("Timed out waiting for MCP task " + taskId);
        }
    }

    // -------------------- send leg (Rust kernel via reflection) --------------------

    /**
     * Send an arbitrary MCP JSON-RPC method+params and return the raw response
     * as a plain Map. Delegates to the underlying client's
     * {@code sendCustomRequest} (agent-core-rust JniMcpClient → rmcp peer).
     */
    private Map<String, Object> send(String method, Map<String, Object> params, float timeout)
            throws Exception {
        Object result;
        try {
            result = sendCustomRequestMethod.invoke(rust, method, params, timeout);
        } catch (InvocationTargetException e) {
            Throwable cause = e.getCause();
            if (cause instanceof Exception ex) {
                throw ex;
            }
            throw e;
        }
        if (result == null) {
            return Map.of();
        }
        if (result instanceof Map<?, ?> map) {
            return McpSdkRpcSupport.toPlainMap(map);
        }
        return McpSdkRpcSupport.toPlainMap(result);
    }

    /** Build a terminal COMPLETED state inlining a direct CallToolResult. */
    private static McpTaskState directAsCompletedState(Map<String, Object> response) {
        return new McpTaskState(
                "direct-" + System.identityHashCode(response),
                McpTaskStatus.COMPLETED,
                null,
                0L,
                null,
                Map.of(),
                response);
    }
}
