package com.openjiuwen.core.multiagent;

import com.fasterxml.jackson.databind.JsonNode;
import com.fasterxml.jackson.databind.ObjectMapper;
import com.openjiuwen.jni.JniAgentTeamListener;
import com.openjiuwen.jni.JniAgentTeamRuntime;

import java.util.ArrayList;
import java.util.List;
import com.fasterxml.jackson.core.JsonProcessingException;

/**
 * Thin Java facade over the Rust async team runtime.
 *
 * <p>Attach to a team created by {@link MultiAgentTeam}:
 *
 * <pre>{@code
 * AgentTeamRuntime runtime = AgentTeamRuntime.attach(team.handle());
 * runtime.setListener(event -> ui.onTeamEvent(event));
 * AgentTeamHandle handle = runtime.start(sessionId, messageJson); // returns immediately
 * runtime.cancel(handle.taskId());
 * runtime.releaseSession(sessionId);
 * runtime.close();
 * }</pre>
 *
 * <p>The team instance itself is owned by {@link MultiAgentTeam}; {@link #close()}
 * only clears the event listener and rejects further calls on this facade. Close
 * (or release) the runtime before closing the team.
 *
 * <p>One session may have at most one in-flight turn. A second
 * {@link #start(String, String)} while the first is open fails with
 * {@link MultiAgentException} whose {@link MultiAgentException#status()} is
 * {@code TEAM_BUSY}.
 */
public final class AgentTeamRuntime implements AutoCloseable {

    private static final ObjectMapper MAPPER = new ObjectMapper();

    private final long teamHandle;
    private volatile boolean closed;
    private volatile JniAgentTeamListener adapter;

    private AgentTeamRuntime(long teamHandle) {
        this.teamHandle = teamHandle;
    }

    /** Attach the async runtime to an existing team handle. */
    public static AgentTeamRuntime attach(long teamHandle) {
        if (teamHandle <= 0L) {
            throw new MultiAgentException("TEAM_INVALID_REQUEST", "invalid team handle");
        }
        return new AgentTeamRuntime(teamHandle);
    }

    public long teamHandle() {
        return teamHandle;
    }

    /**
     * Register a turn and return immediately. The team runs on the Rust tokio
     * runtime; progress arrives through the listener.
     *
     * @throws MultiAgentException {@code TEAM_BUSY}, {@code TEAM_INVALID_REQUEST}
     */
    public AgentTeamHandle start(String sessionId, String messageJson) {
        ensureOpen();
        JsonNode root = requireOk(JniAgentTeamRuntime.nativeStart(teamHandle, sessionId, messageJson));
        return AgentTeamHandle.fromJson(root);
    }

    /** First cancel wins; {@code false} when the turn is already terminal. */
    public boolean cancel(String taskId) {
        ensureOpen();
        return JniAgentTeamRuntime.nativeCancel(taskId);
    }

    /**
     * Status of a turn.
     *
     * @throws MultiAgentException {@code LAT_TEAM_NOT_FOUND} for an unknown or
     *         TTL-expired task
     */
    public AgentTeamStatus status(String taskId) {
        ensureOpen();
        JsonNode root = requireOk(JniAgentTeamRuntime.nativeStatus(taskId));
        return AgentTeamStatus.fromWire(root.path("status").asText(null));
    }

    /** Non-terminal turns for one session, in creation order. */
    public List<AgentTeamSnapshot> listOpen(String sessionId) {
        ensureOpen();
        JsonNode root = requireOk(JniAgentTeamRuntime.nativeListOpen(sessionId));
        List<AgentTeamSnapshot> tasks = new ArrayList<>();
        JsonNode array = root.path("tasks");
        if (array.isArray()) {
            for (JsonNode task : array) {
                tasks.add(new AgentTeamSnapshot(
                        task.path("taskId").asText(""),
                        task.path("sessionId").asText(""),
                        task.path("teamId").asText(""),
                        AgentTeamStatus.fromWire(task.path("status").asText(null)),
                        task.path("startedAtMs").asLong(0L),
                        task.path("deadlineMs").isNull() || task.path("deadlineMs").isMissingNode()
                                ? null : task.path("deadlineMs").asLong()));
            }
        }
        return tasks;
    }

    /** Cancel every open turn in the session and reject new starts. */
    public void releaseSession(String sessionId) {
        ensureOpen();
        JniAgentTeamRuntime.nativeReleaseSession(sessionId);
    }

    /**
     * Install (or clear, with {@code null}) the event listener. Events are
     * delivered on the runtime's daemon executor, never on a caller thread.
     */
    public void setListener(AgentTeamListener listener) {
        ensureOpen();
        JniAgentTeamListener next = listener == null ? null : listener::onEvent;
        adapter = next;
        JniAgentTeamRuntime.setListener(next);
    }

    /** Clear the listener (if this facade installed it) and reject further calls. */
    @Override
    public void close() {
        if (closed) {
            return;
        }
        closed = true;
        JniAgentTeamListener current = adapter;
        adapter = null;
        if (current != null && JniAgentTeamRuntime.getListener() == current) {
            JniAgentTeamRuntime.setListener(null);
        }
    }

    private void ensureOpen() {
        if (closed) {
            throw new IllegalStateException("AgentTeamRuntime is closed");
        }
    }

    private static JsonNode requireOk(String json) {
        JsonNode root;
        try {
            root = MAPPER.readTree(json);
        } catch (JsonProcessingException error) {
            throw new MultiAgentException("TEAM_INVALID_REQUEST",
                    "invalid agent-team response: " + json);
        }
        if (root == null) {
            throw new MultiAgentException("TEAM_INVALID_REQUEST",
                    "empty agent-team response");
        }
        if (!root.path("ok").asBoolean(false)) {
            JsonNode error = root.path("error");
            throw new MultiAgentException(
                    error.path("code").asText("TEAM_INVALID_REQUEST"),
                    error.path("message").asText("agent-team bridge error"));
        }
        return root;
    }
}
