/*
 * agent-core-rust — API compatible with agent-core-java (0.1.12)
 */

package com.openjiuwen.core.singleagent;

import com.google.gson.Gson;
import com.google.gson.GsonBuilder;
import com.openjiuwen.core.foundation.tool.Tool;
import com.openjiuwen.core.foundation.tool.ToolCard;
import com.openjiuwen.core.session.Session;
import com.openjiuwen.core.session.stream.StreamMode;
import com.openjiuwen.core.singleagent.agents.ReActAgentConfig;
import com.openjiuwen.core.singleagent.schema.AgentCard;
import com.openjiuwen.jni.JniReActAgent;
import com.openjiuwen.jni.JniStreamCallback;

import java.util.Iterator;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.NoSuchElementException;
import java.util.concurrent.LinkedBlockingQueue;
import java.util.concurrent.atomic.AtomicBoolean;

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

    private static final Gson GSON = new GsonBuilder().disableHtmlEscaping().create();

    private final JniReActAgent jniAgent;
    private final AbilityManager abilityManager;
    private final AgentCard card;
    private ReActAgentConfig config;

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
        this.config = newConfig;
        // Translate to JNI JSON and configure the Rust agent. Serialized via the
        // shared SNAKE_CASE mapper (class-2 → class-1 unification): the POJO's
        // lazy model-client getter materializes the config, and the nested POJOs
        // serialize with rust-default-equivalent values (verified key-by-key vs
        // the former hand-written toConfigMap).
        String configJson;
        try {
            configJson = com.openjiuwen.core.common.schema.BridgeMappers.SNAKE.writeValueAsString(newConfig);
        } catch (Exception e) {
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
     * @param inputs invoke inputs (Map with "query" and "conversation_id")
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
        } catch (Exception e) {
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
     * @param inputs invoke inputs (Map with "query" and "conversation_id")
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

        String inputsJson = GSON.toJson(inputsMap);
        String conversationId = inputsMap.get("conversation_id") != null
                ? String.valueOf(inputsMap.get("conversation_id")) : null;

        // Relay each Rust OutputSchema chunk verbatim as {type, payload}.
        LinkedBlockingQueue<Object> chunkQueue = new LinkedBlockingQueue<>();
        AtomicBoolean completed = new AtomicBoolean(false);
        final Object streamEnd = new Object();

        JniStreamCallback cb = (type, payloadJson) -> {
            try {
                Map<String, Object> raw = GSON.fromJson(payloadJson, Map.class);
                if (raw == null) raw = Map.of();
                Map<String, Object> chunk = new LinkedHashMap<>();
                chunk.put("type", type);
                chunk.put("payload", raw);
                chunkQueue.put(chunk);
            } catch (Exception e) {
                // Swallow parse errors to avoid breaking the stream
                System.err.println("stream parse error: " + e.getMessage());
            }
        };

        // Run the streaming in a background thread
        Thread streamThread = new Thread(() -> {
            try {
                jniAgent.streamCb(inputsJson, conversationId, cb);
            } catch (Exception e) {
                System.err.println("streamCb error: " + e.getMessage());
            } finally {
                completed.set(true);
                // Push a sentinel to unblock the iterator's take()
                try {
                    chunkQueue.put(streamEnd);
                } catch (InterruptedException ignored) {}
            }
        }, "react-stream-" + card.getId());
        streamThread.setDaemon(true);
        streamThread.start();

        // Return an iterator that pulls from the queue
        return new Iterator<Object>() {
            private Object nextChunk = null;
            private boolean done = false;

            @Override
            public boolean hasNext() {
                if (done) return false;
                if (nextChunk != null) return true;
                try {
                    nextChunk = chunkQueue.take();
                    if (nextChunk == streamEnd && completed.get()) {
                        done = true;
                        return false;
                    }
                    return true;
                } catch (InterruptedException e) {
                    done = true;
                    return false;
                }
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
            return inputsJson -> {
                try {
                    @SuppressWarnings("unchecked")
                    Map<String, Object> inputs = GSON.fromJson(inputsJson, Map.class);
                    Object result = localFunc.getFunc().apply(inputs);
                    return resultToJson(result);
                } catch (Exception e) {
                    return GSON.toJson(Map.of("error",
                            e.getMessage() != null ? e.getMessage() : e.toString()));
                }
            };
        }
        // Generic Tool (AbstractHarnessTool / McpTool / ...) — call invoke().
        return inputsJson -> {
            try {
                @SuppressWarnings("unchecked")
                Map<String, Object> inputs = GSON.fromJson(inputsJson, Map.class);
                Object result = tool.invoke(inputs, Map.of());
                return resultToJson(result);
            } catch (Exception e) {
                return GSON.toJson(Map.of("error",
                        e.getMessage() != null ? e.getMessage() : e.toString()));
            }
        };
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
        // Store in global resource manager
        try {
            com.openjiuwen.core.runner.Runner.resourceMgr().addTool(tool, card.getId());
        } catch (Exception e) {
            // Duplicate registration — harmless
        }
        // Store card in ability manager
        abilityManager.add(tool.getCard());

        // Register with JNI agent — all Tool subclasses have a Java callable
        // (LocalFunction fast path; AbstractHarnessTool/McpTool via invoke()).
        jniAgent.addCallbackTool(toJniCallback(tool), cardJsonFor(tool));
    }

    /**
     * Destroy the agent — clean up JNI resources.
     */
    public void destroy() {
        jniAgent.destroy();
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
}
