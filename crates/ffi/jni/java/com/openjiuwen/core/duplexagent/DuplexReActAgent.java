/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent;

import com.openjiuwen.core.controller.modules.TaskExecutor;
import com.openjiuwen.core.controller.modules.TaskExecutorDependencies;
import com.openjiuwen.core.duplexagent.matcher.TaskMatcher;
import com.openjiuwen.core.duplexagent.matcher.JniTaskMatcherAdapter;
import com.openjiuwen.core.duplexagent.matcher.JniDuplexTaskExecutorAdapter;
import com.openjiuwen.core.common.schema.BridgeMappers;

import com.fasterxml.jackson.databind.ObjectMapper;
import com.openjiuwen.core.common.exception.BaseError;
import com.openjiuwen.core.common.exception.ErrorHelper;
import com.openjiuwen.core.common.exception.ExceptionBoundary;
import com.openjiuwen.core.common.exception.StatusCode;
import com.openjiuwen.core.common.logging.Loggers;
import com.openjiuwen.core.context.ContextEngine;
import com.openjiuwen.core.context.schema.ContextEngineConfig;
import com.openjiuwen.core.duplexagent.base.DuplexControllerConfig;
import com.openjiuwen.core.controller.ControllerConfig;
import com.openjiuwen.core.duplexagent.react.ReactRuntimeConfig;
import com.openjiuwen.core.duplexagent.schema.InFlightSyntheticTaFormatter;
import com.openjiuwen.core.duplexagent.stream.DuplexStreamSupport;
import com.openjiuwen.core.controller.schema.ControllerOutput;
import com.openjiuwen.core.controller.schema.ControllerOutputConverter;
import com.openjiuwen.core.controller.schema.InputEvent;
import com.openjiuwen.core.runner.Runner;
import com.openjiuwen.core.session.AgentSessionApi;
import com.openjiuwen.core.session.TaskScopedAgentSessionApi;
import com.openjiuwen.core.session.Session;
import com.openjiuwen.core.session.stream.StreamMode;
import com.openjiuwen.core.singleagent.schema.AgentCard;
import com.openjiuwen.core.duplexagent.async.api.McpAsyncTaskContracts;

import java.lang.reflect.Method;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.Iterator;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import com.openjiuwen.core.singleagent.AbilityManager;
import com.openjiuwen.core.singleagent.BaseAgent;
import com.openjiuwen.core.singleagent.rail.AgentCallbackContext;
import com.openjiuwen.core.singleagent.rail.AgentCallbackEvent;
import com.openjiuwen.core.foundation.tool.ToolCard;
import com.openjiuwen.core.singleagent.rail.AgentRail;
import com.openjiuwen.jni.JniDuplexReActAgent;

import com.google.gson.Gson;
import com.google.gson.GsonBuilder;

import java.util.function.Consumer;
import java.util.function.Function;
import com.openjiuwen.core.duplexagent.async.api.McpAsyncTaskResultSink;

/**
 * ReAct controller agent with Matcher routing and rust react-loop task execution.
 */
public class DuplexReActAgent extends BaseAgent {

    private static final ObjectMapper MAPPER = new ObjectMapper();

    private static final Gson GSON = new GsonBuilder().disableHtmlEscaping().create();

    // 2c-β-4: bridging subclass double-writes tool-card schema — super (java
    // registry) + jniAgent.addTool (rust shared inbox) — so the rust ReactLoop's
    // list_tool_info sees the tool (the LLM queries the rust manager, not this
    // java one). jniAgent is injected after construction (setJniAgentSink) since
    // the field initializer runs before the ctor body assigns jniAgent.
    private final DuplexAbilityManager duplexAbilityManager = new DuplexAbilityManager();
    private ControllerConfig config;
    private final DuplexController controller;
    private final ContextEngine contextEngine;
    private final ReactRuntimeConfig runtimeConfig;
    /**
     * Rust-native agent handle. {@code null} only if {@code nativeCreate} failed
     * (invoke/stream then fail closed — no Java EQ fallback).
     */
    private final JniDuplexReActAgent jniAgent;

    /**
     * Built-in rails installed from {@link DuplexControllerConfig} ({@code railRole},
     * parallel-session, …). Cleared and reinstalled on each {@link #configure}.
     */
    private final List<AgentRail> autoDelegationRails = new ArrayList<>();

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
        this.contextEngine = new ContextEngine(engineConfig);
        applySharedBufferLockFlag();
        this.controller = new DuplexController();
        this.runtimeConfig = runtimeConfig;
        // Build the rust-native agent handle first so we can hollow the Java
        // orchestration stack when rust is live, and so configureMatchers /
        // addMatcher can double-write into the rust MatcherRegistry.
        this.jniAgent = buildRustAgent(card, runtimeConfig, contextEngineConfig);
        // Hollow controller: MatcherRegistry only (no Java EQ/scheduler).
        // DuplexController#init is final，构造期调用不会触发子类覆写。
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
        // 构造器里不调用 configureMatchers 这类可被子类覆写的钩子（G.OBJ.02）：
        // 子类字段在 super() 之后才赋值，构造期注册会漏配 matcher。注册统一由
        // configure(...) 在子类字段就绪后触发（见 configure()）。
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
            throw new IllegalStateException("buildRustAgent() requires a runtime config");
        }
        try {
            // The rust ctor takes (id, name, description, configJson). The
            // configJson carries the serde-able ReactRuntimeConfig fields under
            // their snake_case keys + an optional context_engine_config.
            java.util.Map<String, Object> blob = new java.util.LinkedHashMap<>();
            blob.put("react_config", BridgeMappers.SNAKE.convertValue(
                    runtimeConfig.getReactConfig(), java.util.Map.class));
            blob.put("system_prompt", runtimeConfig.getSystemPrompt());
            blob.put("background_completion_system_prompt",
                    runtimeConfig.getBackgroundCompletionSystemPrompt());
            blob.put("remote_delegation_progress_system_prompt",
                    runtimeConfig.getRemoteDelegationProgressSystemPrompt());
            blob.put("agent_id", runtimeConfig.getAgentId());
            blob.put("llm_streaming", runtimeConfig.isLlmStreaming());
            if (runtimeConfig.getContextProcessors() != null) {
                blob.put("context_processors", BridgeMappers.SNAKE.convertValue(
                        runtimeConfig.getContextProcessors(), Object.class));
            }
            if (runtimeConfig.getBackgroundCompletionPolicyMap() != null) {
                // Raw map passthrough — rust runtime_config parses the same nested
                // shape ({tool_exposure, max_iterations, result_delivery}).
                blob.put("background_completion_policy",
                        runtimeConfig.getBackgroundCompletionPolicyMap());
            }
            if (contextEngineConfig != null) {
                blob.put("context_engine_config", BridgeMappers.SNAKE.convertValue(
                        contextEngineConfig, Object.class));
            }
            String configJson = BridgeMappers.SNAKE.writeValueAsString(blob);
            JniDuplexReActAgent rust = new JniDuplexReActAgent(
                    card.getId(), card.getName(), card.getDescription(), configJson);
            // Bind this Java host so Rust U* publish uses Java
            // BackgroundCompletionQueryFormatter (SystemAgent 【后台委派完成】).
            Throwable bindFailure = ExceptionBoundary.attemptRun("rust.bindJavaHost",
                    () -> rust.bindJavaHost(this));
            if (bindFailure != null) {
                Loggers.AGENT.warning("DuplexReActAgent bindJavaHost failed: " + bindFailure.getMessage());
            }
            return rust;
        } catch (com.fasterxml.jackson.core.JsonProcessingException | IllegalStateException e) {
            Loggers.AGENT.warning("DuplexReActAgent rust-handle build failed, "
                    + "falling back to legacy java path: " + e.getMessage());
            throw new IllegalStateException("buildRustAgent() failed: " + e.getMessage(), e);
        }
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
    protected final void configureMatchers(DuplexController controller) {
    }

    protected final void addMatcher(TaskMatcher matcher) {
        // Java matcher registry removed — the rust MatcherRegistry is the sole
        // authority (JniTaskMatcherAdapter bridges back into this Java matcher).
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
        // Dual-write: rust react_task_executor publish_completion reads the
        // rust DuplexAbilityManager sink (JNI GlobalRef bridge).
        if (jniAgent != null) {
            try {
                jniAgent.setMcpAsyncTaskResultSink(sink);
            } catch (UnsatisfiedLinkError | RuntimeException e) {
                Loggers.AGENT.warning(
                        "[BARGE-ATTR] setMcpAsyncTaskResultSink rust dual-write failed: "
                                + e.getMessage());
            }
        }
    }

    public void setDelegateResumeHintTemplate(String template) {
        // The prompt config now lives in the rust ability manager (Java DTO removed);
        // the native pushes the template so McpInputRespRail builds the resume hint
        // with the demo-customized text.
        if (jniAgent != null) {
            jniAgent.setDelegateResumeHintTemplate(template);
        }
    }

    /**
     * Direct tool-batch execute (benchmark / demos). Same as
     * {@link DuplexAbilityManager#execute}.
     * <p>
     * Parity with agent-core-java-cockpit {@code DuplexReActAgent#executeTools}.
     */
    public List<AbilityManager.ToolExecutionEntry> executeTools(
            AgentCallbackContext ctx,
            Object toolCalls,
            Session session,
            String tag) {
        return duplexAbilityManager.execute(ctx, toolCalls, session, tag);
    }

    @Override
    public AbilityManager getAbilityManager() {
        return duplexAbilityManager;
    }

    public ReactRuntimeConfig getRuntimeConfig() {
        return runtimeConfig;
    }

    /** Package-private handle for duplexagent shells (publish thin shells). */
    JniDuplexReActAgent jniAgentHandle() {
        return jniAgent;
    }

    @Override
    public BaseAgent configure(Object config) {
        if (config instanceof ControllerConfig cc) {
            this.config = cc;
        } else if (config instanceof Map<?, ?> configMap) {
            this.config = mergeControllerConfig(configMap);
        }
        // 其余类型（null 或未知实现）沿用当前配置，不覆盖。
        controller.setConfig(this.config);
        applySharedBufferLockFlag();
        // Thin-shell dual-track: push the same config snapshot to the rust
        // agent so the rust DuplexControllerConfig (the live orchestration
        // config once invoke/stream are delegated) stays in sync with the java
        // snapshot getConfig() returns. Serialized snake_case to match the
        // rust serde keys. A failure here is non-fatal — the java controller
        // already has the config (the 2a live path), so just log + carry on.
        if (jniAgent != null) {
            Throwable configureFailure = ExceptionBoundary.attemptRun("rust.configure", () -> {
                Object snakeConfig = BridgeMappers.SNAKE.convertValue(this.config, Object.class);
                String configJson = BridgeMappers.SNAKE.writeValueAsString(snakeConfig);
                jniAgent.configure(configJson);
            });
            if (configureFailure != null) {
                Loggers.AGENT.warning(
                        "DuplexReActAgent rust-configure sync failed: " + configureFailure.getMessage());
            }
        }
        applyStandardDelegationRails();
        // 注册 matcher / task executor：构造期不能调用可覆写钩子（G.OBJ.02），
        // 所以统一在这里做。此时子类字段都已赋值（SystemAgent 的
        // enableCarControlMatcher 在 super() 之后设置），也能覆盖 late fields。
        // Registry replace-by-id，重复注册安全。
        configureMatchers(controller);
        configureMatchers();
        return this;
    }

    /** Resolve controller config and push the lock flag into context (no config object leak). */
    private void applySharedBufferLockFlag() {
        // No-op: the rust ContextEngine serializes the shared buffer with its
        // own engine Mutex (always locked). The Java flag + SessionLockedModelContext
        // wrapper were only reachable from the dead MatchContext.fromSession path;
        // ConcurrentContextEngine (deleted) was the only setter — nothing to set now.
    }

    /**
     * Reconcile built-in rails on {@link DuplexControllerConfig} changes.
     * All built-in rails live in the rust core; the JVM only unregisters its
     * own auto-registered (now always empty) set. Idempotent on reconfigure.
     * <p>
     * The host rail ({@code RemoteAgentDelegationRail}) is now sunk into the rust core
     * (before/after tool call run inside {@code run_single_tool_call}); rust mirrors its
     * writes back to the JVM live store / pending fallback so JVM demo rails keep
     * reading current data. The JVM host rail must NOT be registered here — it would
     * double-execute the same logic.
     */
    private void applyStandardDelegationRails() {
        // 内置 delegation rail 全部由 rust core 安装，JVM 侧不再注册任何 rail，
        // 这里只清理本进程先前自动注册过的集合。
        for (AgentRail rail : autoDelegationRails) {
            unregisterRail(rail);
        }
        autoDelegationRails.clear();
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
     * (this Java {@code DuplexReActAgent}), so delegation rails reach
     * {@code ctx.getAgent().getDuplexController()}.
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
        bridgeRailTools(rail);
        return this;
    }

    /**
     * Add a rail's carried {@link ToolCard}s to the duplex ability manager.
     *
     * <p>{@link DuplexAbilityManager#add(Object)} already double-writes tool
     * cards into the Rust agent ({@code jniAgent.addTool}), so one call both
     * keeps the Java registry in parity with the pure-Java kernel and makes the
     * tools visible to the Rust loop. Unlike the single-agent path there is no
     * {@code addCallbackTool} on {@code JniDuplexReActAgent}, so rail-carried
     * cards are metadata-only here unless an executable instance is registered
     * elsewhere.</p>
     */
    private void bridgeRailTools(AgentRail rail) {
        List<ToolCard> cards = rail.getTools();
        if (cards == null || cards.isEmpty()) {
            return;
        }
        for (ToolCard card : cards) {
            if (card == null) {
                continue;
            }
            try {
                getAbilityManager().add(card);
            } catch (IllegalStateException e) {
                Loggers.AGENT.warning("registerRail: duplex abilityManager.add failed for rail tool '"
                        + railToolKey(card) + "': " + e.getMessage());
            }
        }
    }

    /**
     * Unregister a rail and drop its carried tools from both the Java ability
     * manager and the Rust agent's shared card inbox ({@code removeTool}), so
     * the LLM's tool list stops advertising them.
     */
    @Override
    public BaseAgent unregisterRail(AgentRail rail) {
        List<ToolCard> cards = rail != null ? rail.getTools() : null;
        if (cards != null) {
            for (ToolCard card : cards) {
                if (card != null) {
                    dropRailTool(card);
                }
            }
        }
        super.unregisterRail(rail);
        return this;
    }

    /**
     * 从 Java ability manager 与 Rust 侧卡片收件箱两层注册表中摘掉单个 rail 工具。
     *
     * @param card 待摘除的工具卡片
     */
    private void dropRailTool(ToolCard card) {
        String key = railToolKey(card);
        try {
            getAbilityManager().remove(key);
        } catch (IllegalStateException e) {
            Loggers.AGENT.warning("unregisterRail: duplex abilityManager.remove failed for '"
                    + key + "': " + e.getMessage());
        }
        if (jniAgent != null) {
            try {
                jniAgent.removeTool(key);
            } catch (UnsatisfiedLinkError | RuntimeException e) {
                Loggers.AGENT.warning("unregisterRail: rust removeTool failed for '"
                        + key + "': " + e.getMessage());
            }
        }
    }

    /** Ability-manager key: name when present, else id (matches AbilityManager). */
    private static String railToolKey(ToolCard card) {
        return (card.getName() == null || card.getName().isBlank()) ? card.getId() : card.getName();
    }

    public DuplexController getController() {
        return controller;
    }

    public DuplexController getDuplexController() {
        return controller;
    }

    public InFlightSyntheticTaFormatter getInFlightSyntheticTaFormatter() {
        if (runtimeConfig != null && runtimeConfig.getInFlightSyntheticTaFormatter() != null) {
            return runtimeConfig.getInFlightSyntheticTaFormatter();
        }
        return InFlightSyntheticTaFormatter.DEFAULT;
    }

    public ContextEngine getContextEngine() {
        return contextEngine;
    }

    /**
     * 返回底层 JNI 句柄（诊断与测试用，可能为 null）。
     *
     * <p>暴露句柄便于调用方做原生资源清理或实例识别，测试无需再反射私有字段。
     *
     * @return JNI 句柄
     */
    public JniDuplexReActAgent nativeHandle() {
        return jniAgent;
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
            throw com.openjiuwen.core.common.exception.ErrorHelper.buildError(com.openjiuwen.core.common.exception.StatusCode.ERROR,
                    this.getClass().getSimpleName() + " has no controller, " + "subclass should create controller before invocation", null, null, java.util.Map.of());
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
            Object rustResult = invokeViaRust(inputs, session).orElse(null);
            if (rustResult != null) {
                return rustResult;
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
        } catch (IllegalStateException e) {
            Loggers.AGENT.error("DuplexReActAgent invoke error: " + e.getMessage());
            throw ErrorHelper.buildError(
                    StatusCode.AGENT_CONTROLLER_RUNTIME_ERROR,
                    "error_msg", e.getMessage()
            );
        }
    }

    /** 走 Rust 侧 invoke；结果不可用或调用失败时返回 empty，交回 Java 兜底路径。 */
    private java.util.Optional<Object> invokeViaRust(Object inputs, Session session) {
        return ExceptionBoundary.recover("duplex.invoke(rust)", t -> {
            if (t instanceof BaseError be) {
                throw be;
            }
            refuseOrAllowJavaLegacy("invoke", "rust_invoke_failed: " + t.getMessage());
            return java.util.Optional.empty();
        }, () -> {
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
                return java.util.Optional.of(result);
            }
            refuseOrAllowJavaLegacy("invoke", "unparseable_rust_result");
            return java.util.Optional.empty();
        });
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
        // Carry session-scoped deviceId into the rust stream/invoke JSON so
        // stream_via_controller can seed AgentSessionApi env (DemoRemoteAgentArgsRail
        // / A2A metadata). Pure-Java EQ keeps the Java session; JNI creates a
        // fresh Rust session that otherwise loses SystemAgentSession envs.
        if (session instanceof AgentSessionApi agentSession) {
            Object existing = inputsMap.get("deviceId");
            boolean blank = existing == null || String.valueOf(existing).isBlank();
            if (blank) {
                Object deviceId = agentSession.getEnv("deviceId", "");
                if (deviceId != null && !String.valueOf(deviceId).isBlank()) {
                    inputsMap.put("deviceId", String.valueOf(deviceId));
                }
            }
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
    public static boolean isJavaLegacyFallbackEnabled(boolean rustLive) {
        if (!rustLive) {
            return true;
        }
        String configured = System.getProperty("openjiuwen.duplex.java_legacy");
        if (configured == null || configured.isBlank()) {
            configured = System.getenv("OPENJIUWEN_DUPLEX_JAVA_LEGACY");
        }
        return configured != null && !configured.isBlank() && Boolean.parseBoolean(configured);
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
            return new LinkedHashMap<>();
        }
        try {
            Object parsed = GSON.fromJson(resultJson, Object.class);
            if (parsed instanceof Map<?, ?> map) {
                return (java.util.Map<String, Object>) map;
            }
        } catch (IllegalStateException ignored) {
            // Fall back to the legacy java path.
        }
        return new LinkedHashMap<>();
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
            throw com.openjiuwen.core.common.exception.ErrorHelper.buildError(com.openjiuwen.core.common.exception.StatusCode.ERROR,
                    this.getClass().getSimpleName() + " has no controller", null, null, java.util.Map.of());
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
        Iterator<Object> viaRust = streamViaRust(inputs, session).orElse(null);
        if (viaRust != null) {
            return viaRust;
        } else {
            Loggers.AGENT.warning(
                    "[duplex-runtime] runtime=java-legacy op=stream agentId={} reason=jni_agent_null",
                    getCard() != null ? getCard().getId() : "?");
        }

        InputEvent inputEvent = buildInputEvent(inputs);

        return ExceptionBoundary.recover("controller.stream", t -> {
            if (t instanceof BaseError be) {
                throw be;
            }
            Loggers.AGENT.error("DuplexReActAgent stream error: " + t.getMessage());
            throw ErrorHelper.buildError(
                    StatusCode.AGENT_CONTROLLER_RUNTIME_ERROR,
                    "error_msg", t.getMessage()
            );
        }, () -> {
            AgentSessionApi agentSession = toAgentSession(session);
            return controller.stream(inputEvent, agentSession, streamModes);
        });
    }

    /** 构造输入事件，并把 deferred-A2A task id 带进 metadata。 */
    private static InputEvent buildInputEvent(Object inputs) {
        InputEvent inputEvent = InputEvent.fromUserInput(inputs);
        if (!(inputs instanceof Map<?, ?> inputMap)) {
            return inputEvent;
        }
        Object deferredA2aTaskId = inputMap.get(McpAsyncTaskContracts.METADATA_EVENT_DEFERRED_A2A_TASK_ID);
        if (deferredA2aTaskId == null || String.valueOf(deferredA2aTaskId).isBlank()) {
            return inputEvent;
        }
        if (inputEvent.getMetadata() == null) {
            inputEvent.setMetadata(new java.util.HashMap<>());
        }
        inputEvent.getMetadata().put(
                McpAsyncTaskContracts.METADATA_EVENT_DEFERRED_A2A_TASK_ID,
                String.valueOf(deferredA2aTaskId));
        return inputEvent;
    }


    /** 走 rust 控制器的流式路径；不可用时返回 empty 交给 Java 兜底。 */
    private java.util.Optional<Iterator<Object>> streamViaRust(Object inputs, Session session) {
        if (jniAgent == null) {
            return java.util.Optional.empty();
        }
        return ExceptionBoundary.recover("duplex.stream(rust)", t -> {
            if (t instanceof BaseError be) {
                throw be;
            }
            refuseOrAllowJavaLegacy("stream", "rust_stream_failed: " + t.getMessage());
            return java.util.Optional.empty();
        }, () -> streamRustChunks(inputs, session));
    }

    /**
     * 依次尝试 rust 的两种流式入口：回调真流式优先，collect-all 兜底。
     *
     * @param inputs  调用方输入
     * @param session 当前会话
     * @return 分片迭代器；两条路径都不可用时为 empty
     */
    private java.util.Optional<Iterator<Object>> streamRustChunks(Object inputs, Session session) {
        java.util.Map<String, Object> inputsMap = toInputsMap(inputs, session);
        stampDeferredA2aTaskId(inputs, inputsMap);
        String inputsJson = GSON.toJson(inputsMap);
        String conversationId = inputsMap.get("conversation_id") != null
                ? String.valueOf(inputsMap.get("conversation_id"))
                : session.getSessionId();

        // 1) True streaming via callback → queue-backed Iterator.
        java.util.Optional<Iterator<Object>> streamed =
                streamViaCallback(inputsJson, conversationId);
        if (streamed.isPresent()) {
            Loggers.AGENT.info(
                    "[duplex-runtime] runtime=rust op=streamCb agentId={}",
                    getCard() != null ? getCard().getId() : "?");
            return streamed;
        }

        // 2) Collect-all fallback.
        String chunksJson = jniAgent.stream(inputsJson, conversationId);
        java.util.Optional<Iterator<Object>> rustChunks = parseStreamChunks(chunksJson);
        if (rustChunks.isPresent()) {
            Loggers.AGENT.info(
                    "[duplex-runtime] runtime=rust op=stream_collect agentId={}",
                    getCard() != null ? getCard().getId() : "?");
            return rustChunks;
        }
        refuseOrAllowJavaLegacy("stream", "unparseable_rust_chunks");
        return java.util.Optional.empty();
    }

    /**
     * 把 inputs 上携带的 deferred-A2A task id 透传到发往 rust 的输入映射。
     *
     * <p>rust 侧会把它盖到 input-event metadata 上，所以纯
     * query/conversation_id 的输入就够了，这里只补这一个键。
     *
     * @param inputs    调用方输入
     * @param inputsMap 已构造好的 rust 输入映射，命中时被就地补键
     */
    private static void stampDeferredA2aTaskId(Object inputs, java.util.Map<String, Object> inputsMap) {
        if (!(inputs instanceof Map<?, ?> rawMap)) {
            return;
        }
        Object deferred = rawMap.get(McpAsyncTaskContracts.METADATA_EVENT_DEFERRED_A2A_TASK_ID);
        if (deferred != null && !String.valueOf(deferred).isBlank()) {
            inputsMap.put(McpAsyncTaskContracts.METADATA_EVENT_DEFERRED_A2A_TASK_ID,
                    String.valueOf(deferred));
        }
    }


    /**
     * True streaming via rust {@code streamCb} — see {@link DuplexStreamSupport#streamViaCallback}.
     *
     * @return the chunk iterator；{@link java.util.Optional#empty()} 表示 rust 侧不可用，交给 Java 兜底
     */
    private java.util.Optional<Iterator<Object>> streamViaCallback(String inputsJson, String conversationId) {
        String agentId = getCard() != null ? getCard().getId() : "unknown";
        return DuplexStreamSupport.streamViaCallback(
                jniAgent, GSON, inputsJson, conversationId, agentId);
    }

    /**
     * Parse rust collect-all stream JSON into hydrated chunks (or throw on error envelope).
     *
     * @return 解析出的 chunk 迭代器；{@link java.util.Optional#empty()} 表示不是 chunk 数组，交给 Java 兜底
     */
    @SuppressWarnings("unchecked")
    private java.util.Optional<Iterator<Object>> parseStreamChunks(String chunksJson) {
        if (chunksJson == null || chunksJson.isBlank()) {
            throw new IllegalStateException("parseStreamChunks() requires a non-empty chunks JSON");
        }
        return ExceptionBoundary.recover("duplex.parseStreamChunks", t -> {
            if (t instanceof BaseError be) {
                throw be;
            }
            // Fall back to the legacy java path.
            return java.util.Optional.<Iterator<Object>>empty();
        }, () -> {
            Object parsed = GSON.fromJson(chunksJson, Object.class);
            if (parsed instanceof List<?>) {
                return java.util.Optional.of(
                        DuplexStreamSupport.parseStreamChunks(GSON, chunksJson).iterator());
            }
            if (parsed instanceof Map<?, ?> map
                    && isRustError((Map<String, Object>) map)) {
                throw ErrorHelper.buildError(
                        StatusCode.AGENT_CONTROLLER_RUNTIME_ERROR,
                        "error_msg", String.valueOf(map.get("message")));
            }
            return java.util.Optional.<Iterator<Object>>empty();
        });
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
            // Property names come from the public setters rather than
            // java.beans.Introspector, which does not exist on Android. The set is
            // the same one Introspector reports for this class: every writable
            // property here (own and inherited) has a matching getter.
            Map<String, Method> setters = new HashMap<>();
            for (Method method : DuplexControllerConfig.class.getMethods()) {
                String name = method.getName();
                if (name.length() > 3 && name.startsWith("set") && method.getParameterCount() == 1) {
                    setters.put(decapitalize(name.substring(3)), method);
                }
            }

            for (Map.Entry<?, ?> entry : configMap.entrySet()) {
                String propertyName = String.valueOf(entry.getKey());
                Method setter = setters.get(propertyName);
                if (setter == null) {
                    Loggers.AGENT.warning("Ignoring unknown ControllerConfig property: " + propertyName);
                    continue;
                }

                Object convertedValue =
                        MAPPER.convertValue(entry.getValue(), setter.getParameterTypes()[0]);
                setter.invoke(merged, convertedValue);
            }
        } catch (IllegalArgumentException e) {
            throw e;
        } catch (ReflectiveOperationException e) {
            throw new IllegalArgumentException("Failed to merge ControllerConfig from map", e);
        }

        return merged;
    }

    /**
     * Bean property name for a setter, per {@code java.beans.Introspector.decapitalize}:
     * lower-case the first character unless the first two are both upper-case.
     * Reimplemented locally because {@code java.beans.Introspector} is absent on Android.
     */
    private static String decapitalize(String name) {
        if (name.isEmpty()) {
            return name;
        }
        if (name.length() > 1
                && Character.isUpperCase(name.charAt(0))
                && Character.isUpperCase(name.charAt(1))) {
            return name;
        }
        return Character.toLowerCase(name.charAt(0)) + name.substring(1);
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
}
