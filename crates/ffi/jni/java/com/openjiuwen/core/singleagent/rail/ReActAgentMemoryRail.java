package com.openjiuwen.core.singleagent.rail;

import com.google.gson.Gson;
import com.google.gson.GsonBuilder;
import com.openjiuwen.core.memory.LongTermMemory;
import com.openjiuwen.jni.JniReActAgentMemoryRail;

import java.util.HashMap;
import java.util.Map;
import java.util.UUID;

/**
 * Explicit assembly of the native ReActAgent memory lifecycle.
 *
 * <pre>{@code
 * ReActAgentMemoryRail rail = new ReActAgentMemoryRail(memory, "assistant");
 * agent.registerRail(rail);
 * // Disables automatic memory without deleting the SQLite data:
 * agent.unregisterRail(rail);
 * }</pre>
 *
 * <p>The JNI compatibility layer assembles the native memory rail, including
 * recall and asynchronous extraction, through the native agent's generic Rail
 * registration API. It must not be converted into ordinary Java callbacks.
 * The developer owns and closes the memory object.</p>
 */
public final class ReActAgentMemoryRail extends AgentRail implements NativeRailBinding {
    private static final Gson GSON = new GsonBuilder().disableHtmlEscaping().create();

    private final LongTermMemory memory;
    private final String scopeId;
    private final String configJson;
    private final Map<String, String> attachments = new HashMap<>();

    public ReActAgentMemoryRail(LongTermMemory memory, String scopeId) {
        this(memory, scopeId, Map.of());
    }

    public ReActAgentMemoryRail(LongTermMemory memory, String scopeId, Map<String, ?> config) {
        if (scopeId == null || scopeId.isBlank()) {
            throw new IllegalArgumentException("Memory scopeId is required");
        }
        if (config == null) throw new IllegalArgumentException("Memory config is required");
        if (memory == null) throw new IllegalArgumentException("LongTermMemory is required");
        this.memory = memory;
        this.scopeId = scopeId;
        this.configJson = GSON.toJson(config);
    }

    public LongTermMemory getMemory() {
        return memory;
    }

    /** Attach this rail to a native-backed agent, retaining the returned identity. */
    @Override
    public synchronized void attach(String agentInstanceId) {
        if (agentInstanceId == null || agentInstanceId.isBlank()) {
            throw new IllegalArgumentException("Agent instance id is required");
        }
        String attachmentId = UUID.randomUUID().toString();
        // Keep the id before crossing JNI so ReActAgent can compensate if the
        // native attach succeeds but returning or parsing its response fails.
        attachments.put(agentInstanceId, attachmentId);
        Map<String, Object> result;
        synchronized (memory) {
            result = checked(JniReActAgentMemoryRail.attach(
                    agentInstanceId, attachmentId, scopeId, memory.nativeHandle(), configJson));
        }
        Object attachment = result.get("attachment_id");
        if (!(attachment instanceof String) || !attachmentId.equals(attachment)) {
            throw new IllegalStateException("Native memory attachment did not return an identity");
        }
    }

    /** Detach only the native attachment created for this rail and agent pair. */
    @Override
    public synchronized void detach(String agentInstanceId) {
        String attachmentId = attachments.get(agentInstanceId);
        if (attachmentId == null) return;
        checked(JniReActAgentMemoryRail.detach(agentInstanceId, attachmentId));
        attachments.remove(agentInstanceId, attachmentId);
    }

    /** Wait until asynchronous writes submitted by this agent have completed. */
    public synchronized void waitForMemory(String agentInstanceId) {
        requireAttached(agentInstanceId);
        checked(JniReActAgentMemoryRail.waitForMemory(agentInstanceId));
    }

    private void requireAttached(String agentInstanceId) {
        if (agentInstanceId == null || !attachments.containsKey(agentInstanceId)) {
            throw new IllegalStateException("Memory rail is not attached to this agent");
        }
    }

    @SuppressWarnings("unchecked")
    private static Map<String, Object> checked(String json) {
        Map<String, Object> result;
        try {
            result = GSON.fromJson(json, Map.class);
        } catch (RuntimeException failure) {
            throw new IllegalStateException("Invalid native memory response");
        }
        if (result == null) throw new IllegalStateException("Missing native memory response");
        if ("error".equals(result.get("result_type"))) {
            throw new IllegalStateException(String.valueOf(result.get("message")));
        }
        return result;
    }
}
