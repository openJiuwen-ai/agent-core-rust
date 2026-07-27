/*
 * agent-core-rust - API compatible with agent-core-java (0.1.12)
 */

package com.openjiuwen.core.runner;

import com.fasterxml.jackson.databind.ObjectMapper;
import com.openjiuwen.core.common.reactive.ReactiveAdapters;
import com.openjiuwen.core.context.ModelContext;
import com.openjiuwen.core.runner.resourcemanager.ResourceMgr;
import com.openjiuwen.core.runner.base.Result;
import com.openjiuwen.core.session.AgentSessionApi;
import com.openjiuwen.core.session.Session;
import com.openjiuwen.core.session.stream.StreamMode;
import com.openjiuwen.core.singleagent.BaseAgent;
import com.openjiuwen.core.singleagent.schema.AgentCard;
import com.openjiuwen.core.runner.spawn.SpawnAgentConfig;
import com.openjiuwen.core.runner.spawn.SpawnConfig;
import com.openjiuwen.core.runner.spawn.SpawnProcesses;
import com.openjiuwen.core.runner.spawn.SpawnedProcessHandle;
import com.openjiuwen.core.workflow.WorkflowChunk;
import com.openjiuwen.jni.JniControllerAgent;
import com.openjiuwen.jni.JniReActAgent;
import com.openjiuwen.jni.JniRunner;

import reactor.core.publisher.Flux;
import reactor.core.publisher.Mono;

import java.util.ArrayList;
import java.util.Collections;
import java.util.Iterator;
import java.util.List;
import java.util.Map;
import java.util.function.Supplier;

/**
 * Runner singleton class that provides access to the global resource manager
 * and runs agents.
 * <p>
 * Signature-mirrored thin-delegator skeleton: {@link #runAgent},
 * {@link #runAgentStreaming} and {@link #release} mirror agent-core-java's
 * static facade so cockpit consumers ({@code RunnerA2aAgentHandler},
 * {@code ReActControllerAgent}) compile unchanged.
 *
 * <p><b>Phase 3d state:</b> {@code start}/{@code stop}/{@code release} (3d-3)
 * and {@code runAgent}/{@code runAgentStreaming} (3d-4) delegate to the Rust
 * agent-execution sink via the {@code JniRunner} native bridge. The agent id is
 * resolved against the Rust agent registries and the agent runs on the tokio
 * runtime; this Java facade only resolves the id + serializes inputs (core
 * rule: Rust implements behavior, Java only delegates).
 */
public final class Runner {

    private static final ResourceMgr RESOURCE_MGR = new ResourceMgr();

    /** Jackson mapper for inputs serialization + result parsing. */
    private static final ObjectMapper MAPPER = new ObjectMapper();

    /** SNAKE_CASE mapper for {@link RunnerConfig} serialization (aligns with Rust serde). */
    private static final ObjectMapper SNAKE_MAPPER = new ObjectMapper()
            .setPropertyNamingStrategy(com.fasterxml.jackson.databind.PropertyNamingStrategies.SNAKE_CASE);

    private Runner() {}

    /**
     * Get the resource manager for tool instances.
     */
    public static ResourceMgr resourceMgr() {
        return RESOURCE_MGR;
    }

    // ========== Lifecycle ==========

    /**
     * Start the runner (initialize global resources).
     * <p>Delegates to the Rust {@code Runner::start} (process-global flag flip,
     * idempotent) via the {@code JniRunner} native bridge. The Rust runtime is
     * the live runtime; this Java facade only delegates (core rule).
     *
     * @return true on success
     */
    public static boolean start() {
        JniRunner.nativeStart();
        return true;
    }

    /**
     * Stop the runner and clean up resources.
     * <p>Delegates to the Rust {@code Runner::stop} (process-global flag flip,
     * idempotent) via the {@code JniRunner} native bridge.
     *
     * @return true on success
     */
    public static boolean stop() {
        JniRunner.nativeStop();
        return true;
    }

    // ========== Agent execution ==========

    /**
     * Execute a single agent with given inputs.
     *
     * @param agent   Agent id (String) or agent instance (JniControllerAgent / JniReActAgent)
     * @param inputs  Input data for the agent (Map / List / JSON string)
     * @param session Session id (String) or session instance (implements {@link Session})
     * @param context Model context (unused by the Rust sink; kept for API parity)
     * @return Agent execution result - a {@code Map<String,Object>} with an
     *         {@code output} key on success
     */
    public static Object runAgent(Object agent, Object inputs, Object session, ModelContext context) {
        return runAgent(agent, inputs, session, context, null);
    }

    /**
     * Execute a single agent with given inputs and environment overrides.
     */
    public static Object runAgent(Object agent, Object inputs, Object session, ModelContext context,
                                  Map<String, Object> envs) {
        BaseAgent javaAgent = resolveJavaAgent(agent);
        if (javaAgent != null) {
            return invokeJavaAgent(javaAgent, inputs, session);
        }
        String agentId = resolveAgentId(agent);
        String inputsJson = toJson(inputs);
        String sessionId = resolveSessionId(session);
        String resultJson = JniRunner.nativeRunAgent(agentId, inputsJson, sessionId);
        return parseResultMap(resultJson, "runAgent");
    }

    /**
     * Execute a single agent with streaming output support.
     *
     * @param agent       Agent id (String) or agent instance
     * @param inputs      Input data for the agent
     * @param session     Session id or session instance
     * @param context     Model context (unused by the Rust sink)
     * @param streamModes Types of streaming data to output (unused by the Rust sink)
     * @return Iterator of streaming chunks (each a {@code Map<String,Object>})
     */
    @SuppressWarnings("unchecked")
    public static Iterator<Object> runAgentStreaming(Object agent, Object inputs, Object session,
                                                      ModelContext context, List<StreamMode> streamModes) {
        return runAgentStreaming(agent, inputs, session, context, streamModes, null);
    }

    /**
     * Execute a single agent with streaming output support and environment overrides.
     */
    public static Iterator<Object> runAgentStreaming(Object agent, Object inputs, Object session,
                                                      ModelContext context, List<StreamMode> streamModes,
                                                      Map<String, Object> envs) {
        BaseAgent javaAgent = resolveJavaAgent(agent);
        if (javaAgent != null) {
            return streamJavaAgent(javaAgent, inputs, session, streamModes);
        }
        String agentId = resolveAgentId(agent);
        String inputsJson = toJson(inputs);
        String sessionId = resolveSessionId(session);
        String resultJson = JniRunner.nativeRunAgentStreaming(agentId, inputsJson, sessionId);
        return parseResultIterator(resultJson);
    }

    // ========== Spawn (subprocess isolation) ==========

    /** Default session id when neither inputs nor an explicit session carry one. */
    private static final String DEFAULT_AGENT_SESSION_ID = "default_session";

    /** Inputs-map key carrying the conversation / session id. */
    private static final String AGENT_CONVERSATION_ID = "conversation_id";

    /**
     * Spawn an agent in an isolated child process.
     * <p>Mirrors agent-core-java's {@code Runner.spawnAgent} (-> {@code RunnerImpl.spawnAgent}):
     * normalizes the inputs, resolves the session id (from the inputs'
     * {@code conversation_id}, else the {@code session} arg, else a default),
     * stamps it on the agent config, then delegates to
     * {@link SpawnProcesses#spawnProcess} - which routes to the Rust
     * {@code SpawnProcesses::spawn_process} via {@code JniSpawnHandle}. When a
     * non-null {@code spawnConfig} is supplied the health-check loop is started
     * on the returned handle (mirrors the java parity class).
     *
     * @param agentConfig the agent spawn config (required)
     * @param inputs      input data (a {@code Map} is passed through; any other
     *                    object is wrapped as {@code {"data": inputs}})
     * @param session     optional session id (String) or session object
     * @param spawnConfig optional spawn config (timeouts); null for defaults
     * @return a {@link SpawnedProcessHandle} backed by a Rust handle
     */
    public static SpawnedProcessHandle spawnAgent(SpawnAgentConfig agentConfig, Object inputs, Object session,
                                                  SpawnConfig spawnConfig) {
        if (agentConfig == null) {
            throw new IllegalArgumentException("Runner.spawnAgent requires SpawnAgentConfig");
        }
        java.util.Map<String, Object> normalizedInputs = normalizeSpawnInputs(inputs);
        Object sessionId = normalizedInputs.getOrDefault(
                AGENT_CONVERSATION_ID,
                session instanceof String ? String.valueOf(session) : DEFAULT_AGENT_SESSION_ID
        );
        agentConfig.setSessionId(String.valueOf(sessionId));
        SpawnedProcessHandle handle = SpawnProcesses.spawnProcess(
                agentConfig.toPayload(),
                normalizedInputs,
                spawnConfig
        );
        if (spawnConfig != null) {
            handle.startHealthCheck();
        }
        return handle;
    }

    /**
     * Normalize spawn inputs to a {@code Map<String, Object>} (mirrors
     * {@code RunnerImpl.normalizeSpawnInputs}): a {@code Map} is copied
     * string-keyed; any other object is wrapped as {@code {"data": inputs}}.
     */
    private static java.util.Map<String, Object> normalizeSpawnInputs(Object inputs) {
        if (inputs instanceof Map<?, ?> rawInputs) {
            java.util.LinkedHashMap<String, Object> normalized = new java.util.LinkedHashMap<>();
            rawInputs.forEach((key, value) -> normalized.put(String.valueOf(key), value));
            return normalized;
        }
        return Map.of("data", inputs);
    }

    // ========== Reactive agent execution ==========

    /**
     * Reactive version of {@link #runAgent(Object, Object, Object, ModelContext, Map)}.
     * <p>Wraps the (Rust-backed) synchronous {@code runAgent} in a Reactor
     * {@link Mono} via {@link ReactiveAdapters#fromCallable}, subscribing on
     * {@code boundedElastic} so the blocking JNI call does not pin the caller's
     * thread. Mirrors agent-core-java's {@code RunnerImpl.runAgentAsync}, which
     * is likewise a {@code Mono.fromCallable(runAgent)} adapter (core rule: the
     * Rust sink remains the single source of behavior; this facade only lifts
     * the sync call to reactive).
     *
     * @param agent   agent instance or identifier
     * @param inputs  agent inputs
     * @param session session object, nullable
     * @param context model context, nullable
     * @param envs    environment values, nullable
     * @return Mono emitting the agent result
     */
    public static Mono<Object> runAgentAsync(Object agent, Object inputs, Object session,
                                             ModelContext context, Map<String, Object> envs) {
        return ReactiveAdapters.fromCallable(() -> runAgent(agent, inputs, session, context, envs));
    }

    /**
     * Reactive version of {@link #runAgentStreaming(Object, Object, Object, ModelContext, List, Map)}.
     * <p>Lazily creates the (Rust-backed) streaming iterator and lifts it to a
     * Reactor {@link Flux} via {@link ReactiveAdapters#fromCallableIterator},
     * draining on {@code boundedElastic}. Mirrors agent-core-java's
     * {@code RunnerImpl.runAgentStreamingAsync} (a deferred iterator->Flux
     * adapter); the Rust sink remains the single source of behavior.
     *
     * @param agent       agent instance or identifier
     * @param inputs      agent inputs
     * @param session     session object, nullable
     * @param context     model context, nullable
     * @param streamModes stream output modes
     * @param envs        environment values, nullable
     * @return Flux emitting stream chunks
     */
    public static Flux<Object> runAgentStreamingAsync(Object agent, Object inputs, Object session,
                                                      ModelContext context, List<StreamMode> streamModes,
                                                      Map<String, Object> envs) {
        return ReactiveAdapters.fromCallableIterator(
                () -> runAgentStreaming(agent, inputs, session, context, streamModes, envs));
    }

    // ========== Workflow (BLOCKED - engine retained in java per R-2/R-3) =====

    /**
     * Execute a workflow with given inputs.
     * <p><b>BLOCKED:</b> the workflow execution engine (sysop/workflow) is
     * intentionally retained as a java thin-shell per the core-rust-sink
     * proposal (R-2/R-3); the Rust core exposes only a {@code ConfigError}
     * stub ({@code Runner::run_workflow}) as the single source of truth that
     * the capability is not yet sunk. This facade surfaces that as an
     * {@link UnsupportedOperationException} so callers fail fast with a clear
     * reason rather than silently no-op'ing.
     */
    public static Object runWorkflow(Object workflow, Object inputs, Object session, ModelContext context) {
        return runWorkflow(workflow, inputs, session, context, null);
    }

    /**
     * Execute a workflow with given inputs and environment overrides (BLOCKED).
     */
    public static Object runWorkflow(Object workflow, Object inputs, Object session, ModelContext context,
                                     Map<String, Object> envs) {
        throw new UnsupportedOperationException(
                "Runner.runWorkflow: workflow engine retained in java per R-2/R-3 (not sunk to rust core)");
    }

    /**
     * Execute a workflow with streaming output support (BLOCKED).
     */
    public static Iterator<WorkflowChunk> runWorkflowStreaming(Object workflow, Object inputs, Object session,
                                                               ModelContext context, List<StreamMode> streamModes) {
        return runWorkflowStreaming(workflow, inputs, session, context, streamModes, null);
    }

    /**
     * Execute a workflow with streaming output support and environment overrides (BLOCKED).
     */
    public static Iterator<WorkflowChunk> runWorkflowStreaming(Object workflow, Object inputs, Object session,
                                                               ModelContext context, List<StreamMode> streamModes,
                                                               Map<String, Object> envs) {
        throw new UnsupportedOperationException(
                "Runner.runWorkflowStreaming: workflow engine retained in java per R-2/R-3 (not sunk to rust core)");
    }

    /**
     * Build the workflow cache key (mirrors agent-core-java
     * {@code RunnerImpl.generateWorkflowKey}). Delegates to the Rust
     * {@code Runner::generate_workflow_key} via the {@code JniRunner} native
     * bridge so Rust remains the single source ({@code workflowId + "_" + (workflowVersion ?: "")}).
     *
     * @param workflowId      the workflow id
     * @param workflowVersion the workflow version (null/empty -> absent)
     * @return the workflow cache key
     */
    public static String generateWorkflowKey(String workflowId, String workflowVersion) {
        return JniRunner.nativeGenerateWorkflowKey(
                workflowId == null ? "" : workflowId,
                workflowVersion);
    }

    // ========== Agent Group (BLOCKED - agentteams not yet sunk) =============

    /**
     * Execute a group of agents with given inputs (BLOCKED).
     * <p><b>BLOCKED:</b> the agentteams group runtime is not yet sunk to the
     * Rust core; the Rust {@code Runner::run_agent_group} stub returns
     * {@code ConfigError} as the single source of truth. Surfaced here as an
     * {@link UnsupportedOperationException}.
     */
    public static Object runAgentGroup(Object agentGroup, Object inputs, Object session, ModelContext context) {
        return runAgentGroup(agentGroup, inputs, session, context, null);
    }

    /**
     * Execute a group of agents with given inputs and environment overrides (BLOCKED).
     */
    public static Object runAgentGroup(Object agentGroup, Object inputs, Object session, ModelContext context,
                                       Map<String, Object> envs) {
        throw new UnsupportedOperationException(
                "Runner.runAgentGroup: agentteams agent-group runtime not yet sunk to rust core");
    }

    /**
     * Execute a group of agents with streaming output support (BLOCKED).
     */
    public static Iterator<Object> runAgentGroupStreaming(Object agentGroup, Object inputs, Object session,
                                                          ModelContext context, List<StreamMode> streamModes) {
        return runAgentGroupStreaming(agentGroup, inputs, session, context, streamModes, null);
    }

    /**
     * Execute a group of agents with streaming output support and environment overrides (BLOCKED).
     */
    public static Iterator<Object> runAgentGroupStreaming(Object agentGroup, Object inputs, Object session,
                                                          ModelContext context, List<StreamMode> streamModes,
                                                          Map<String, Object> envs) {
        throw new UnsupportedOperationException(
                "Runner.runAgentGroupStreaming: agentteams agent-group runtime not yet sunk to rust core");
    }

    // ========== Release ==========

    /**
     * Release resources associated with a session.
     * <p>Delegates to the Rust {@code Runner::release(sessionId)} (clears the
     * session's checkpointer state on the tokio runtime; idempotent) via the
     * {@code JniRunner} native bridge.
     *
     * @param sessionId ID of the session to clean up
     */
    public static void release(String sessionId) {
        JniRunner.nativeRelease(sessionId == null ? "" : sessionId);
    }

    // ========== Config ==========

    /**
     * Set the global runner configuration.
     * <p>Stores the config Java-side (so {@link #getConfig()} sees it) and
     * delegates to the Rust {@code Runner::set_config} via the
     * {@code JniRunner} native bridge so the Rust runtime receives the
     * checkpointer / kv / vector store SPI maps (consumed by the 3d-5 sinks).
     * The SNAKE_CASE serialization aligns with Rust's serde field names;
     * mismatched fields fall back to Rust defaults.
     *
     * @param config the runner config
     */
    public static void setConfig(RunnerConfig config) {
        RunnerConfig.setRunnerConfig(config);
        try {
            JniRunner.nativeSetConfig(SNAKE_MAPPER.writeValueAsString(config));
        } catch (Exception e) {
            // best-effort: Rust side keeps defaults; Java side still has the config.
            System.err.println("[Runner.setConfig] failed to delegate to Rust: " + e.getMessage());
        }
    }

    /**
     * Get the global runner configuration (the default if none has been set).
     *
     * @return the active runner config
     */
    public static RunnerConfig getConfig() {
        return RunnerConfig.getRunnerConfig();
    }

    // ========== Internal helpers ==========

    /**
     * Resolve the agent id from a {@code String} id or a
     * {@link JniControllerAgent} / {@link JniReActAgent} instance.
     */
    private static String resolveAgentId(Object agent) {
        if (agent == null) {
            throw new IllegalArgumentException("agent must not be null");
        }
        if (agent instanceof String s) {
            return s;
        }
        if (agent instanceof JniControllerAgent c) {
            return c.getAgentId();
        }
        if (agent instanceof JniReActAgent r) {
            return r.getAgentId();
        }
        throw new IllegalArgumentException(
                "Unsupported agent type: " + agent.getClass().getName()
                        + " (expected String, JniControllerAgent or JniReActAgent)");
    }

    /**
     * Resolve a Java {@link BaseAgent} (registered in {@link ResourceMgr}, e.g.
     * the cockpit/demo {@code SystemAgent}) from an agent id or instance, for
     * direct in-Java invocation. Returns {@code null} for Rust-registered agents
     * ({@link JniControllerAgent}/{@link JniReActAgent}) so those route to the
     * Rust sink via {@code nativeRunAgent}.
     * <p>
     * Mirrors the original agent-core-java {@code RunnerImpl}, which invoked any
     * registered Java agent directly via reflection. agent-core-rust's Rust sink
     * only knows the two Rust registries, so Java agents (the cockpit/demo path)
     * must be resolved and invoked in this facade. This also preserves the real
     * Java chunk types ({@code ControllerOutputChunk} et al.) the cockpit
     * consumers expect, instead of the JSON-{@code Map} shape the Rust sink
     * returns.
     */
    private static BaseAgent resolveJavaAgent(Object agent) {
        if (agent instanceof BaseAgent b
                && !(agent instanceof JniControllerAgent)
                && !(agent instanceof JniReActAgent)) {
            return b;
        }
        String id = null;
        if (agent instanceof String s) {
            id = s;
        } else if (agent instanceof JniControllerAgent c) {
            id = c.getAgentId();
        } else if (agent instanceof JniReActAgent r) {
            id = r.getAgentId();
        }
        if (id == null) {
            return null;
        }
        try {
            Object resolved = RESOURCE_MGR.getAgent(id);
            if (resolved instanceof BaseAgent b
                    && !(resolved instanceof JniControllerAgent)
                    && !(resolved instanceof JniReActAgent)) {
                return b;
            }
        } catch (Exception e) {
            // not a Java agent (or construction failed); fall through to the Rust path
        }
        return null;
    }

    /** Invoke a Java agent directly (non-streaming), mirroring {@code RunnerImpl}. */
    private static Object invokeJavaAgent(BaseAgent agent, Object inputs, Object session) {
        return agent.invoke(inputs, resolveJavaSession(session));
    }

    /** Stream a Java agent directly, mirroring {@code RunnerImpl}. */
    private static Iterator<Object> streamJavaAgent(BaseAgent agent, Object inputs, Object session,
                                                    List<StreamMode> streamModes) {
        return agent.stream(inputs, resolveJavaSession(session),
                streamModes == null ? List.of() : streamModes);
    }

    /**
     * Resolve a {@link Session} for direct Java-agent invocation. A session
     * instance is used as-is; a String id yields a minimal core
     * {@link AgentSessionApi} (the cockpit layer normally builds a richer
     * session, but the demo always passes a session instance).
     */
    private static Session resolveJavaSession(Object session) {
        if (session instanceof Session s) {
            return s;
        }
        if (session instanceof String id) {
            return AgentSessionApi.create(id, null, null);
        }
        throw new IllegalArgumentException(
                "Unsupported session for Java agent invocation: " + session);
    }

    /**
     * Resolve the session id from a {@code String} or a session instance that
     * implements {@link Session} (e.g. {@code AgentSessionApi} and subclasses).
     * Returns {@code null} for a null / unrecognized session so the Rust side
     * creates a fresh one.
     */
    private static String resolveSessionId(Object session) {
        if (session == null) {
            return null;
        }
        if (session instanceof String s) {
            return s;
        }
        if (session instanceof Session sess) {
            return sess.getSessionId();
        }
        return null;
    }

    /** Serialize inputs to JSON. Strings are passed through as-is. */
    private static String toJson(Object inputs) {
        if (inputs == null) {
            return "{}";
        }
        if (inputs instanceof String s) {
            return s;
        }
        try {
            return MAPPER.writeValueAsString(inputs);
        } catch (Exception e) {
            throw new RuntimeException("Failed to serialize runAgent inputs: " + e.getMessage(), e);
        }
    }

    /**
     * Parse a {@code nativeRunAgent} result JSON into a {@code Map}. A result
     * carrying an {@code output} key is the success shape; an error object
     * (carrying {@code error} / {@code message} / {@code code} or
     * {@code result_type == "error"}) is raised as a runtime exception.
     */
    @SuppressWarnings("unchecked")
    private static Object parseResultMap(String resultJson, String opName) {
        if (resultJson == null || resultJson.isEmpty()) {
            throw new RuntimeException("Runner." + opName + " returned an empty result");
        }
        Object parsed;
        try {
            parsed = MAPPER.readValue(resultJson, Object.class);
        } catch (RuntimeException e) {
            throw e;
        } catch (Exception e) {
            throw new RuntimeException("Failed to parse Runner." + opName + " result: " + e.getMessage(), e);
        }
        if (!(parsed instanceof Map<?, ?> rawMap)) {
            return parsed;
        }
        Map<String, Object> map = (Map<String, Object>) rawMap;
        if (map.containsKey("output")) {
            return map;
        }
        // Error path - extract a human-readable message.
        Object errMsg = map.get("error");
        if (errMsg == null) {
            errMsg = map.get("message");
        }
        if (errMsg == null && map.containsKey("code")) {
            errMsg = "code=" + map.get("code");
        }
        if (errMsg != null || "error".equals(map.get("result_type"))) {
            throw new RuntimeException("Runner." + opName + " failed: " + errMsg);
        }
        return map;
    }

    /**
     * Parse a {@code nativeRunAgentStreaming} result JSON into a chunk iterator.
     * A JSON array yields one map per chunk; an error object is raised as a
     * runtime exception; anything else yields an empty iterator.
     */
    @SuppressWarnings("unchecked")
    private static Iterator<Object> parseResultIterator(String resultJson) {
        if (resultJson == null || resultJson.isEmpty()) {
            return Collections.<Object>emptyList().iterator();
        }
        Object parsed;
        try {
            parsed = MAPPER.readValue(resultJson, Object.class);
        } catch (Exception e) {
            throw new RuntimeException("Failed to parse Runner.runAgentStreaming result: " + e.getMessage(), e);
        }
        if (parsed instanceof Map<?, ?> rawMap) {
            Map<String, Object> map = (Map<String, Object>) rawMap;
            Object errMsg = map.get("error");
            if (errMsg == null) {
                errMsg = map.get("message");
            }
            if (errMsg == null && map.containsKey("code")) {
                errMsg = "code=" + map.get("code");
            }
            if (errMsg != null || "error".equals(map.get("result_type"))) {
                throw new RuntimeException("Runner.runAgentStreaming failed: " + errMsg);
            }
            return Collections.<Object>emptyList().iterator();
        }
        if (parsed instanceof List<?> list) {
            List<Object> chunks = new ArrayList<>();
            for (Object item : list) {
                if (item != null) {
                    chunks.add(item);
                }
            }
            return chunks.iterator();
        }
        return Collections.<Object>emptyList().iterator();
    }
}
