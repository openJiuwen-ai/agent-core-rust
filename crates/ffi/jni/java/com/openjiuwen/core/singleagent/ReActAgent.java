/*
 * agent-core-rust — API compatible with agent-core-java (0.1.12)
 */

package com.openjiuwen.core.singleagent;

import com.google.gson.Gson;
import com.google.gson.GsonBuilder;
import com.openjiuwen.core.common.exception.ExceptionBoundary;
import com.openjiuwen.core.foundation.tool.Tool;
import com.openjiuwen.core.foundation.tool.ToolCard;
import com.openjiuwen.core.session.Session;
import com.openjiuwen.core.session.stream.StreamMode;
import com.openjiuwen.core.singleagent.agents.ReActAgentConfig;
import com.openjiuwen.core.singleagent.rail.NativeRailBinding;
import com.openjiuwen.core.singleagent.schema.AgentCard;
import com.openjiuwen.jni.JniReActAgent;
import com.openjiuwen.jni.JniStreamCallback;

import java.util.ArrayList;
import java.util.Iterator;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.NoSuchElementException;
import java.util.concurrent.LinkedBlockingQueue;
import java.util.concurrent.atomic.AtomicBoolean;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;
/**
 * Top-level ReActAgent mirroring agent-core-java's
 * {@code com.openjiuwen.core.singleagent.ReActAgent}.
 *
 * <p>This class wraps the Rust-backed {@link JniReActAgent} and provides
 * the exact same API surface as agent-core-java's ReActAgent, so
 * jiuwen_sa_java can swap the dependency with zero code changes.</p>
 *
 * <p>Key API compatibility points:</p>
 * <ul>
 *   <li>{@code ReActAgent(AgentCard)} — constructor</li>
 *   <li>{@code configure(ReActAgentConfig)} — config with chainable methods</li>
 *   <li>{@code invoke(Map, Map)} — non-streaming invoke</li>
 *   <li>{@code stream(Map, Map, List)} - streaming via Iterator&lt;Object&gt;</li>
 *   <li>{@code getCard()} — returns the AgentCard</li>
 *   <li>{@code getAbilityManager()} — returns AbilityManager for tool metadata</li>
 * </ul>
 */
public class ReActAgent extends com.openjiuwen.core.singleagent.agents.ReActAgent {
    private static final Logger LOG = LoggerFactory.getLogger(ReActAgent.class);
    private static final Gson GSON = new GsonBuilder().disableHtmlEscaping().create();

    private final JniReActAgent jniAgent;
    private final AbilityManager abilityManager;
    private final AgentCard card;
    private boolean destroyed;
    private boolean destroying;
    /** All attempted registrations, including plain rails with no native hooks. */
    private final List<com.openjiuwen.core.singleagent.rail.AgentRail> registeredRails = new ArrayList<>();
    /**
     * Rust-side rail keys produced by {@code registerRail} (one per bridged
     * hook), so {@code unregisterRail} can actually stop them. The Rust agent
     * owns the rails after registration; the key is the only handle left.
     */
    private final Map<com.openjiuwen.core.singleagent.rail.AgentRail, List<Long>> railBridgeKeys =
            new java.util.IdentityHashMap<>();
    /** Rails that own an opaque native attachment, keyed by Java rail identity. */
    private final Map<com.openjiuwen.core.singleagent.rail.AgentRail, NativeRailBinding> railBindings =
            new java.util.IdentityHashMap<>();

    /**
     * Create a ReActAgent with the given card metadata.
     * <p>Mirrors agent-core-java's {@code ReActAgent(AgentCard)}.</p>
     */
    public ReActAgent(AgentCard card) {
        super(card);
        this.card = card;
        this.abilityManager = new AbilityManager();
        this.jniAgent = new JniReActAgent(card.getId(), card.getName(), card.getDescription());
    }

    /**
     * Apply a ReActAgentConfig.
     * <p>Mirrors agent-core-java's {@code BaseAgent.configure(Object)}.</p>
     *
     * @param configObj config object, must be ReActAgentConfig
     * @return this agent instance
     */
    @Override
    public com.openjiuwen.core.singleagent.BaseAgent configure(Object configObj) {
        if (!(configObj instanceof ReActAgentConfig newConfig)) {
            throw new IllegalArgumentException("Expected ReActAgentConfig, got: "
                    + (configObj != null ? configObj.getClass().getName() : "null"));
        }
        // this.config 只在 configure 内用于序列化，不需要保留为字段（避免「私有字段仅作局部变量」告警）。
        // Translate to JNI JSON and configure the Rust agent. Serialized via the
        // shared SNAKE_CASE mapper (class-2 → class-1 unification): the POJO's
        // lazy model-client getter materializes the config, and the nested POJOs
        // serialize with rust-default-equivalent values (verified key-by-key vs
        // the former hand-written toConfigMap).
        String configJson;
        try {
            configJson = com.openjiuwen.core.common.schema.BridgeMappers.SNAKE.writeValueAsString(newConfig);
        } catch (com.fasterxml.jackson.core.JsonProcessingException e) {
            throw new IllegalStateException("Failed to serialize ReActAgentConfig", e);
        }
        jniAgent.configure(configJson);
        // Build the SkillUtil from the config's sysOperationId so the
        // SkillManager exists before SkillRegistrar.attach scans the skills dir.
        lazyInitSkill(newConfig.getSysOperationId());
        return this;
    }

    /**
     * Run the agent in non-streaming mode.
     * <p>Mirrors agent-core-java's {@code BaseAgent.invoke(Object, Session)}.</p>
     *
     * @param inputs invoke inputs (Map with "query" and optional "conversation_id");
     *                other fields are passed through to registered rails
     * @param session null (not used in agent-core-rust)
     * @return invoke result (Map with "output" and "result_type")
     */
    @Override
    public Object invoke(Object inputs, Session session) {
        Map<String, Object> inputsMap;
        if (inputs instanceof Map) {
            inputsMap = (Map<String, Object>) inputs;
        } else {
            throw new IllegalArgumentException("inputs must be a Map with 'query'");
        }

        // Register tools with the Rust agent before invocation
        registerToolsWithJni();

        String inputsJson = GSON.toJson(inputsMap);
        String conversationId = inputsMap.get("conversation_id") != null
                ? String.valueOf(inputsMap.get("conversation_id")) : null;
        String resultJson = jniAgent.invoke(inputsJson, conversationId);

        // Parse result JSON back to Map
        try {
            return GSON.fromJson(resultJson, Map.class);
        } catch (com.google.gson.JsonSyntaxException e) {
            return Map.of("output", resultJson, "result_type", "answer");
        }
    }

    /**
     * Stream execution (output iterator).
     * <p>Mirrors agent-core-java's {@code BaseAgent.stream(Object, Session, List)}.</p>
     *
     * <p>Emits raw Rust chunks as {@code Map<String,Object>} of shape
     * {@code {type, payload}}, where {@code payload} is the Rust
     * {@code OutputSchema.payload} JSON delivered verbatim by the stream callback.
     * agent-core-java's fine-grained {@code AgentStreamEvent} adaptation is owned
     * by the cockpit layer (which has its own {@code AgentStreamEvent} type); this
     * core mirror stays a thin relay and does not construct cockpit stream events.</p>
     *
     * @param inputs invoke inputs (Map with "query" and optional "conversation_id");
     *                other fields are passed through to registered rails
     * @param session null (not used in agent-core-rust)
     * @param streamModes stream modes (ignored - Rust controls chunking)
     * @return iterator over raw chunk maps of shape {type, payload}
     */
    @Override
    public Iterator<Object> stream(Object inputs, Session session, List<StreamMode> streamModes) {
        Map<String, Object> inputsMap;
        if (inputs instanceof Map) {
            inputsMap = (Map<String, Object>) inputs;
        } else {
            throw new IllegalArgumentException("inputs must be a Map with 'query'");
        }

        // Register tools with the Rust agent before streaming
        registerToolsWithJni();

        // Relay each Rust OutputSchema chunk verbatim as {type, payload}.
        LinkedBlockingQueue<Object> chunkQueue = new LinkedBlockingQueue<>();

        JniStreamCallback cb = (type, payloadJson) -> {
            try {
                Map<String, Object> raw = GSON.fromJson(payloadJson, Map.class);
                if (raw == null) raw = Map.of();
                Map<String, Object> chunk = new LinkedHashMap<>();
                chunk.put("type", type);
                chunk.put("payload", raw);
                chunkQueue.put(chunk);
            } catch (InterruptedException e) {
                LOG.error("stream chunk enqueue interrupted: " + e.getMessage());
            } catch (com.google.gson.JsonSyntaxException e) {
                // Swallow parse errors to avoid breaking the stream
                LOG.error("stream parse error: " + e.getMessage());
            }
        };

        String inputsJson = GSON.toJson(inputsMap);
        String conversationId = inputsMap.get("conversation_id") != null
                ? String.valueOf(inputsMap.get("conversation_id")) : null;
        AtomicBoolean completed = new AtomicBoolean(false);
        final Object streamEnd = new Object();

        // Run the streaming in a background thread
        startStreamThread(inputsJson, conversationId, cb, chunkQueue, completed, streamEnd);

        // Return an iterator that pulls from the queue
        return chunkQueueIterator(chunkQueue, completed, streamEnd);
    }

    /** 队列迭代器：把 chunk 队列包成阻塞 Iterator；取到哨兵且已完成即结束。 */
    private static Iterator<Object> chunkQueueIterator(LinkedBlockingQueue<Object> chunkQueue,
            AtomicBoolean completed, Object streamEnd) {
        return new Iterator<Object>() {
            private Object nextChunk = null;
            private boolean done = false;

            @Override
            public boolean hasNext() {
                if (done) return false;
                if (nextChunk != null) return true;
                boolean available;
                try {
                    nextChunk = chunkQueue.take();
                    available = !(nextChunk == streamEnd && completed.get());
                } catch (InterruptedException e) {
                    Thread.currentThread().interrupt();
                    available = false;
                }
                if (!available) {
                    done = true;
                }
                return available;
            }

            @Override
            public Object next() {
                if (!hasNext()) throw new NoSuchElementException();
                Object chunk = nextChunk;
                nextChunk = null;
                return chunk;
            }
        };
    }


    /** 后台线程驱动 native 流式回调；结束时推哨兵解除 iterator 的阻塞。 */
    private void startStreamThread(String inputsJson, String conversationId, JniStreamCallback cb,
            LinkedBlockingQueue<Object> chunkQueue, AtomicBoolean completed, Object streamEnd) {
        java.util.concurrent.CompletableFuture.runAsync(() -> {
            try {
                ExceptionBoundary.recoverRun("streamCb",
                        t -> LOG.error("streamCb error: " + t.getMessage()),
                        () -> jniAgent.streamCb(inputsJson, conversationId, cb));
            } finally {
                completed.set(true);
                // Push a sentinel to unblock the iterator's take()
                try {
                    chunkQueue.put(streamEnd);
                } catch (InterruptedException interrupted) {
                    // 流关闭时线程被中断：恢复中断标志以保留取消语义，仅记一条 debug。
                    Thread.currentThread().interrupt();
                    LOG.debug("stream sentinel enqueue interrupted: " + interrupted.getMessage());
                }
            }
        });
    }


    /**
     * Register all tools from Runner.resourceMgr() and ability_manager
     * with the JNI Rust agent before invocation/streaming.
     *
     * <p>In agent-core-java, tools are registered in two places:</p>
     * <ul>
     *   <li>{@code Runner.resourceMgr().addTool(tool, tag)} — stores the tool instance</li>
     *   <li>{@code agent.getAbilityManager().add(card)} — stores the card metadata</li>
     * </ul>
     *
     * <p>For agent-core-rust, we need to push each tool's card to the Rust
     * agent via {@code jniAgent.addCallbackTool()} for tools that have a
     * Java-side function, or {@code jniAgent.addTool()} for pure metadata.</p>
     */
    /**
     * Track which tool ids have already been pushed to the JNI Rust agent,
     * so we don't re-register on every invoke/stream call.
     */
    private final java.util.Set<String> jniRegisteredToolIds = java.util.Collections.newSetFromMap(new java.util.concurrent.ConcurrentHashMap<>());

    private void registerToolsWithJni() {
        // jiuwen_sa_java registers tools into Runner.resourceMgr() and the
        // Java-side AbilityManager — but the Rust ReActAgent has its own
        // ability_manager that knows nothing about them.  Before each
        // invoke/stream, pull all tools from the global ResourceMgr and push
        // any new ones to the JNI Rust agent via addCallbackTool/addTool so
        // the LLM can see them and the Rust side can execute them.
        java.util.List<Tool> tools = com.openjiuwen.core.runner.Runner.resourceMgr().listTools();
        for (Tool tool : tools) {
            String toolId = tool.getCard().getId();
            if (toolId == null || toolId.isEmpty() || jniRegisteredToolIds.contains(toolId)) {
                continue;
            }
            registerToolWithJni(tool);
            jniRegisteredToolIds.add(toolId);
        }
    }

    /**
     * Push a single tool's card + Java callable to the JNI Rust agent.
     *
     * <p>Both {@code LocalFunction} tools and harness tools ({@code CodeTool}/
     * {@code ReadFileTool}/{@code SkillTool} — subclasses of {@code AbstractHarnessTool})
     * have a Java-side executable, so they all go through {@code addCallbackTool}
     * (wrapped as a {@link com.openjiuwen.jni.JniToolCallback}). Pure-metadata
     * cards (no Java callable) would use {@code addTool}, but jiuwen_sa_java
     * has none of those — every registered Tool subclass is executable.</p>
     */
    private void registerToolWithJni(Tool tool) {
        String cardJson = cardJsonFor(tool);
        jniAgent.addCallbackTool(toJniCallback(tool), cardJson);
    }

    /**
     * Build the JSON card descriptor the Rust {@code addCallbackTool} expects.
     */
    private String cardJsonFor(Tool tool) {
        ToolCard cardObj = tool.getCard();
        return GSON.toJson(Map.of(
                "id", cardObj.getId(),
                "name", cardObj.getName(),
                "description", cardObj.getDescription(),
                "input_params", cardObj.getInputParams()
        ));
    }

    /**
     * Wrap any {@link Tool}'s {@code invoke(Map, Map)} as a JNI callback so the
     * Rust ReAct loop can execute it when the LLM calls this tool.
     *
     * <p>{@code LocalFunction} keeps a fast path (call the wrapped func directly);
     * all other {@code Tool} subclasses ({@code AbstractHarnessTool} subclasses,
     * {@code McpTool}, etc.) go through {@code tool.invoke(inputs, Map.of())}.
     * The result is serialized to JSON — Maps/scalars are passed through, other
     * objects (e.g. {@code ToolOutput}) are serialized field-by-field via Gson.</p>
     */
    private com.openjiuwen.jni.JniToolCallback toJniCallback(Tool tool) {
        if (tool instanceof com.openjiuwen.core.foundation.tool.function.LocalFunction localFunc) {
            return inputsJson -> ExceptionBoundary.recover("localFunction.apply", ReActAgent::toolFailureJson,
                    () -> {
                        @SuppressWarnings("unchecked")
                        Map<String, Object> inputs = GSON.fromJson(inputsJson, Map.class);
                        Object result = localFunc.getFunc().apply(inputs);
                        return resultToJson(result);
                    });
        }
        // Generic Tool (AbstractHarnessTool / McpTool / ...) — call invoke().
        return inputsJson -> ExceptionBoundary.recover("tool.invoke", ReActAgent::toolFailureJson,
                () -> {
                    @SuppressWarnings("unchecked")
                    Map<String, Object> inputs = GSON.fromJson(inputsJson, Map.class);
                    Object result = tool.invoke(inputs, Map.of());
                    return resultToJson(result);
                });
    }

    /** JNI 回调失败时返回 {@code {"error": msg}}，由 Rust 侧作为工具结果回灌给模型。 */
    private static String toolFailureJson(Throwable t) {
        return GSON.toJson(Map.of("error", t.getMessage() != null ? t.getMessage() : t.toString()));
    }

    /**
     * Serialize a tool result to JSON. {@code Map}s pass through (so tools that
     * return {@code Map{"output":..}} or {@code Map{"error":..}} keep their shape,
     * which the Rust side checks for {@code "error"}). Other POJOs (e.g.
     * {@code ToolOutput}) are serialized by Gson, exposing their fields so the
     * LLM sees {@code success}/{@code data}/{@code error}.
     */
    private String resultToJson(Object result) {
        if (result instanceof Map) {
            return GSON.toJson(result);
        }
        if (result == null) {
            return "{}";
        }
        // ToolOutput / other POJOs — serialize the whole object so its fields
        // (success/data/error) are visible to the LLM.
        return GSON.toJson(result);
    }

    /**
     * Register a tool instance with this agent.
     *
     * <p>This mirrors how jiuwen_sa_java registers tools:</p>
     * <pre>
     *   Runner.resourceMgr().addTool(tool, agent.getCard().getId());
     *   agent.getAbilityManager().add(tool.getCard());
     * </pre>
     *
     * <p>For agent-core-rust, we:</p>
     * <ul>
     *   <li>Store the tool instance in Runner.resourceMgr (for later lookup)</li>
     *   <li>Store the card metadata in AbilityManager</li>
     *   <li>Register the tool with the JNI Rust agent</li>
     * </ul>
     */
    public void registerTool(Tool tool) {
        // Store in global resource manager; 重复注册视为无害，失败不阻断后续注册。
        ExceptionBoundary.recoverRun("resourceMgr.addTool", t -> { }, () ->
                com.openjiuwen.core.runner.Runner.resourceMgr().addTool(tool, card.getId()));
        // Store card in ability manager
        abilityManager.add(tool.getCard());

        // Register with JNI agent — all Tool subclasses have a Java callable
        // (LocalFunction fast path; AbstractHarnessTool/McpTool via invoke()).
        jniAgent.addCallbackTool(toJniCallback(tool), cardJsonFor(tool));
    }

    /**
     * Wait until asynchronous work submitted by registered rails has completed.
     *
     * <p>This is a generic rail lifecycle operation. It does not depend on any
     * particular rail implementation.</p>
     */
    public synchronized void waitForRails() {
        requireAgentOpen();
        jniAgent.waitForRails();
    }

    /**
     * Destroy the agent — clean up JNI resources.
     */
    /**
     * 返回底层 JNI 句柄（诊断与测试用，可能为 null）。
     *
     * <p>暴露句柄便于调用方做原生资源清理或实例识别，测试无需再反射私有字段。
     *
     * @return JNI 句柄
     */
    public JniReActAgent nativeHandle() {
        return jniAgent;
    }

    public synchronized void destroy() {
        if (destroyed || destroying) return;
        destroying = true;
        Throwable failures = null;
        try {
            List<com.openjiuwen.core.singleagent.rail.AgentRail> rails = new ArrayList<>(registeredRails);
            for (int i = rails.size() - 1; i >= 0; i--) {
                com.openjiuwen.core.singleagent.rail.AgentRail rail = rails.get(i);
                // cleanupRail 自身已是「收集失败、不再抛出」的口径，无需再包一层。
                failures = appendFailure(failures, cleanupRail(rail));
            }
            failures = appendFailure(failures, ExceptionBoundary.attemptRun("jniAgent.destroy",
                    jniAgent::destroy));
        } finally {
            registeredRails.clear();
            railBindings.clear();
            railBridgeKeys.clear();
            destroyed = true;
            destroying = false;
        }
        if (failures != null) {
            com.openjiuwen.core.common.logging.Loggers.AGENT.warning(
                    "destroy: rail cleanup completed with errors: " + failures);
        }
    }

    private void requireAgentOpen() {
        if (destroyed || destroying) throw new IllegalStateException("ReActAgent has been destroyed");
    }

    /**
     * Register a rail/callback for a specific event.
     * <p>Overrides {@link com.openjiuwen.core.singleagent.BaseAgent#registerCallback}
     * to delegate to the JNI Rust agent, which wraps the Java Consumer as a
     * Rust AgentRail and fires it from the Rust react_loop_stream at the
     * matching lifecycle boundary (before/after tool call, on exception).</p>
     */
    @Override
    public com.openjiuwen.core.singleagent.BaseAgent registerCallback(
            com.openjiuwen.core.singleagent.rail.AgentCallbackEvent event,
            java.util.function.Consumer<com.openjiuwen.core.singleagent.rail.AgentCallbackContext> callback,
            int priority) {
        jniAgent.registerCallback(event.ordinal(), callback, priority);
        return this;
    }

    /**
     * Register an {@link com.openjiuwen.core.singleagent.rail.AgentRail} on this agent.
     *
     * <p>Mirrors {@code DuplexReActAgent#registerRail}: the rail is stored on the
     * Java side first (dual-track, keeps the pure-Java fallback path working) and
     * then every overridden hook is bridged to the Rust agent as a per-event
     * callback, so the Rust {@code react_loop_stream} fires it at the matching
     * lifecycle boundary.</p>
     *
     * <p>Unlike the duplex variant, the single-agent JNI bridge does not inject
     * {@code ctx.agent} (see {@code jni_callback_rail.rs}: single-agent rails are
     * not expected to depend on {@code ctx.getAgent()}).</p>
     *
     * @param rail the rail to register
     * @return this agent
     */
    @Override
    public synchronized ReActAgent registerRail(
            com.openjiuwen.core.singleagent.rail.AgentRail rail) {
        requireAgentOpen();
        if (rail == null) {
            return this;
        }
        if (containsRailIdentity(rail)) return this;

        NativeRailBinding binding = rail instanceof NativeRailBinding nativeBinding ? nativeBinding : null;
        registeredRails.add(rail);
        if (binding != null) {
            // Register before attach so a partially successful attach is compensated.
            railBindings.put(rail, binding);
        }
        List<Long> keys = new ArrayList<>();
        railBridgeKeys.put(rail, keys);
        java.util.concurrent.atomic.AtomicBoolean toolsBridgeAttempted =
                new java.util.concurrent.atomic.AtomicBoolean(false);
        Throwable registerFailure = ExceptionBoundary.attemptRun("registerRail",
                () -> bridgeRailToRust(rail, binding, keys, toolsBridgeAttempted));
        if (registerFailure != null) {
            throwRailRegistrationFailure(registerFailure, rail, toolsBridgeAttempted.get());
        }
        return this;
    }

    /**
     * 依次完成 rail 的父类注册、原生绑定 attach、回调桥接与工具桥接。
     *
     * @param rail                 待注册的 rail
     * @param binding              原生绑定（可为 null）
     * @param keys                 收集原生回调句柄，供失败回滚使用
     * @param toolsBridgeAttempted 记录工具桥接是否已尝试，供失败回滚使用
     */
    private void bridgeRailToRust(com.openjiuwen.core.singleagent.rail.AgentRail rail,
            NativeRailBinding binding, List<Long> keys,
            java.util.concurrent.atomic.AtomicBoolean toolsBridgeAttempted) {
        super.registerRail(rail);
        if (binding != null) {
            binding.attach(jniAgent.getInstanceId());
        }
        bridgeRailCallbacks(rail, binding, keys);
        toolsBridgeAttempted.set(true);
        bridgeRailTools(rail);
    }

    /**
     * 把 rail 上覆写的每个生命周期钩子注册成原生回调。
     *
     * @param rail    rail 实例
     * @param binding 原生绑定（可为 null）
     * @param keys    收集注册成功的原生回调句柄
     */
    private void bridgeRailCallbacks(com.openjiuwen.core.singleagent.rail.AgentRail rail,
            NativeRailBinding binding, List<Long> keys) {
        Map<com.openjiuwen.core.singleagent.rail.AgentCallbackEvent,
                java.util.function.Consumer<com.openjiuwen.core.singleagent.rail.AgentCallbackContext>>
                callbacks = rail.getCallbacks();
        if (callbacks == null || callbacks.isEmpty()) {
            warnRailWithoutHook(rail, binding);
            return;
        }
        int priority = rail.getPriority();
        for (Map.Entry<com.openjiuwen.core.singleagent.rail.AgentCallbackEvent,
                java.util.function.Consumer<com.openjiuwen.core.singleagent.rail.AgentCallbackContext>>
                entry : callbacks.entrySet()) {
            long key = jniAgent.registerCallback(entry.getKey().ordinal(), entry.getValue(), priority);
            if (key == 0L) {
                throw new IllegalStateException("Failed to register rail callback " + entry.getKey());
            }
            keys.add(key);
        }
    }

    /**
     * rail 没有覆写任何生命周期钩子时记一条告警（原生绑定 rail 不走这里）。
     *
     * @param rail    rail 实例
     * @param binding 原生绑定（可为 null）
     */
    private static void warnRailWithoutHook(com.openjiuwen.core.singleagent.rail.AgentRail rail,
            NativeRailBinding binding) {
        if (binding == null) {
            com.openjiuwen.core.common.logging.Loggers.AGENT.warning(
                    "registerRail: " + rail.getClass().getName()
                            + " exposes no overridden hook (getCallbacks() is empty);"
                            + " nothing was bridged to the Rust agent");
        }
    }

    /**
     * 注册失败时先清理已挂上的 rail 资源，再把原始失败抛给调用方。
     *
     * @param registerFailure 注册阶段捕获到的失败
     * @param rail            出错的 rail
     * @param cleanupTools    是否一并清理工具桥接
     */
    private void throwRailRegistrationFailure(Throwable registerFailure,
            com.openjiuwen.core.singleagent.rail.AgentRail rail, boolean cleanupTools) {
        Throwable cleanupFailure = cleanupRail(rail, cleanupTools);
        if (cleanupFailure != null) {
            registerFailure.addSuppressed(cleanupFailure);
        }
        if (registerFailure instanceof RuntimeException re) {
            throw re;
        }
        if (registerFailure instanceof Error error) {
            throw error;
        }
        throw new IllegalStateException("registerRail failed", registerFailure);
    }

    private boolean containsRailIdentity(com.openjiuwen.core.singleagent.rail.AgentRail rail) {
        for (com.openjiuwen.core.singleagent.rail.AgentRail registered : registeredRails) {
            if (registered == rail) return true;
        }
        return false;
    }

    private void removeRailIdentity(com.openjiuwen.core.singleagent.rail.AgentRail rail) {
        registeredRails.removeIf(registered -> registered == rail);
    }

    private static Throwable appendFailure(Throwable first, Throwable next) {
        if (next == null) return first;
        if (first == null) return next;
        first.addSuppressed(next);
        return first;
    }

    /** Run every cleanup action; failed handles remain tracked for a retry. */
    private Throwable cleanupRail(com.openjiuwen.core.singleagent.rail.AgentRail rail) {
        return cleanupRail(rail, true);
    }

    private Throwable cleanupRail(
            com.openjiuwen.core.singleagent.rail.AgentRail rail, boolean cleanupTools) {
        Throwable failures = null;

        NativeRailBinding binding = railBindings.get(rail);
        if (binding != null) {
            Throwable detachFailure = ExceptionBoundary.attemptRun("railBinding.detach",
                    () -> binding.detach(jniAgent.getInstanceId()));
            if (detachFailure == null) {
                railBindings.remove(rail);
            } else {
                failures = appendFailure(failures, detachFailure);
            }
        }

        List<Long> keys = railBridgeKeys.get(rail);
        if (keys != null) {
            List<Long> remaining = new ArrayList<>();
            for (Long key : keys) {
                Throwable unregisterFailure = ExceptionBoundary.attemptRun("railBridge.unregisterCallback",
                        () -> jniAgent.unregisterCallback(key));
                if (unregisterFailure != null) {
                    remaining.add(key);
                    failures = appendFailure(failures, unregisterFailure);
                }
            }
            if (remaining.isEmpty()) railBridgeKeys.remove(rail);
            else railBridgeKeys.put(rail, remaining);
        }

        if (cleanupTools) {
            Throwable unbridgeFailure = ExceptionBoundary.attemptRun("rail.tools.unbridge",
                    () -> unbridgeRailTools(rail));
            failures = appendFailure(failures, unbridgeFailure);
        }

        Throwable unregisterRailFailure = ExceptionBoundary.attemptRun("super.unregisterRail",
                () -> super.unregisterRail(rail));
        failures = appendFailure(failures, unregisterRailFailure);

        if (failures == null) removeRailIdentity(rail);
        return failures;
    }

    /**
     * Bridge a rail's carried {@link ToolCard}s into both the Java ability
     * manager and the Rust agent.
     *
     * <p>The pure-Java kernel adds {@code rail.getTools()} to the agent's
     * ability manager on registration. The JNI {@code BaseAgent.registerRail}
     * does not, and {@code AbilityManager.add(ToolCard)} only writes locally,
     * so without this the Rust loop never sees the tools. When a matching
     * {@link Tool} instance exists in {@code Runner.resourceMgr()} we register
     * it as a callback tool (executable); otherwise only the metadata is
     * bridged and the tool stays non-executable.</p>
     */
    private void bridgeRailTools(com.openjiuwen.core.singleagent.rail.AgentRail rail) {
        List<ToolCard> cards = rail.getTools();
        if (cards == null || cards.isEmpty()) {
            return;
        }
        for (ToolCard card : cards) {
            if (card == null) {
                continue;
            }
            String key = railToolKey(card);
            // Java-side parity with the pure-Java kernel.
            ExceptionBoundary.recoverRun("abilityManager.add",
                    t -> com.openjiuwen.core.common.logging.Loggers.AGENT.warning(
                            "registerRail: java abilityManager.add failed for rail tool '"
                                    + key + "': " + t.getMessage()),
                    () -> getAbilityManager().add(card));
            try {
                Tool instance = findToolInstance(card);
                if (instance != null) {
                    jniAgent.addCallbackTool(toJniCallback(instance), cardJsonFor(instance));
                } else {
                    jniAgent.addTool(cardJsonFor(card));
                    com.openjiuwen.core.common.logging.Loggers.AGENT.warning(
                            "registerRail: rail tool '" + key + "' has no Tool instance in"
                                    + " Runner.resourceMgr(); bridged metadata only — the Rust"
                                    + " loop cannot execute it");
                }
            } catch (UnsatisfiedLinkError | RuntimeException e) {
                com.openjiuwen.core.common.logging.Loggers.AGENT.warning(
                        "registerRail: rust tool bridge failed for '" + key + "': "
                                + e.getMessage());
            }
        }
    }

    /** Undo {@link #bridgeRailTools}: drop the rail's tools from both sides. */
    private void unbridgeRailTools(com.openjiuwen.core.singleagent.rail.AgentRail rail) {
        List<ToolCard> cards = rail.getTools();
        if (cards == null || cards.isEmpty()) {
            return;
        }
        Throwable failures = null;
        for (ToolCard card : cards) {
            if (card == null) {
                continue;
            }
            String key = railToolKey(card);
            failures = appendFailure(failures, ExceptionBoundary.attemptRun("abilityManager.remove",
                    () -> getAbilityManager().remove(key)));
            failures = appendFailure(failures, ExceptionBoundary.attemptRun("jniAgent.removeTool",
                    () -> jniAgent.removeTool(key)));
        }
        if (failures != null) {
            throw new IllegalStateException("Failed to remove one or more rail tools", failures);
        }
    }

    /** Ability-manager key: name when present, else id (matches AbilityManager). */
    private static String railToolKey(ToolCard card) {
        return (card.getName() == null || card.getName().isBlank()) ? card.getId() : card.getName();
    }

    /** Look up an executable instance for a rail-carried card, by id then name. */
    private Tool findToolInstance(ToolCard card) {
        com.openjiuwen.core.runner.resourcemanager.ResourceMgr mgr =
                com.openjiuwen.core.runner.Runner.resourceMgr();
        Tool tool = mgr.getTool(card.getId());
        if (tool == null && card.getName() != null && !card.getName().isBlank()) {
            tool = mgr.getTool(card.getName());
        }
        return tool;
    }

    /** Card JSON descriptor for {@code native addTool} (metadata-only bridge). */
    private String cardJsonFor(ToolCard card) {
        Map<String, Object> json = new LinkedHashMap<>();
        json.put("id", card.getId());
        json.put("name", card.getName());
        json.put("description", card.getDescription());
        json.put("input_params", card.getInputParams() != null
                ? card.getInputParams() : new LinkedHashMap<String, Object>());
        return GSON.toJson(json);
    }

    /**
     * Unregister a rail previously registered via
     * {@link #registerRail(com.openjiuwen.core.singleagent.rail.AgentRail)}.
     *
     * <p>Removes the Rust-side rails first (by the keys returned when they were
     * registered), then delegates to {@code super} for the Java-side storage,
     * {@code uninit}, and tool removal. Without the Rust-side removal the
     * bridged {@code JniCallbackRail}s would keep firing after unregistering.</p>
     *
     * @param rail the rail to unregister
     * @return this agent
     */
    @Override
    public synchronized ReActAgent unregisterRail(
            com.openjiuwen.core.singleagent.rail.AgentRail rail) {
        if (rail == null) return this;
        requireAgentOpen();
        if (!containsRailIdentity(rail)) return this;
        Throwable failure = cleanupRail(rail);
        if (failure != null) {
            throw new IllegalStateException("Failed to unregister rail " + rail.getClass().getName(), failure);
        }
        return this;
    }
}
