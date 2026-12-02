/*
 * agent-core-rust - API compatible with agent-core-java (0.1.12)
 */

package com.openjiuwen.core.runner;

import com.fasterxml.jackson.databind.ObjectMapper;
import com.openjiuwen.core.common.exception.ErrorHelper;
import com.openjiuwen.core.common.exception.ExceptionBoundary;
import com.openjiuwen.core.common.exception.StatusCode;
import com.openjiuwen.core.common.reactive.ReactiveAdapters;
import com.openjiuwen.core.context.ModelContext;
import com.openjiuwen.core.runner.resourcemanager.ResourceMgr;
import com.openjiuwen.core.session.AgentSessionApi;
import com.openjiuwen.core.session.BaseSession;
import com.openjiuwen.core.session.Session;
import com.openjiuwen.core.session.WorkflowSessionApi;
import com.openjiuwen.core.session.stream.StreamMode;
import com.openjiuwen.core.singleagent.BaseAgent;
import com.openjiuwen.core.workflow.Workflow;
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
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;
import com.fasterxml.jackson.core.JsonProcessingException;
/**
 * Runner singleton class that provides access to the global resource manager
 * and runs agents.
 * <p>
 * Signature-mirrored thin-delegator skeleton: {@link #runAgent},
 * {@link #runAgentStreaming} and {@link #release} mirror agent-core-java's
 * static facade so cockpit consumers ({@code RunnerA2aAgentHandler},
 * {@code DuplexReActAgent}) compile unchanged.
 *
 * <p><b>Phase 3d state:</b> {@code start}/{@code stop}/{@code release} (3d-3)
 * and {@code runAgent}/{@code runAgentStreaming} (3d-4) delegate to the Rust
 * agent-execution sink via the {@code JniRunner} native bridge. The agent id is
 * resolved against the Rust agent registries and the agent runs on the tokio
 * runtime; this Java facade only resolves the id + serializes inputs (core
 * rule: Rust implements behavior, Java only delegates).
 */
public final class Runner {
    private static final Logger LOG = LoggerFactory.getLogger(Runner.class);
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
        // Phase-3: A2A remote-agent proxies (the demo RemoteAgentRegistry
        // registers StreamingRemoteAgent instances into resourceMgr) invoke
        // directly through their JNI-backed A2A client — they are neither
        // Java BaseAgents nor Rust-registry agents, so the dispatch below
        // would reject them with "Unsupported agent type". Mirrors the
        // agent-core-java RunnerImpl's remote-agent arm.
        // ANDROID_PROFILE_BEGIN:a2a_remote
        if (agent instanceof com.openjiuwen.core.runner.drunner.remoteclient.A2aCapableRemoteAgent remote) {
            return invokeA2aRemoteAgent(remote, inputs);
        }
        // ANDROID_PROFILE_END
        String agentId = resolveAgentId(agent);
        String inputsJson = toJson(inputs);
        String sessionId = resolveSessionId(session);
        String resultJson = JniRunner.nativeRunAgent(agentId, inputsJson, sessionId);
        return parseResultMap(resultJson, "runAgent");
    }

    // 远程代理桥接为可选能力，基础 Runner 不引用远程代理类型。
    // ANDROID_PROFILE_BEGIN:a2a_remote
    /**
     * Invoke an A2A remote-agent proxy with map inputs (a non-map payload is
     * wrapped as {@code {"query": inputs}}). Errors surface as RuntimeException
     * so the caller (e.g. the agent-ability tool wrapper) converts them into
     * tool error results.
     */
    @SuppressWarnings("unchecked")
    private static Object invokeA2aRemoteAgent(
            com.openjiuwen.core.runner.drunner.remoteclient.A2aCapableRemoteAgent remote,
            Object inputs) {
        Map<String, Object> inputsMap;
        if (inputs instanceof Map<?, ?> m) {
            inputsMap = (Map<String, Object>) m;
        } else {
            inputsMap = new java.util.LinkedHashMap<>();
            if (inputs != null) {
                inputsMap.put("query", inputs);
            }
        }
        return ExceptionBoundary.recover("a2aRemoteAgent.invoke", t -> {
            throw com.openjiuwen.core.common.exception.ErrorHelper.buildError(
                    com.openjiuwen.core.common.exception.StatusCode.ERROR,
                    "A2A remote agent invoke failed (" + remote.getAgentId() + "): " + failureDetail(t),
                    null, t, java.util.Map.of());
        }, () -> {
            // Streaming path: mid-flight onEvent / JniRemoteToolColumn while poll runs.
            if (remote.isStreamingEnabled()) {
                return remote.invokeStreaming(inputsMap, null);
            }
            return remote.invoke(inputsMap, null);
        });
    }

    /**
     * 取异常链里第一个可用描述。{@code BaseError} 与嵌套 cause 的 {@code getMessage()} 常为
     * null，因此沿着 cause 链向下找，保证工具结果里有可读原因。
     */
    private static String failureDetail(Throwable failure) {
        String detail = failure.getMessage();
        Throwable cause = failure.getCause();
        while (cause != null && (detail == null || detail.isBlank() || "null".equals(detail))) {
            detail = cause.getMessage();
            if (detail == null || detail.isBlank()) {
                detail = cause.toString();
            }
            cause = cause.getCause();
        }
        if (detail == null || detail.isBlank()) {
            detail = failure.toString();
        }
        return detail;
    }

    // ANDROID_PROFILE_END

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
        return runAgentStreaming(new StreamingRun(agent, inputs, session, context, streamModes, null));
    }

    /**
     * Execute a single agent with streaming output support and environment overrides.
     */
    public static Iterator<Object> runAgentStreaming(StreamingRun request) {
        Object agent = request.agent();
        Object inputs = request.inputs();
        Object session = request.session();
        ModelContext context = request.context();
        List<StreamMode> streamModes = request.streamModes();
        Map<String, Object> envs = request.envs();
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
    /** 异步流式运行 agent 的入参。 */
    public record StreamingRun(Object agent, Object inputs, Object session, ModelContext context,
            List<StreamMode> streamModes, Map<String, Object> envs) {
    }

    public static Flux<Object> runAgentStreamingAsync(StreamingRun request) {
        return ReactiveAdapters.fromCallableIterator(
                () -> runAgentStreaming(request));
    }

    // Android 按 core_profile 生成源码；L0/L1 不会包含工作流公开方法。
    // ANDROID_PROFILE_BEGIN:workflow

    /**
     * Execute a workflow with given inputs.
     *
     * @param workflow a workflow id ({@code String}) or a {@link Workflow} instance.
     *                 An id is resolved through {@link ResourceMgr#getWorkflow(String)},
     *                 so it must have been registered with
     *                 {@link ResourceMgr#addWorkflow}
     * @param inputs   the workflow inputs (Map / POJO / JSON string)
     * @param session  the run session: null, a session id ({@code String}), an
     *                 {@link AgentSessionApi}, a {@link WorkflowSessionApi} or a
     *                 {@link BaseSession} (see {@link #createWorkflowSession})
     * @param context  the model context (kept for API parity)
     * @return the run's {@link com.openjiuwen.core.workflow.WorkflowOutput}
     */
    public static Object runWorkflow(Object workflow, Object inputs, Object session, ModelContext context) {
        return runWorkflow(workflow, inputs, session, context, null);
    }

    /**
     * Execute a workflow with given inputs and environment overrides.
     * <p>The workflow runs on the Rust engine through the {@code Workflow} thin
     * shell (C39.2a); this facade only resolves the id and normalizes the
     * session. {@code envs} is accepted for signature parity and unused, as in
     * the reference {@code RunnerImpl.runWorkflow}.
     *
     * @throws com.openjiuwen.core.common.exception.BaseError
     *         ({@code RUNNER_RUN_AGENT_ERROR}, the code the reference reuses for
     *         this arm) when a workflow id resolves to nothing
     * @throws IllegalArgumentException when {@code workflow} or {@code session}
     *         has an unsupported type (reference parity)
     */
    public static Object runWorkflow(Object workflow, Object inputs, Object session, ModelContext context,
                                     Map<String, Object> envs) {
        Workflow instance = resolveWorkflow(workflow);
        return instance.invoke(inputs, createWorkflowSession(session), context);
    }

    /**
     * Execute a workflow and stream its output.
     *
     * @param streamModes the stream modes to collect; null/empty means the
     *                    engine default
     * @return the run's chunks, in emission order
     * @see #runWorkflow(Object, Object, Object, ModelContext, Map)
     */
    public static Iterator<WorkflowChunk> runWorkflowStreaming(Object workflow, Object inputs, Object session,
                                                               ModelContext context, List<StreamMode> streamModes) {
        return runWorkflowStreaming(new StreamingRun(workflow, inputs, session, context, streamModes, null));
    }

    /**
     * Execute a workflow with streaming output support and environment overrides.
     * <p>The chunks are collected by the Rust engine and iterated afterwards
     * (shell divergence ③: {@code stream} is eager in the thin shell).
     */
    public static Iterator<WorkflowChunk> runWorkflowStreaming(StreamingRun request) {
        Workflow instance = resolveWorkflow(request.agent());
        return instance.stream(request.inputs(), createWorkflowSession(request.session()),
                request.context(), request.streamModes());
    }

    /**
     * Resolve a workflow id or instance the way the reference
     * {@code RunnerImpl.runWorkflow} does.
     *
     * @param workflow a {@code String} id or a {@link Workflow} instance
     * @return the workflow instance
     * @throws com.openjiuwen.core.common.exception.BaseError
     *         ({@code RUNNER_RUN_AGENT_ERROR}) when the id is not registered
     * @throws IllegalArgumentException for any other type
     */
    private static Workflow resolveWorkflow(Object workflow) {
        if (workflow instanceof String workflowId) {
            Object resolved = resourceMgr().getWorkflow(workflowId);
            if (resolved == null) {
                // The reference reuses RUNNER_RUN_AGENT_ERROR (with its "agent"
                // message parameter) for this arm; kept for parity.
                throw ErrorHelper.buildError(StatusCode.RUNNER_RUN_AGENT_ERROR,
                        "agent", workflowId, "reason", "workflow not exist");
            }
            if (!(resolved instanceof Workflow x)) {
                throw new IllegalStateException("resolveWorkflow() returned no value");
            }
            return x;
        }
        if (workflow instanceof Workflow instance) {
            return instance;
        }
        throw new IllegalArgumentException("workflow must be a String (workflow ID) or Workflow instance");
    }

    /**
     * Normalize the run session, mirroring the reference
     * {@code RunnerImpl.createWorkflowSession}: a null session and a session id
     * both become a {@link WorkflowSessionApi}, an {@link AgentSessionApi} is
     * asked for its workflow session, and a {@link WorkflowSessionApi} /
     * {@link BaseSession} is passed through.
     * <p>Two deliberate differences from the reference: a <b>blank</b> id is
     * treated as absent (the shell generates the id, matching Python's
     * {@code session_id or uuid4()}), and the workflow session is taken from
     * {@link AgentSessionApi#createWorkflowSession()} — the agent session's inner
     * session is an {@code AgentSession}, which carries no such method in this
     * tree.
     *
     * @param session the caller's session
     * @return the session handed to the {@code Workflow} shell
     * @throws IllegalArgumentException for an unsupported session type
     */
    private static Object createWorkflowSession(Object session) {
        if (session == null) {
            return new WorkflowSessionApi(null, null, null);
        }
        if (session instanceof String sessionId) {
            return new WorkflowSessionApi(null,
                    sessionId.isBlank() ? null : sessionId, null);
        }
        return deriveWorkflowSession(session);
    }

    /**
     * 把已有的会话对象转换成工作流会话：agent 会话派生工作流会话，其余支持的类型直接复用。
     *
     * @param session 非 null 的会话对象
     * @return 工作流 shell 可用的会话对象
     * @throws IllegalArgumentException 会话类型不受支持时抛出
     */
    private static Object deriveWorkflowSession(Object session) {
        if (session instanceof AgentSessionApi agentSessionApi) {
            return agentSessionApi.createWorkflowSession();
        }
        if (session instanceof WorkflowSessionApi || session instanceof BaseSession) {
            return session;
        }
        throw new IllegalArgumentException("Unsupported workflow session type: "
                + session.getClass().getSimpleName());
    }

    /**
     * Build the workflow cache key (mirrors agent-core-java
     * {@code RunnerImpl.generateWorkflowKey}). Delegates to
     * {@link com.openjiuwen.core.workflow.WorkflowUtils#generateWorkflowKey},
     * which in turn calls the Rust {@code Runner::generate_workflow_key} via the
     * {@code JniRunner} native bridge so Rust remains the single source of the
     * key shape ({@code workflowId + "_" + (workflowVersion ?: "")}).
     *
     * @param workflowId      the workflow id
     * @param workflowVersion the workflow version (null/empty -&gt; absent)
     * @return the workflow cache key
     */
    public static String generateWorkflowKey(String workflowId, String workflowVersion) {
        return com.openjiuwen.core.workflow.WorkflowUtils.generateWorkflowKey(
                workflowId, workflowVersion);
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
        return runAgentGroupStreaming(new StreamingRun(agentGroup, inputs, session, context, streamModes, null));
    }

    /**
     * Execute a group of agents with streaming output support and environment overrides (BLOCKED).
     */
    public static Iterator<Object> runAgentGroupStreaming(StreamingRun request) {
        throw new UnsupportedOperationException(
                "Runner.runAgentGroupStreaming: agentteams agent-group runtime not yet sunk to rust core");
    }

    // ANDROID_PROFILE_END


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
        } catch (JsonProcessingException e) {
            // best-effort: Rust side keeps defaults; Java side still has the config.
            LOG.error("[Runner.setConfig] failed to delegate to Rust: " + e.getMessage());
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
        // ANDROID_PROFILE_BEGIN:controller_agent
        if (agent instanceof JniControllerAgent c) {
            return c.getAgentId();
        }
        // ANDROID_PROFILE_END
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
                // ANDROID_PROFILE_BEGIN:controller_agent
                && !(agent instanceof JniControllerAgent)
                // ANDROID_PROFILE_END
                && !(agent instanceof JniReActAgent)) {
            return b;
        }
        String id = null;
        if (agent instanceof String s) {
            id = s;
        }
        // ANDROID_PROFILE_BEGIN:controller_agent
        else if (agent instanceof JniControllerAgent c) {
            id = c.getAgentId();
        }
        // ANDROID_PROFILE_END
        else if (agent instanceof JniReActAgent r) {
            id = r.getAgentId();
        }
        if (id == null) {
            throw new IllegalArgumentException(
                    "Unsupported agent type: " + agent.getClass().getName());
        }
        final String agentId = id;
        BaseAgent resolvedAgent = ExceptionBoundary.recover("resolveJavaAgent",
                t -> java.util.Optional.<BaseAgent>empty(), () -> {
                    Object resolved = RESOURCE_MGR.getAgent(agentId);
                    if (resolved instanceof BaseAgent b
                            // ANDROID_PROFILE_BEGIN:controller_agent
                            && !(resolved instanceof JniControllerAgent)
                            // ANDROID_PROFILE_END
                            && !(resolved instanceof JniReActAgent)) {
                        return java.util.Optional.of(b);
                    }
                    return java.util.Optional.<BaseAgent>empty();
                }).orElse(null);
        if (resolvedAgent != null) {
            return resolvedAgent;
        }
        // 不是 Java agent（或构造失败），交给 Rust 路径处理。
        throw new IllegalStateException("resolveJavaAgent() returned no value");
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
            throw new IllegalStateException("resolveSessionId() returned no value");
        }
        if (session instanceof String s) {
            return s;
        }
        if (session instanceof Session sess) {
            return sess.getSessionId();
        }
        throw new IllegalStateException("resolveSessionId() returned no value");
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
        } catch (JsonProcessingException e) {
            throw com.openjiuwen.core.common.exception.ErrorHelper.buildError(com.openjiuwen.core.common.exception.StatusCode.COMMON_JSON_EXECUTION_PROCESS_ERROR,
                    "Failed to serialize runAgent inputs: " + e.getMessage(), null, e, java.util.Map.of());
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
            throw com.openjiuwen.core.common.exception.ErrorHelper.buildError(com.openjiuwen.core.common.exception.StatusCode.ERROR,
                    "Runner." + opName + " returned an empty result", null, null, java.util.Map.of());
        }
        Object parsed;
        try {
            parsed = MAPPER.readValue(resultJson, Object.class);
        } catch (JsonProcessingException e) {
            throw com.openjiuwen.core.common.exception.ErrorHelper.buildError(com.openjiuwen.core.common.exception.StatusCode.COMMON_JSON_EXECUTION_PROCESS_ERROR,
                    "Failed to parse Runner." + opName + " result: " + e.getMessage(), null, e, java.util.Map.of());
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
            throw com.openjiuwen.core.common.exception.ErrorHelper.buildError(com.openjiuwen.core.common.exception.StatusCode.ERROR,
                    "Runner." + opName + " failed: " + errMsg, null, null, java.util.Map.of());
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
        Object parsed = parseJsonOrThrow(resultJson, "runAgentStreaming");
        List<Object> chunks = Collections.emptyList();
        if (parsed instanceof Map<?, ?> rawMap) {
            throwIfStreamingError((Map<String, Object>) rawMap);
        } else if (parsed instanceof List<?> list) {
            chunks = toChunkList(list);
        }
        return chunks.iterator();
    }

    /**
     * 解析 JSON 文本，解析失败时按统一格式抛出异常。
     *
     * @param resultJson 原始 JSON 文本
     * @param opName     操作名，用于异常消息
     * @return 解析得到的对象
     */
    private static Object parseJsonOrThrow(String resultJson, String opName) {
        try {
            return MAPPER.readValue(resultJson, Object.class);
        } catch (JsonProcessingException e) {
            throw com.openjiuwen.core.common.exception.ErrorHelper.buildError(com.openjiuwen.core.common.exception.StatusCode.COMMON_JSON_EXECUTION_PROCESS_ERROR,
                    "Failed to parse Runner." + opName + " result: " + e.getMessage(), null, e, java.util.Map.of());
        }
    }

    /**
     * 流式结果对象中携带错误信息时抛出运行时异常。
     *
     * @param map 已解析的响应 Map
     */
    private static void throwIfStreamingError(Map<String, Object> map) {
        Object errMsg = map.get("error");
        if (errMsg == null) {
            errMsg = map.get("message");
        }
        if (errMsg == null && map.containsKey("code")) {
            errMsg = "code=" + map.get("code");
        }
        if (errMsg != null || "error".equals(map.get("result_type"))) {
            throw com.openjiuwen.core.common.exception.ErrorHelper.buildError(com.openjiuwen.core.common.exception.StatusCode.ERROR,
                    "Runner.runAgentStreaming failed: " + errMsg, null, null, java.util.Map.of());
        }
    }

    /**
     * 收集流式结果数组中的非空分片。
     *
     * @param list 解析得到的 JSON 数组
     * @return 分片列表，顺序与响应一致
     */
    private static List<Object> toChunkList(List<?> list) {
        List<Object> chunks = new ArrayList<>();
        for (Object item : list) {
            if (item != null) {
                chunks.add(item);
            }
        }
        return chunks;
    }
}
