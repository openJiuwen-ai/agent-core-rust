package com.openjiuwen.core.duplexagent;

import com.fasterxml.jackson.databind.JsonNode;
import com.fasterxml.jackson.databind.ObjectMapper;
import com.openjiuwen.core.multiagent.MultiAgentException;
import com.openjiuwen.core.multiagent.TeamTurnStatus;
import com.openjiuwen.jni.JniDuplexTurnListener;
import com.openjiuwen.jni.JniDuplexTurnRuntime;

import com.fasterxml.jackson.core.JsonProcessingException;

/** 绑定单智能体的前台轮次。一个进程使用一个文本监听器，语音监听器按实例隔离。 */
public final class DuplexAgentTurnRuntime implements AutoCloseable {

    private static final ObjectMapper MAPPER = new ObjectMapper();

    /** Receives async {@code TURN_*} events. */
    @FunctionalInterface
    public interface Listener {
        void onEvent(String eventJson);
    }

    /** Handle returned by {@link #startTurn(String, String, String)}. */
    public record TurnHandle(String turnId, TeamTurnStatus status) {
    }

    private final String agentHandle;
    private volatile boolean closed;
    private volatile JniDuplexTurnListener adapter;

    private DuplexAgentTurnRuntime(String agentHandle) {
        this.agentHandle = agentHandle;
    }


    /** 将前台运行时绑定到存活的智能体。 */
    public static DuplexAgentTurnRuntime attach(DuplexReActAgent agent) {
        return new DuplexAgentTurnRuntime(agent.handle());
    }

    /** 以指定 ID 启动一轮，ID 留空时由原生层生成。 */
    public TurnHandle startTurn(String sessionId, String messageJson, String turnId) {
        ensureOpen();
        JsonNode root = requireOk(JniDuplexTurnRuntime.nativeStartAgentTurn(
                agentHandle, sessionId, messageJson, turnId == null ? "" : turnId));
        String resolved = root.path("turnId").asText("");
        if (resolved.isEmpty()) {
            throw new MultiAgentException("TURN_INVALID_REQUEST",
                    "nativeStartAgentTurn returned no turnId");
        }
        TeamTurnStatus status = TeamTurnStatus.fromWire(root.path("status").asText(null));
        return new TurnHandle(resolved, status == null ? TeamTurnStatus.ACCEPTED : status);
    }

    /** First cancel wins; {@code false} when the turn is already terminal. */
    public boolean cancelTurn(String turnId) {
        ensureOpen();
        return JniDuplexTurnRuntime.nativeCancelTurn(turnId);
    }

    /**
     * Install (or clear, with {@code null}) the {@code TURN_*} listener.
     * Events are delivered on the runtime's daemon executor.
     */
    public void setListener(Listener listener) {
        ensureOpen();
        JniDuplexTurnListener next = listener == null ? null : listener::onEvent;
        adapter = next;
        JniDuplexTurnRuntime.setListener(next);
    }

    /** Clear the listener (if this facade installed it) and reject further calls. */
    @Override
    public void close() {
        if (closed) {
            return;
        }
        closed = true;
        JniDuplexTurnListener current = adapter;
        adapter = null;
        if (current != null && JniDuplexTurnRuntime.getListener() == current) {
            JniDuplexTurnRuntime.setListener(null);
        }
    }

    private void ensureOpen() {
        if (closed) {
            throw new IllegalStateException("DuplexAgentTurnRuntime is closed");
        }
    }

    private static JsonNode requireOk(String json) {
        JsonNode root;
        try {
            root = MAPPER.readTree(json);
        } catch (JsonProcessingException error) {
            throw new IllegalStateException("invalid duplex-agent-turn response: " + json, error);
        }
        if (root == null || !root.path("ok").asBoolean(false)) {
            JsonNode error = root == null ? null : root.path("error");
            String code = error == null ? "TURN_INVALID_REQUEST"
                    : error.path("code").asText("TURN_INVALID_REQUEST");
            String message = error == null ? json
                    : error.path("message").asText(json);
            throw new MultiAgentException(code, message);
        }
        return root;
    }
}
