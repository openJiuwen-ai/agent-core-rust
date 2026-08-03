/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent;

import com.openjiuwen.core.controller.Controller;
import com.openjiuwen.core.controller.modules.TaskExecutor;
import com.openjiuwen.core.controller.modules.TaskExecutorDependencies;
import com.openjiuwen.core.duplexagent.matcher.TaskMatcher;
import com.openjiuwen.core.duplexagent.matcher.JniTaskMatcherAdapter;
import com.openjiuwen.core.duplexagent.matcher.JniDuplexTaskExecutorAdapter;

import com.fasterxml.jackson.databind.MapperFeature;
import com.fasterxml.jackson.databind.ObjectMapper;
import com.fasterxml.jackson.databind.PropertyNamingStrategies;
import com.fasterxml.jackson.databind.json.JsonMapper;
import com.openjiuwen.core.common.exception.BaseError;
import com.openjiuwen.core.common.exception.ErrorHelper;
import com.openjiuwen.core.common.exception.StatusCode;
import com.openjiuwen.core.common.logging.Loggers;
import com.openjiuwen.core.context.ConcurrentContextEngine;
import com.openjiuwen.core.context.ContextEngine;
import com.openjiuwen.core.context.schema.ContextEngineConfig;
import com.openjiuwen.core.duplexagent.base.DuplexControllerApi;
import com.openjiuwen.core.duplexagent.base.DuplexControllerApiProxy;
import com.openjiuwen.core.duplexagent.base.DuplexControllerConfig;
import com.openjiuwen.core.duplexagent.base.DuplexHostAgent;
import com.openjiuwen.core.controller.ControllerConfig;
import com.openjiuwen.core.duplexagent.react.BackgroundCompletionPolicy;
import com.openjiuwen.core.duplexagent.react.ReactLoop;
import com.openjiuwen.core.duplexagent.react.ReactRuntimeConfig;
import com.openjiuwen.core.duplexagent.schema.InFlightSyntheticTaFormatter;
import com.openjiuwen.core.controller.schema.ControllerOutput;
import com.openjiuwen.core.controller.schema.ControllerOutputChunk;
import com.openjiuwen.core.controller.schema.ControllerOutputConverter;
import com.openjiuwen.core.controller.schema.ControllerOutputPayload;
import com.openjiuwen.core.controller.schema.DataFrame;
import com.openjiuwen.core.controller.schema.InputEvent;
import com.openjiuwen.core.runner.Runner;
import com.openjiuwen.core.session.AgentSessionApi;
import com.openjiuwen.core.session.TaskScopedAgentSessionApi;
import com.openjiuwen.core.session.Session;
import com.openjiuwen.core.session.stream.StreamMode;
import com.openjiuwen.core.singleagent.schema.AgentCard;
import com.openjiuwen.core.duplexagent.stream.AgentStreamEvent;
import com.openjiuwen.core.duplexagent.schema.InFlightDelegationKeys;

import java.beans.Introspector;
import java.beans.PropertyDescriptor;
import java.util.ArrayList;
import java.util.Iterator;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.concurrent.LinkedBlockingQueue;
import java.util.concurrent.atomic.AtomicBoolean;
import com.openjiuwen.core.singleagent.AbilityManager;
import com.openjiuwen.core.singleagent.BaseAgent;
import com.openjiuwen.core.singleagent.rail.AgentCallbackContext;
import com.openjiuwen.core.singleagent.rail.AgentCallbackEvent;
import com.openjiuwen.core.singleagent.rail.AgentRail;
import com.openjiuwen.core.duplexagent.base.DuplexControllerConfigSupport;
import com.openjiuwen.core.foundation.tool.Tool;
import com.openjiuwen.core.foundation.tool.ToolCard;
import com.openjiuwen.core.foundation.tool.mcp.McpServerConfig;
import com.openjiuwen.core.runner.base.TagMatchStrategy;
import com.openjiuwen.core.foundation.llm.schema.ToolCall;
import com.openjiuwen.core.foundation.llm.schema.ToolMessage;
import com.openjiuwen.jni.JniDuplexReActAgent;
import com.openjiuwen.jni.JniStreamCallback;

import com.google.gson.Gson;
import com.google.gson.GsonBuilder;
import com.google.gson.JsonArray;
import com.google.gson.JsonElement;
import com.google.gson.JsonObject;
import com.google.gson.JsonParser;

import java.util.function.Consumer;
import java.util.function.Function;
import com.openjiuwen.core.duplexagent.async.api.McpAsyncTaskResultSink;

/**
 * ReAct controller agent with Matcher routing and {@link ReactLoop} task execution.
 */
public class DuplexReActAgent extends BaseAgent implements DuplexHostAgent {

    private static final ObjectMapper MAPPER = new ObjectMapper();

    /**
     * Snake_case mapper for the JNI boundary. Rust {@code ReactRuntimeConfig} /
     * {@code DuplexControllerConfig} serde use snake_case keys; the Java POJOs
     * are camelCase Jackson beans, so a default {@code ObjectMapper} would emit
     * {@code topP}/{@code maxTokens}/{@code enableParallelCoordination}, which
     * rust serde silently drops (no {@code deny_unknown_fields}). The
     * {@code SNAKE_CASE} strategy converts every nested camelCase name to
     * snake_case in one pass, so the rust side receives the keys it expects
     * without any rust-side {@code alias} plumbing. {@code enable_thinking} and
     * the other {@code @JsonAnyGetter}/{@code @JsonAnySetter} extra fields are
     * already snake_case, so the strategy leaves them unchanged.
     */
    private static final ObjectMapper SNAKE_MAPPER = JsonMapper.builder()
            .propertyNamingStrategy(PropertyNamingStrategies.SNAKE_CASE)
            .configure(MapperFeature.SORT_PROPERTIES_ALPHABETICALLY, false)
            .build();

    private static final Gson GSON = new GsonBuilder().disableHtmlEscaping().create();

    // 2c-β-4: bridging subclass double-writes tool-card schema — super (java
    // registry) + jniAgent.addTool (rust shared inbox) — so the rust ReactLoop's
    // list_tool_info sees the tool (the LLM queries the rust manager, not this
    // java one). jniAgent is injected after construction (setJniAgentSink) since
    // the field initializer runs before the ctor body assigns jniAgent.
    private final BridgingDuplexAbilityManager duplexAbilityManager = new BridgingDuplexAbilityManager();
    private ControllerConfig config;
    private final DuplexController controller;
    /** Phase-2 seam: rails/publishers use this instead of the concrete controller. */
    private final DuplexControllerApiProxy duplexControllerApi;
    private final ConcurrentContextEngine contextEngine;
    private final ReactRuntimeConfig runtimeConfig;
    /**
     * Thin-shell Phase-3c: type + TLS/subclass surface. Rust-live invoke/stream
     * does not call {@link ReactLoop#run}; the Java engine body was removed.
     */
    private final ReactLoop reactLoop;

    /**
     * Rust-native agent handle. {@code null} only if {@code nativeCreate} failed
     * (invoke/stream then fail closed — no Java EQ fallback).
     */
    private final JniDuplexReActAgent jniAgent;

    public DuplexReActAgent(AgentCard card, ReactRuntimeConfig runtimeConfig) {
        this(card, runtimeConfig, null);
    }

    public DuplexReActAgent(
            AgentCard card,
            ReactRuntimeConfig runtimeConfig,
            ContextEngineConfig contextEngineConfig) {
        super(card);
        this.config = new DuplexControllerConfig();
        ContextEngineConfig engineConfig = contextEngineConfig != null
                ? contextEngineConfig
                : ContextEngineConfig.builder().build();
        this.contextEngine = new ConcurrentContextEngine(engineConfig);
        applySharedBufferLockFlag();
        this.controller = new DuplexController();
        this.runtimeConfig = runtimeConfig;
        this.reactLoop = createReactLoop(runtimeConfig);

        // Build the rust-native agent handle first so we can hollow the Java
        // orchestration stack when rust is live, and so configureMatchers /
        // addMatcher can double-write into the rust MatcherRegistry.
        this.jniAgent = buildRustAgent(card, runtimeConfig, contextEngineConfig);
        this.duplexControllerApi = new DuplexControllerApiProxy(() -> this.config, this.jniAgent);
        // Hollow controller: MatcherRegistry only (no Java EQ/scheduler).
        this.controller.init(getCard(), config, getAbilityManager(), contextEngine);
        if (this.jniAgent != null) {
            duplexAbilityManager.setJniAgentSink(this.jniAgent);
            Loggers.AGENT.info(
                    "[duplex-runtime] runtime=rust agentId={} java_orchestration=removed",
                    card != null ? card.getId() : "?");
        } else {
            Loggers.AGENT.error(
                    "[duplex-runtime] runtime=rust agentId={} reason=native_create_failed "
                            + "(invoke/stream will fail; Java EQ removed)",
                    card != null ? card.getId() : "?");
        }

        configureMatchers(controller);
        configureMatchers();
    }

    /**
     * Serialize the runtime config + context-engine config into the snake_case
     * JSON blob {@code JniDuplexReActAgent} (rust {@code duplex_native_create})
     * consumes, and build the rust agent. Returns {@code null} on any failure.
     */
    private JniDuplexReActAgent buildRustAgent(
            AgentCard card,
            ReactRuntimeConfig runtimeConfig,
            ContextEngineConfig contextEngineConfig) {
        if (runtimeConfig == null) {
            return null;
        }
        try {
            // The rust ctor takes (id, name, description, configJson). The
            // configJson carries the serde-able ReactRuntimeConfig fields under
            // their snake_case keys + an optional context_engine_config.
            java.util.Map<String, Object> blob = new java.util.LinkedHashMap<>();
            blob.put("react_config", SNAKE_MAPPER.convertValue(
                    runtimeConfig.getReactConfig(), java.util.Map.class));
            blob.put("system_prompt", runtimeConfig.getSystemPrompt());
            blob.put("background_completion_system_prompt",
                    runtimeConfig.getBackgroundCompletionSystemPrompt());
            blob.put("remote_delegation_progress_system_prompt",
                    runtimeConfig.getRemoteDelegationProgressSystemPrompt());
            blob.put("agent_id", runtimeConfig.getAgentId());
            blob.put("llm_streaming", runtimeConfig.isLlmStreaming());
            if (runtimeConfig.getContextProcessors() != null) {
                blob.put("context_processors", SNAKE_MAPPER.convertValue(
                        runtimeConfig.getContextProcessors(), Object.class));
            }
            if (runtimeConfig.getBackgroundCompletionPolicy() != null) {
                blob.put("background_completion_policy", SNAKE_MAPPER.convertValue(
                        runtimeConfig.getBackgroundCompletionPolicy(), Object.class));
            }
            if (contextEngineConfig != null) {
                blob.put("context_engine_config", SNAKE_MAPPER.convertValue(
                        contextEngineConfig, Object.class));
            }
            String configJson = SNAKE_MAPPER.writeValueAsString(blob);
            return new JniDuplexReActAgent(
                    card.getId(), card.getName(), card.getDescription(), configJson);
        } catch (Exception e) {
            Loggers.AGENT.warning("DuplexReActAgent rust-handle build failed, "
                    + "falling back to legacy java path: " + e.getMessage());
            return null;
        }
    }

    /**
     * Factory for the Java ReAct shell. Override in subclasses for custom
     * context hooks; on the rust-live path the instance is not the invoke engine.
     */
    protected ReactLoop createReactLoop(ReactRuntimeConfig runtimeConfig) {
        return new ReactLoop(runtimeConfig);
    }

    /**
     * Register matchers / task executors without touching {@link DuplexController}.
     * Prefer this over {@link #configureMatchers(DuplexController)}.
     */
    protected void configureMatchers() {
    }

    /**
     * @deprecated Prefer {@link #configureMatchers()} with {@link #addMatcher} /
     * {@link #addTaskExecutor}.
     */
    @Deprecated
    protected void configureMatchers(DuplexController controller) {
    }

    protected final void addMatcher(TaskMatcher matcher) {
        controller.addMatcher(matcher);
        if (jniAgent != null && matcher != null) {
            try {
                jniAgent.addMatcher(new JniTaskMatcherAdapter(matcher));
            } catch (UnsatisfiedLinkError | RuntimeException e) {
                Loggers.AGENT.warning(
                        "[duplex-runtime] addMatcher rust dual-write failed: " + e.getMessage());
            }
        }
    }

    protected final void addTaskExecutor(
            String taskType,
            Function<TaskExecutorDependencies, TaskExecutor> taskExecutorBuilder) {
        // Java scheduler removed — dual-write to rust only.
        if (jniAgent != null && taskType != null && taskExecutorBuilder != null) {
            try {
                jniAgent.addTaskExecutor(
                        taskType,
                        new JniDuplexTaskExecutorAdapter(
                                taskExecutorBuilder,
                                this.config,
                                getAbilityManager(),
                                contextEngine));
            } catch (UnsatisfiedLinkError | RuntimeException e) {
                Loggers.AGENT.warning(
                        "[duplex-runtime] addTaskExecutor rust dual-write failed: "
                                + e.getMessage());
            }
        }
    }

    public void setParallelToolExecutionEnabled(boolean enabled) {
        duplexAbilityManager.setParallelToolExecutionEnabled(enabled);
    }

    public boolean isParallelToolExecutionEnabled() {
        return duplexAbilityManager.isParallelToolExecutionEnabled();
    }

    public void setMcpAsyncTaskResultSink(McpAsyncTaskResultSink sink) {
        duplexAbilityManager.setMcpAsyncTaskResultSink(sink);
    }

    public void setDelegateResumeHintTemplate(String template) {
        duplexAbilityManager.setDelegateResumeHintTemplate(template);
    }

    @Override
    public AbilityManager getAbilityManager() {
        return duplexAbilityManager;
    }

    public ReactRuntimeConfig getRuntimeConfig() {
        return runtimeConfig;
    }

    public ReactLoop getReactLoop() {
        return reactLoop;
    }

    @Override
    public BaseAgent configure(Object config) {
        if (config instanceof ControllerConfig cc) {
            this.config = cc;
        } else if (config instanceof Map<?, ?> configMap) {
            this.config = mergeControllerConfig(configMap);
        }
        controller.setConfig(this.config);
        applySharedBufferLockFlag();
        // Thin-shell dual-track: push the same config snapshot to the rust
        // agent so the rust DuplexControllerConfig (the live orchestration
        // config once invoke/stream are delegated) stays in sync with the java
        // snapshot getConfig() returns. Serialized snake_case to match the
        // rust serde keys. A failure here is non-fatal — the java controller
        // already has the config (the 2a live path), so just log + carry on.
        if (jniAgent != null) {
            try {
                Object snakeConfig = SNAKE_MAPPER.convertValue(this.config, Object.class);
                String configJson = SNAKE_MAPPER.writeValueAsString(snakeConfig);
                jniAgent.configure(configJson);
            } catch (Exception e) {
                Loggers.AGENT.warning("DuplexReActAgent rust-configure sync failed: "
                        + e.getMessage());
            }
        }
        return this;
    }

    /** Resolve controller config and push the lock flag into context (no config object leak). */
    private void applySharedBufferLockFlag() {
        contextEngine.setSharedBufferLockEnabled(
                DuplexControllerConfigSupport.isSessionSharedBufferLockEnabled(this.config));
    }

    @Override
    public Object getConfig() {
        return config;
    }

    /**
     * Register a rail on BOTH the Java {@link BaseAgent} storage (so the Java
     * ReactLoop path + 2a fallback still see it) AND the Rust
     * {@code DuplexReActAgent} (via {@link JniDuplexReActAgent#
     * registerCallback}) so the Rust {@code react_loop_stream} fires it.
     * Each Java {@code Consumer<AgentCallbackContext>} reflected out of the
     * rail is wrapped as a Rust {@code AgentRail} bound to one event; the Rust
     * rail dispatches back into the Java consumer with {@code ctx.agent = this}
     * (this Java {@code DuplexReActAgent}, a {@link DuplexHostAgent}), so
     * delegation rails reach {@code ctx.getAgent().getDuplexController()}.
     *
     * <p>Dual-track (Java store + Rust register) keeps the same rail object on
     * both paths. When {@code jniAgent} is null (rust construction failed, 2a
     * fallback to pure Java), this degrades to {@code super.registerRail}.
     *
     * @param rail the rail to register
     * @return this agent
     */
    @Override
    public BaseAgent registerRail(AgentRail rail) {
        super.registerRail(rail);
        if (jniAgent == null || rail == null) {
            return this;
        }
        Map<AgentCallbackEvent, Consumer<AgentCallbackContext>> callbacks = rail.getCallbacks();
        if (callbacks == null || callbacks.isEmpty()) {
            return this;
        }
        int priority = rail.getPriority();
        for (Map.Entry<AgentCallbackEvent, Consumer<AgentCallbackContext>> entry : callbacks.entrySet()) {
            AgentCallbackEvent event = entry.getKey();
            Consumer<AgentCallbackContext> callback = entry.getValue();
            if (callback == null) {
                continue;
            }
            try {
                jniAgent.registerCallback(event.ordinal(), callback, this, priority);
            } catch (UnsatisfiedLinkError | RuntimeException e) {
                Loggers.AGENT.warning("registerCallback (rust) failed for event "
                        + event + ": " + e.getMessage());
            }
        }
        return this;
    }

    public DuplexController getController() {
        return controller;
    }

    @Override
    public DuplexControllerApi getDuplexController() {
        return duplexControllerApi;
    }

    @Override
    public InFlightSyntheticTaFormatter getInFlightSyntheticTaFormatter() {
        if (runtimeConfig != null && runtimeConfig.getInFlightSyntheticTaFormatter() != null) {
            return runtimeConfig.getInFlightSyntheticTaFormatter();
        }
        return InFlightSyntheticTaFormatter.DEFAULT;
    }

    @Override
    public boolean publishBackgroundCompletionAsAsyncSummary() {
        BackgroundCompletionPolicy.ResultDelivery delivery =
                BackgroundCompletionPolicy.DEFAULT.getResultDelivery();
        if (runtimeConfig != null && runtimeConfig.getBackgroundCompletionPolicy() != null) {
            delivery = runtimeConfig.getBackgroundCompletionPolicy().getResultDelivery();
        }
        return delivery == BackgroundCompletionPolicy.ResultDelivery.ASYNC_SUMMARY;
    }

    public ContextEngine getContextEngine() {
        return contextEngine;
    }

    public void releaseSession(String sessionId) {
        if (controller != null && controller.getEventQueue() != null) {
            controller.getEventQueue().unsubscribe(getCard().getId(), sessionId);
        }
        Runner.release(sessionId);
    }

    @Override
    public Object invoke(Object inputs, Session session) {
        if (controller == null) {
            throw new RuntimeException(
                    this.getClass().getSimpleName() + " has no controller, "
                            + "subclass should create controller before invocation"
            );
        }

        if (session == null) {
            throw ErrorHelper.buildError(
                    StatusCode.AGENT_CONTROLLER_RUNTIME_ERROR,
                    "error_msg", "session is required"
            );
        }

        // Thin-shell: delegate to the rust DuplexReActAgent when the native
        // handle is live. The inputs travel as JSON ({query, conversation_id})
        // and the rust side returns the same toInvokeResult Map shape java's
        // ControllerOutputConverter.toInvokeResult produces.
        // When rust is live, java-legacy fallback is OFF by default (see
        // {@link #allowJavaLegacyFallback()}); set -Dopenjiuwen.duplex.java_legacy=true
        // to re-enable. A null handle still uses the Java path.
        if (jniAgent != null) {
            try {
                java.util.Map<String, Object> inputsMap = toInputsMap(inputs, session);
                String inputsJson = GSON.toJson(inputsMap);
                String conversationId = inputsMap.get("conversation_id") != null
                        ? String.valueOf(inputsMap.get("conversation_id"))
                        : session.getSessionId();
                Loggers.AGENT.info("[duplex-runtime] runtime=rust op=invoke agentId={}",
                        getCard() != null ? getCard().getId() : "?");
                String resultJson = jniAgent.invoke(inputsJson, conversationId);
                java.util.Map<String, Object> result = parseInvokeResult(resultJson);
                if (result != null && isRustError(result)) {
                    throw ErrorHelper.buildError(
                            StatusCode.AGENT_CONTROLLER_RUNTIME_ERROR,
                            "error_msg", String.valueOf(result.get("message")));
                }
                if (result != null) {
                    return result;
                }
                refuseOrAllowJavaLegacy("invoke", "unparseable_rust_result");
            } catch (BaseError e) {
                throw e;
            } catch (RuntimeException e) {
                refuseOrAllowJavaLegacy("invoke", "rust_invoke_failed: " + e.getMessage());
            }
        } else {
            Loggers.AGENT.warning(
                    "[duplex-runtime] runtime=java-legacy op=invoke agentId={} reason=jni_agent_null",
                    getCard() != null ? getCard().getId() : "?");
        }

        try {
            return ControllerOutputConverter.toInvokeResult(invokeController(inputs, session));
        } catch (BaseError e) {
            throw e;
        } catch (RuntimeException e) {
            Loggers.AGENT.error("DuplexReActAgent invoke error: " + e.getMessage());
            throw ErrorHelper.buildError(
                    StatusCode.AGENT_CONTROLLER_RUNTIME_ERROR,
                    "error_msg", e.getMessage()
            );
        }
    }

    /**
     * Build the JSON inputs map the rust invoke expects: the caller's inputs
     * (a Map with {@code query} + optional {@code conversation_id}) merged with
     * the session id when no explicit conversation id is set. Mirrors
     * singleagent {@code ReActAgent.invoke}.
     */
    @SuppressWarnings("unchecked")
    private java.util.Map<String, Object> toInputsMap(Object inputs, Session session) {
        java.util.Map<String, Object> inputsMap;
        if (inputs instanceof Map<?, ?> raw) {
            inputsMap = new java.util.LinkedHashMap<>((Map<String, Object>) raw);
        } else {
            inputsMap = new java.util.LinkedHashMap<>();
            inputsMap.put("query", inputs == null ? "" : String.valueOf(inputs));
        }
        if (!inputsMap.containsKey("conversation_id") && session != null
                && session.getSessionId() != null) {
            inputsMap.put("conversation_id", session.getSessionId());
        }
        return inputsMap;
    }

    /**
     * When the rust handle is live, java-legacy invoke/stream fallback is
     * disabled by default so regressions surface instead of silently re-entering
     * the Java EQ/scheduler. Re-enable with
     * {@code -Dopenjiuwen.duplex.java_legacy=true} or env
     * {@code OPENJIUWEN_DUPLEX_JAVA_LEGACY=true}. A null {@code jniAgent} still
     * uses the Java path (native create never succeeded).
     */
    private boolean allowJavaLegacyFallback() {
        return isJavaLegacyFallbackEnabled(jniAgent != null);
    }

    /**
     * Shared gate for invoke/stream and Bridging ability execute.
     *
     * @param rustLive true when a rust agent handle is present
     */
    static boolean isJavaLegacyFallbackEnabled(boolean rustLive) {
        if (!rustLive) {
            return true;
        }
        String prop = System.getProperty("openjiuwen.duplex.java_legacy");
        if (prop != null && !prop.isBlank()) {
            return Boolean.parseBoolean(prop);
        }
        String env = System.getenv("OPENJIUWEN_DUPLEX_JAVA_LEGACY");
        if (env != null && !env.isBlank()) {
            return Boolean.parseBoolean(env);
        }
        return false;
    }

    /**
     * Log a would-be java-legacy transition. Throws unless
     * {@link #allowJavaLegacyFallback()} is true.
     */
    private void refuseOrAllowJavaLegacy(String op, String reason) {
        String agentId = getCard() != null ? getCard().getId() : "?";
        Loggers.AGENT.error(
                "[duplex-runtime] runtime=rust op={} agentId={} reason={} java_orchestration=removed",
                op, agentId, reason);
        throw ErrorHelper.buildError(
                StatusCode.AGENT_CONTROLLER_RUNTIME_ERROR,
                "error_msg",
                "rust duplex path failed (" + reason + "); Java EQ/scheduler removed");
    }

    /**
     * Parse the rust invoke result JSON back into the Map shape
     * {@code ControllerOutputConverter.toInvokeResult} produces (output /
     * result_type / ...). Returns {@code null} if the JSON isn't an object.
     */
    @SuppressWarnings("unchecked")
    private java.util.Map<String, Object> parseInvokeResult(String resultJson) {
        if (resultJson == null || resultJson.isBlank()) {
            return null;
        }
        try {
            Object parsed = GSON.fromJson(resultJson, Object.class);
            if (parsed instanceof Map<?, ?> map) {
                return (java.util.Map<String, Object>) map;
            }
        } catch (Exception ignored) {
            // Fall back to the legacy java path.
        }
        return null;
    }

    /**
     * A rust BaseError (serde {@code to_dict}) carries {@code code}/{@code
     * status}/{@code message}; {@code jni_error_json} adds
     * {@code result_type:"error"}. Either marks the JSON as an error to surface
     * (wrapped into {@code AGENT_CONTROLLER_RUNTIME_ERROR}, matching the legacy
     * {@code catch(RuntimeException)} shape).
     */
    private boolean isRustError(java.util.Map<String, Object> result) {
        if ("error".equals(String.valueOf(result.get("result_type")))) {
            return true;
        }
        return result.containsKey("code") && result.containsKey("status")
                && result.containsKey("message");
    }

    protected ControllerOutput invokeController(Object inputs, Session session) {
        throw ErrorHelper.buildError(
                StatusCode.AGENT_CONTROLLER_RUNTIME_ERROR,
                "error_msg", "Java controller.invoke removed; rust DuplexReActAgent required");
    }

    @Override
    public Iterator<Object> stream(Object inputs, Session session, List<StreamMode> streamModes) {
        if (controller == null) {
            throw new RuntimeException(
                    this.getClass().getSimpleName() + " has no controller"
            );
        }

        if (session == null) {
            throw ErrorHelper.buildError(
                    StatusCode.AGENT_CONTROLLER_RUNTIME_ERROR,
                    "error_msg", "session is required"
            );
        }

        // Thin-shell: delegate the stream to the rust controller. Two rust
        // entry points, tried in order:
        //   1) streamCb — true streaming: each ControllerOutputChunk is pushed
        //      to a JniStreamCallback as the rust DuplexController::stream yields
        //      it, relayed into a queue-backed Iterator so SystemAgentService
        //      emits SSE events incrementally (not 41s-then-burst). The
        //      payloadJson is the whole serialized ControllerOutputChunk, so the
        //      same hydrateControllerChunk path parses it as the collect-all case.
        //   2) stream — collect-all fallback (JSON array of chunks), kept for
        //      resilience if the callback path fails.
        // A null handle or JNI failure on both falls back to the legacy java
        // controller.stream below.
        if (jniAgent != null) {
            try {
                java.util.Map<String, Object> inputsMap = toInputsMap(inputs, session);
                // Preserve the deferred-A2A task id on the inputs (the rust
                // side stamps it onto the input-event metadata itself, so a
                // plain query/conversation_id blob is enough).
                if (inputs instanceof Map<?, ?> rawMap) {
                    Object deferred = rawMap.get(InFlightDelegationKeys.METADATA_EVENT_DEFERRED_A2A_TASK_ID);
                    if (deferred != null && !String.valueOf(deferred).isBlank()) {
                        inputsMap.put(InFlightDelegationKeys.METADATA_EVENT_DEFERRED_A2A_TASK_ID,
                                String.valueOf(deferred));
                    }
                }
                String inputsJson = GSON.toJson(inputsMap);
                String conversationId = inputsMap.get("conversation_id") != null
                        ? String.valueOf(inputsMap.get("conversation_id"))
                        : session.getSessionId();

                // 1) True streaming via callback → queue-backed Iterator.
                Iterator<Object> streamed = streamViaCallback(inputsJson, conversationId);
                if (streamed != null) {
                    Loggers.AGENT.info(
                            "[duplex-runtime] runtime=rust op=streamCb agentId={}",
                            getCard() != null ? getCard().getId() : "?");
                    return streamed;
                }

                // 2) Collect-all fallback.
                String chunksJson = jniAgent.stream(inputsJson, conversationId);
                Iterator<Object> rustChunks = parseStreamChunks(chunksJson);
                if (rustChunks != null) {
                    Loggers.AGENT.info(
                            "[duplex-runtime] runtime=rust op=stream_collect agentId={}",
                            getCard() != null ? getCard().getId() : "?");
                    return rustChunks;
                }
                refuseOrAllowJavaLegacy("stream", "unparseable_rust_chunks");
            } catch (BaseError e) {
                throw e;
            } catch (RuntimeException e) {
                refuseOrAllowJavaLegacy("stream", "rust_stream_failed: " + e.getMessage());
            }
        } else {
            Loggers.AGENT.warning(
                    "[duplex-runtime] runtime=java-legacy op=stream agentId={} reason=jni_agent_null",
                    getCard() != null ? getCard().getId() : "?");
        }

        InputEvent inputEvent = InputEvent.fromUserInput(inputs);
        if (inputs instanceof Map<?, ?> inputMap) {
            Object deferredA2aTaskId = inputMap.get(InFlightDelegationKeys.METADATA_EVENT_DEFERRED_A2A_TASK_ID);
            if (deferredA2aTaskId != null && !String.valueOf(deferredA2aTaskId).isBlank()) {
                if (inputEvent.getMetadata() == null) {
                    inputEvent.setMetadata(new java.util.HashMap<>());
                }
                inputEvent.getMetadata().put(
                        InFlightDelegationKeys.METADATA_EVENT_DEFERRED_A2A_TASK_ID,
                        String.valueOf(deferredA2aTaskId));
            }
        }

        try {
            AgentSessionApi agentSession = toAgentSession(session);
            return controller.stream(inputEvent, agentSession, streamModes);
        } catch (BaseError e) {
            throw e;
        } catch (RuntimeException e) {
            Loggers.AGENT.error("DuplexReActAgent stream error: " + e.getMessage());
            throw ErrorHelper.buildError(
                    StatusCode.AGENT_CONTROLLER_RUNTIME_ERROR,
                    "error_msg", e.getMessage()
            );
        }
    }

    /**
     * True streaming via the rust {@code streamCb} callback: relay each
     * {@code ControllerOutputChunk} the rust {@code DuplexController::stream}
     * yields into a {@link LinkedBlockingQueue}, then return an
     * {@link Iterator} that pulls from the queue. This lets
     * {@code SystemAgentService} emit SSE events incrementally as chunks
     * arrive (token-by-token / step-by-step), instead of the collect-all
     * {@link #parseStreamChunks} path which only returns after the whole
     * ReactLoop completes (burst-at-end → client timeout →
     * {@code ResponseBodyEmitter has already completed}).
     *
     * <p>Mirrors {@code ReActAgent.streamViaCallback}. The {@code payloadJson}
     * pushed by rust is the whole serialized {@code ControllerOutputChunk}
     * ({@code {index, type, payload, last_chunk}}), so each item is hydrated
     * via the same {@link #hydrateControllerChunk} the collect-all path uses.
     *
     * @return a queue-backed {@link Iterator}, or {@code null} if the callback
     *         path is unavailable (jniAgent null) — caller falls back to
     *         {@link JniDuplexReActAgent#stream} collect-all.
     */
    @SuppressWarnings("unchecked")
    private Iterator<Object> streamViaCallback(String inputsJson, String conversationId) {
        if (jniAgent == null) {
            return null;
        }
        // Relay each Rust ControllerOutputChunk verbatim (hydrated from the
        // same {index, type, payload, last_chunk} payloadJson the collect-all
        // path produces), so demo SSE extractors (instanceof
        // ControllerOutputChunk + extractTextFromStreamChunk) keep working.
        LinkedBlockingQueue<Object> chunkQueue = new LinkedBlockingQueue<>();
        AtomicBoolean completed = new AtomicBoolean(false);
        final Object streamEnd = new Object(); // sentinel unblocking iterator.take()

        JniStreamCallback cb = (type, payloadJson) -> {
            try {
                Object parsed = GSON.fromJson(payloadJson, Object.class);
                // An agent_stream_event wrapper folds an AgentStreamEvent —
                // rebuild it as the typed event so the SSE extractor's
                // instanceof AgentStreamEvent branch fires (event:tool /
                // event:message); otherwise hydrate as a ControllerOutputChunk.
                Object chunk = maybeHydrateAgentStreamEvent(parsed);
                if (chunk == null) {
                    chunk = hydrateControllerChunk(parsed);
                }
                chunkQueue.put(chunk != null ? chunk : parsed);
            } catch (Exception e) {
                // Swallow parse errors to avoid breaking the stream.
                Loggers.AGENT.warning("DuplexReActAgent streamCb parse error: " + e.getMessage());
            }
        };

        // Run the streaming in a background thread so this method returns
        // the iterator immediately; the rust block_on drains the
        // ParallelControllerStream and fires onChunk for each chunk.
        String agentId = getCard().getId();
        Thread streamThread = new Thread(() -> {
            try {
                jniAgent.streamCb(inputsJson, conversationId, cb);
            } catch (Exception e) {
                Loggers.AGENT.warning("DuplexReActAgent streamCb failed: " + e.getMessage());
            } finally {
                completed.set(true);
                // Push the sentinel to unblock the iterator's take().
                try {
                    chunkQueue.put(streamEnd);
                } catch (InterruptedException ignored) {
                    Thread.currentThread().interrupt();
                }
            }
        }, "duplex-stream-" + agentId);
        streamThread.setDaemon(true);
        streamThread.start();

        // Return an iterator that pulls from the queue (blocks on take()).
        return new Iterator<Object>() {
            private Object nextChunk = null;
            private boolean done = false;

            @Override
            public boolean hasNext() {
                if (done) {
                    return false;
                }
                if (nextChunk != null) {
                    return true;
                }
                try {
                    nextChunk = chunkQueue.take();
                } catch (InterruptedException e) {
                    Thread.currentThread().interrupt();
                    done = true;
                    return false;
                }
                if (nextChunk == streamEnd) {
                    nextChunk = null;
                    done = true;
                    return false;
                }
                return true;
            }

            @Override
            public Object next() {
                if (!hasNext()) {
                    throw new java.util.NoSuchElementException("stream exhausted");
                }
                Object chunk = nextChunk;
                nextChunk = null;
                return chunk;
            }
        };
    }

    /**
     * Parse the rust stream result (a JSON array of ControllerOutputChunk) into
     * typed {@link ControllerOutputChunk}s so demo SSE extractors
     * ({@code instanceof ControllerOutputChunk} +
     * {@code extractTextFromStreamChunk}) can surface {@code llm_output}
     * content. Raw Gson Maps used to slip through with zero emits
     * ("System Agent 未生成可展示内容"). Returns {@code null} if the JSON
     * isn't an array (e.g. an error dict), so the caller falls back to java.
     */
    @SuppressWarnings("unchecked")
    private Iterator<Object> parseStreamChunks(String chunksJson) {
        if (chunksJson == null || chunksJson.isBlank()) {
            return null;
        }
        try {
            Object parsed = GSON.fromJson(chunksJson, Object.class);
            if (parsed instanceof List<?> list) {
                List<Object> chunks = new ArrayList<>(list.size());
                for (Object item : list) {
                    // Prefer an agent_stream_event → typed AgentStreamEvent
                    // (so the SSE extractor surfaces event:tool/message);
                    // fall back to ControllerOutputChunk otherwise.
                    Object hydrated = maybeHydrateAgentStreamEvent(item);
                    if (hydrated == null) {
                        hydrated = hydrateControllerChunk(item);
                    }
                    chunks.add(hydrated != null ? hydrated : item);
                }
                return chunks.iterator();
            }
            // A single object means an error dict — surface it.
            if (parsed instanceof Map<?, ?> map) {
                if (isRustError((Map<String, Object>) map)) {
                    throw ErrorHelper.buildError(
                            StatusCode.AGENT_CONTROLLER_RUNTIME_ERROR,
                            "error_msg", String.valueOf(map.get("message")));
                }
            }
        } catch (BaseError e) {
            throw e;
        } catch (Exception ignored) {
            // Fall back to the legacy java path.
        }
        return null;
    }

    /**
     * Detect an {@code agent_stream_event} wrapper chunk (rust
     * {@code ControllerOutputChunk} whose {@code payload.type} is
     * {@code "agent_stream_event"}) and rebuild it as a typed
     * {@link AgentStreamEvent} so the demo SSE extractor's
     * {@code instanceof AgentStreamEvent} branch fires and surfaces
     * {@code event:tool} / {@code event:message} from
     * {@code AgentStreamEventSseUtil.toSseEvent}.
     *
     * <p>Rust folds {@link AgentStreamEvent} into an {@code OutputSchema}
     * frame whose payload is {@code AgentStreamEvent.toMap()} ({@code type} /
     * {@code reply_id} / {@code payload}). The duplex controller wraps that
     * OutputSchema as a {@code ControllerOutputChunk} with
     * {@code payload.type = "agent_stream_event"} and a single
     * {@code DataFrame::Json} whose {@code data} is the event map. This method
     * unwraps that nesting and calls {@link AgentStreamEvent#fromMap(Map)}.
     * Returns {@code null} when {@code item} is not an
     * {@code agent_stream_event} chunk (so callers fall back to
     * {@link #hydrateControllerChunk(Object)}).
     */
    @SuppressWarnings("unchecked")
    private static AgentStreamEvent maybeHydrateAgentStreamEvent(Object item) {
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
        // DataFrame::Json serde: {"type":"json","data":{...event map...}}
        Object eventDataObj = frameMap.get("data");
        if (!(eventDataObj instanceof Map<?, ?> eventRaw)) {
            return null;
        }
        try {
            return AgentStreamEvent.fromMap((Map<String, Object>) eventRaw);
        } catch (Exception e) {
            Loggers.AGENT.warning("DuplexReActAgent agent_stream_event parse error: " + e.getMessage());
            return null;
        }
    }

    /**
     * Rebuild a typed {@link ControllerOutputChunk} from the rust serde JSON
     * map ({@code type}/{@code type_}, nested payload + DataFrame tagged
     * union). Returns {@code null} when the shape is unrecognizable.
     */
    @SuppressWarnings("unchecked")
    private static ControllerOutputChunk hydrateControllerChunk(Object item) {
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
            // file frames unused by the demo SSE path; skip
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

    private AgentSessionApi toAgentSession(Session session) {
        if (session instanceof TaskScopedAgentSessionApi taskSession) {
            return taskSession;
        }
        if (session instanceof AgentSessionApi asa) {
            return asa;
        }
        return TaskScopedAgentSessionApi.create(session.getSessionId(), null, getCard());
    }

    private ControllerConfig mergeControllerConfig(Map<?, ?> configMap) {
        ControllerConfig merged = new DuplexControllerConfig();
        copyControllerConfig(this.config, merged);

        try {
            Map<String, PropertyDescriptor> descriptors = new java.util.HashMap<>();
            for (PropertyDescriptor descriptor : Introspector.getBeanInfo(DuplexControllerConfig.class)
                    .getPropertyDescriptors()) {
                descriptors.put(descriptor.getName(), descriptor);
            }

            for (Map.Entry<?, ?> entry : configMap.entrySet()) {
                String propertyName = String.valueOf(entry.getKey());
                PropertyDescriptor descriptor = descriptors.get(propertyName);
                if (descriptor == null || descriptor.getWriteMethod() == null) {
                    Loggers.AGENT.warning("Ignoring unknown ControllerConfig property: " + propertyName);
                    continue;
                }

                Object convertedValue = MAPPER.convertValue(entry.getValue(), descriptor.getPropertyType());
                descriptor.getWriteMethod().invoke(merged, convertedValue);
            }
        } catch (IllegalArgumentException e) {
            throw e;
        } catch (Exception e) {
            throw new IllegalArgumentException("Failed to merge ControllerConfig from map", e);
        }

        return merged;
    }

    private static void copyControllerConfig(ControllerConfig source, ControllerConfig target) {
        if (source == null) {
            return;
        }
        target.setMaxConcurrentTasks(source.getMaxConcurrentTasks());
        target.setScheduleInterval(source.getScheduleInterval());
        target.setTaskTimeout(source.getTaskTimeout());
        target.setDefaultTaskPriority(source.getDefaultTaskPriority());
        target.setEnableTaskPersistence(source.isEnableTaskPersistence());
        target.setEventQueueSize(source.getEventQueueSize());
        target.setEventTimeout(source.getEventTimeout());
        target.setEnableIntentRecognition(source.isEnableIntentRecognition());
        target.setIntentLlmId(source.getIntentLlmId());
        target.setIntentConfidenceThreshold(source.getIntentConfidenceThreshold());
        target.setIntentTypeList(source.getIntentTypeList());
        if (source instanceof DuplexControllerConfig duplexSource
                && target instanceof DuplexControllerConfig duplexTarget) {
            duplexTarget.setDefaultTaskType(duplexSource.getDefaultTaskType());
            duplexTarget.setEnableParallelCoordination(duplexSource.isEnableParallelCoordination());
            duplexTarget.setEnableImmediateMatcherToolDispatch(
                    duplexSource.isEnableImmediateMatcherToolDispatch());
            duplexTarget.setAllowParallelSessionQueries(duplexSource.isAllowParallelSessionQueries());
        }
    }

    /**
     * 2c-β-4 tool schema bridge: a {@link DuplexAbilityManager} that
     * double-writes {@link ToolCard} adds — {@code super.add} lands the card
     * in the Java registry (java {@code listToolInfo}, java dispatch), and a
     * copy of the card's schema is forwarded to the Rust agent via
     * {@link JniDuplexReActAgent#addTool} so the Rust ReactLoop's
     * {@code list_tool_info} (merged with the rust shared inbox) surfaces it
     * to the LLM. The LLM queries the Rust manager, not this Java one, so
     * without the forward the LLM sees no tools. Workflow/Agent/Mcp adds are
     * not bridged (schema bridge only covers tools). Tool *instances* stay on
     * the Java {@code Runner.resourceMgr()}; dispatch bridge is a later cut.
     */
    static final class BridgingDuplexAbilityManager extends DuplexAbilityManager {

        private volatile JniDuplexReActAgent jniAgent;

        void setJniAgentSink(JniDuplexReActAgent jniAgent) {
            this.jniAgent = jniAgent;
        }

        /**
         * Phase-4: when rust sink is live, forward to {@link JniDuplexReActAgent#executeTools}
         * instead of the Java execute body (A2A RemoteA2aStreamBridge path).
         */
        @Override
        public java.util.List<AbilityManager.ToolExecutionEntry> execute(
                AgentCallbackContext ctx,
                Object toolCall,
                Session session,
                String tag) {
            JniDuplexReActAgent sink = this.jniAgent;
            if (sink != null) {
                List<AbilityManager.ToolExecutionEntry> viaRust =
                        tryExecuteViaRust(sink, toolCall, session, tag);
                if (viaRust != null) {
                    return viaRust;
                }
            }
            return super.execute(ctx, toolCall, session, tag);
        }

        @Override
        public AbilityManager.ToolExecutionEntry executeSingleToolCall(
                ToolCall toolCall, Session session, String tag) {
            return executeSingleToolCall(toolCall, session, tag, null);
        }

        @Override
        public AbilityManager.ToolExecutionEntry executeSingleToolCall(
                ToolCall toolCall,
                Session session,
                String tag,
                AgentCallbackContext ctx) {
            JniDuplexReActAgent sink = this.jniAgent;
            if (sink != null && toolCall != null) {
                List<AbilityManager.ToolExecutionEntry> viaRust =
                        tryExecuteViaRust(sink, toolCall, session, tag);
                if (viaRust != null && !viaRust.isEmpty()) {
                    return viaRust.get(0);
                }
            }
            return super.executeSingleToolCall(toolCall, session, tag, ctx);
        }

        /**
         * @return hydrated entries on success; empty list for empty toolCalls;
         *         {@code null} when caller should fall back to Java (or throw).
         */
        private List<AbilityManager.ToolExecutionEntry> tryExecuteViaRust(
                JniDuplexReActAgent sink,
                Object toolCall,
                Session session,
                String tag) {
            try {
                List<AbilityManager.ToolExecutionEntry> viaRust =
                        executeViaRust(sink, toolCall, session, tag);
                if (viaRust != null) {
                    return viaRust;
                }
                if (!isJavaLegacyFallbackEnabled(true)) {
                    throw ErrorHelper.buildError(
                            StatusCode.AGENT_CONTROLLER_RUNTIME_ERROR,
                            "error_msg",
                            "rust executeTools failed; java-legacy ability execute disabled. "
                                    + "Set -Dopenjiuwen.duplex.java_legacy=true to allow.");
                }
                Loggers.AGENT.warning(
                        "[duplex-runtime] runtime=java-legacy op=ability_execute "
                                + "reason=executeTools_failed_or_unparseable tag={}",
                        tag);
                return null;
            } catch (BaseError e) {
                throw e;
            } catch (RuntimeException e) {
                if (!isJavaLegacyFallbackEnabled(true)) {
                    throw ErrorHelper.buildError(
                            StatusCode.AGENT_CONTROLLER_RUNTIME_ERROR,
                            "error_msg",
                            "rust executeTools failed: " + e.getMessage());
                }
                Loggers.AGENT.warning(
                        "[duplex-runtime] runtime=java-legacy op=ability_execute "
                                + "reason=executeTools_exception:{} tag={}",
                        e.getMessage(), tag);
                return null;
            }
        }

        private static List<AbilityManager.ToolExecutionEntry> executeViaRust(
                JniDuplexReActAgent sink,
                Object toolCall,
                Session session,
                String tag) {
            List<ToolCall> toolCalls = collectToolCalls(toolCall);
            if (toolCalls.isEmpty()) {
                return List.of();
            }
            Map<String, Object> request = new LinkedHashMap<>();
            request.put("tool_calls", toolCalls);
            if (session != null && session.getSessionId() != null) {
                request.put("session_id", session.getSessionId());
            }
            if (tag != null) {
                request.put("tag", tag);
            }
            Loggers.AGENT.info(
                    "[duplex-runtime] runtime=rust op=ability_execute_tools tool_calls={} tag={}",
                    toolCalls.size(), tag);
            String resultJson = sink.executeTools(GSON.toJson(request));
            return hydrateToolExecutionEntries(resultJson);
        }

        private static List<ToolCall> collectToolCalls(Object toolCall) {
            List<ToolCall> result = new ArrayList<>();
            if (toolCall instanceof List<?> list) {
                for (Object item : list) {
                    if (item instanceof ToolCall tc) {
                        result.add(tc);
                    }
                }
            } else if (toolCall instanceof ToolCall tc) {
                result.add(tc);
            }
            return result;
        }

        /**
         * Parse rust {@code executeTools} JSON array into Java entries.
         * Returns {@code null} when the payload is an error envelope or unusable.
         */
        static List<AbilityManager.ToolExecutionEntry> hydrateToolExecutionEntries(String resultJson) {
            if (resultJson == null || resultJson.isBlank()) {
                return null;
            }
            JsonElement root;
            try {
                root = JsonParser.parseString(resultJson);
            } catch (RuntimeException e) {
                return null;
            }
            if (root.isJsonObject()) {
                JsonObject obj = root.getAsJsonObject();
                if (obj.has("result_type")
                        && "error".equals(String.valueOf(obj.get("result_type").getAsString()))) {
                    return null;
                }
                if (obj.has("code") && obj.has("message")) {
                    return null;
                }
            }
            if (!root.isJsonArray()) {
                return null;
            }
            JsonArray arr = root.getAsJsonArray();
            List<AbilityManager.ToolExecutionEntry> entries = new ArrayList<>(arr.size());
            for (JsonElement el : arr) {
                if (!el.isJsonObject()) {
                    continue;
                }
                JsonObject entry = el.getAsJsonObject();
                Object result = entry.has("result") && !entry.get("result").isJsonNull()
                        ? GSON.fromJson(entry.get("result"), Object.class)
                        : null;
                ToolMessage toolMessage = null;
                if (entry.has("tool_message") && entry.get("tool_message").isJsonObject()) {
                    JsonObject tmObj = entry.getAsJsonObject("tool_message");
                    toolMessage = new ToolMessage();
                    if (tmObj.has("role") && !tmObj.get("role").isJsonNull()) {
                        toolMessage.setRole(tmObj.get("role").getAsString());
                    } else {
                        toolMessage.setRole("tool");
                    }
                    if (tmObj.has("content") && !tmObj.get("content").isJsonNull()) {
                        toolMessage.setContent(GSON.fromJson(tmObj.get("content"), Object.class));
                    }
                    String toolCallId = null;
                    if (tmObj.has("tool_call_id") && !tmObj.get("tool_call_id").isJsonNull()) {
                        toolCallId = tmObj.get("tool_call_id").getAsString();
                    } else if (tmObj.has("toolCallId") && !tmObj.get("toolCallId").isJsonNull()) {
                        toolCallId = tmObj.get("toolCallId").getAsString();
                    }
                    if (toolCallId != null) {
                        toolMessage.setToolCallId(toolCallId);
                    }
                    if (tmObj.has("name") && !tmObj.get("name").isJsonNull()) {
                        toolMessage.setName(tmObj.get("name").getAsString());
                    }
                }
                entries.add(new AbilityManager.ToolExecutionEntry(result, toolMessage));
            }
            return entries;
        }

        @Override
        public AbilityManager.AddAbilityResult add(Object ability) {
            AbilityManager.AddAbilityResult result = super.add(ability);
            JniDuplexReActAgent sink = this.jniAgent;
            if (sink == null) {
                return result;
            }
            if (ability instanceof ToolCard tc) {
                forwardCard(sink, tc);
            } else if (ability instanceof McpServerConfig mcpConfig) {
                forwardMcpServerCards(sink, mcpConfig);
            } else if (ability instanceof List<?> list) {
                for (Object item : list) {
                    if (item instanceof ToolCard tc) {
                        forwardCard(sink, tc);
                    }
                }
            }
            return result;
        }

        // An McpServerConfig carries no cards itself; the java side expands it
        // at listToolInfo time by querying the already-registered server tools
        // from Runner.resourceMgr() (AbilityManager.appendMcpToolInfos). Mirror
        // that here: resolve the server's tool cards and forward each through
        // the existing ToolCard sink so the rust loop's list_tool_info sees
        // them. Registration order in McpToolRegistry (addMcpServer before
        // abilityManager.add) guarantees the tools are present by now.
        private void forwardMcpServerCards(JniDuplexReActAgent sink, McpServerConfig mcpConfig) {
            try {
                Object mcpTools = Runner.resourceMgr().getMcpTool(
                        null,
                        mcpConfig.getServerId(),
                        mcpConfig.getServerName(),
                        null,
                        TagMatchStrategy.ALL,
                        true
                );
                if (mcpTools instanceof List<?> toolList) {
                    for (Object toolObj : toolList) {
                        if (toolObj instanceof Tool tool && tool.getCard() != null) {
                            forwardCard(sink, tool.getCard());
                        }
                    }
                } else if (mcpTools instanceof Tool tool && tool.getCard() != null) {
                    forwardCard(sink, tool.getCard());
                }
            } catch (Throwable t) {
                // Same swallow-and-warn contract as forwardCard: the java-side
                // add already succeeded, a rust sink failure must not break it.
                Loggers.AGENT.warning("addTool (rust schema bridge, MCP expansion) failed for server "
                        + mcpConfig.getServerName() + ": " + t);
            }
        }

        private void forwardCard(JniDuplexReActAgent sink, ToolCard tc) {
            try {
                String cardJson = GSON.toJson(Map.of(
                        "id", tc.getId() != null ? tc.getId() : "",
                        "name", tc.getName() != null ? tc.getName() : "",
                        "description", tc.getDescription() != null ? tc.getDescription() : "",
                        "input_params", tc.getInputParams() != null ? tc.getInputParams() : Map.of()
                ));
                sink.addTool(cardJson);
            } catch (Throwable t) {
                // A rust-side failure (agent not found, serde mismatch) must
                // not break the java-side add — the card is already in the java
                // registry; just log and continue (mirrors registerCallback's
                // swallow-and-warn contract).
                Loggers.AGENT.warning("addTool (rust schema bridge) failed for tool "
                        + tc.getName() + ": " + t);
            }
        }
    }
}

