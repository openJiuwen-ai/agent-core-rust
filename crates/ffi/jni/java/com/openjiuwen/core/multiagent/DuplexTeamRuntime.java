package com.openjiuwen.core.multiagent;

import com.fasterxml.jackson.databind.JsonNode;
import com.fasterxml.jackson.databind.ObjectMapper;
import com.openjiuwen.jni.JniDuplexTurnListener;
import com.openjiuwen.jni.JniDuplexTurnRuntime;

import java.util.ArrayList;
import java.util.List;
import com.fasterxml.jackson.core.JsonProcessingException;

/**
 * Thin Java facade over the Rust duplex turn runtime (P5).
 *
 * <p>Attach to a team created with {@code agentRuntime=duplex}:
 *
 * <pre>{@code
 * DuplexTeamRuntime runtime = DuplexTeamRuntime.attach(team.handle());
 * runtime.setListener(event -> ui.onTurnEvent(event));
 * TeamTurnHandle turn = runtime.startTurn(sessionId, messageJson);
 * runtime.sendInput(turn.turnId(), feedbackJson);
 * runtime.cancelTurn(turn.turnId());
 * runtime.listTurns(sessionId);
 * runtime.close();
 * }</pre>
 *
 * <p>The duplex runtime keeps <b>one foreground turn per session</b>. A new
 * {@link #startTurn} supersedes the current foreground turn: the old turn is
 * force-finished silently and emits {@code TURN_SUPERSEDED}; the new turn
 * starts after the old one retires. {@code TURN_MERGED} events carry the
 * per-turn output and the worker list. {@link #cancelTurn} is an explicit hard
 * stop and never produces a late-result background round.
 * The team instance itself is owned by {@link MultiAgentTeam}; this facade
 * only owns the listener registration.
 */
public final class DuplexTeamRuntime implements AutoCloseable {

    private static final ObjectMapper MAPPER = new ObjectMapper();

    private final long teamHandle;
    private volatile boolean closed;
    private volatile JniDuplexTurnListener adapter;

    private DuplexTeamRuntime(long teamHandle) {
        this.teamHandle = teamHandle;
    }

    /** Attach the duplex turn runtime to an existing team handle. */
    public static DuplexTeamRuntime attach(long teamHandle) {
        if (teamHandle <= 0L) {
            throw new MultiAgentException("TURN_INVALID_REQUEST", "invalid team handle");
        }
        return new DuplexTeamRuntime(teamHandle);
    }

    public long teamHandle() {
        return teamHandle;
    }

    /**
     * Admit a foreground turn and return immediately. If another foreground
     * turn is active for the session, it is superseded (silently force-finished)
     * and this turn starts after it retires.
     *
     * @throws MultiAgentException {@code TEAM_DUPLEX_DISABLED},
     *         {@code TURN_INVALID_REQUEST}
     */
    public TeamTurnHandle startTurn(String sessionId, String messageJson) {
        ensureOpen();
        JsonNode root = requireOk(
                JniDuplexTurnRuntime.nativeStartTurn(teamHandle, sessionId, messageJson));
        return TeamTurnHandle.fromJson(root);
    }

    /** Append an input to a live turn (steer / same-turn input). */
    public void sendInput(String turnId, String messageJson) {
        ensureOpen();
        requireOk(JniDuplexTurnRuntime.nativeSendInput(turnId, messageJson));
    }

    /** First cancel wins; {@code false} when the turn is already terminal. */
    public boolean cancelTurn(String turnId) {
        ensureOpen();
        return JniDuplexTurnRuntime.nativeCancelTurn(turnId);
    }

    /**
     * Status of one turn.
     *
     * @throws MultiAgentException {@code TURN_NOT_FOUND} for an unknown or
     *         TTL-expired turn
     */
    public TeamTurnSnapshot status(String turnId) {
        ensureOpen();
        return snapshot(requireOk(JniDuplexTurnRuntime.nativeTurnStatus(turnId)));
    }

    /** Turns for one session, in start order. */
    public List<TeamTurnSnapshot> listTurns(String sessionId) {
        ensureOpen();
        JsonNode root = requireOk(JniDuplexTurnRuntime.nativeListTurns(sessionId));
        List<TeamTurnSnapshot> turns = new ArrayList<>();
        JsonNode array = root.path("turns");
        if (array.isArray()) {
            for (JsonNode turn : array) {
                turns.add(snapshot(turn));
            }
        }
        return turns;
    }

    /**
     * Converge terminal/TTL records. Safe to call periodically (e.g. once a
     * second from the console).
     *
     * @return number of removed records
     */
    public int sweep() {
        ensureOpen();
        return JniDuplexTurnRuntime.nativeTurnSweep();
    }

    /**
     * Install (or clear, with {@code null}) the {@code TURN_*} listener.
     * Events are delivered on the runtime's daemon executor.
     */
    public void setListener(DuplexTeamListener listener) {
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
            throw new IllegalStateException("DuplexTeamRuntime is closed");
        }
    }

    private static TeamTurnSnapshot snapshot(JsonNode root) {
        return new TeamTurnSnapshot(
                root.path("turnId").asText(""),
                root.path("sessionId").asText(""),
                root.path("turnSessionId").asText(""),
                TeamTurnStatus.fromWire(root.path("status").asText(null)),
                root.path("kind").asText("foreground"),
                root.path("supersededBy").asText(null),
                strings(root.path("hostTaskIds")),
                strings(root.path("workerTaskIds")),
                root.path("startedAtMs").asLong(0L),
                root.path("updatedAtMs").asLong(0L));
    }

    private static List<String> strings(JsonNode array) {
        List<String> values = new ArrayList<>();
        if (array.isArray()) {
            for (JsonNode value : array) {
                values.add(value.asText(""));
            }
        }
        return values;
    }

    private static JsonNode requireOk(String json) {
        JsonNode root;
        try {
            root = MAPPER.readTree(json);
        } catch (JsonProcessingException error) {
            throw new MultiAgentException("TURN_INVALID_REQUEST",
                    "invalid duplex-turn response: " + json);
        }
        if (root == null) {
            throw new MultiAgentException("TURN_INVALID_REQUEST",
                    "empty duplex-turn response");
        }
        if (!root.path("ok").asBoolean(false)) {
            JsonNode error = root.path("error");
            throw new MultiAgentException(
                    error.path("code").asText("TURN_INVALID_REQUEST"),
                    error.path("message").asText("duplex-turn bridge error"));
        }
        return root;
    }
}
