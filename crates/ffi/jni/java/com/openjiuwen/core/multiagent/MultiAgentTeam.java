package com.openjiuwen.core.multiagent;

import com.fasterxml.jackson.databind.JsonNode;
import com.fasterxml.jackson.databind.ObjectMapper;
import com.openjiuwen.jni.JniMultiAgent;
import com.openjiuwen.jni.JniStreamCallback;

import java.util.ArrayList;
import java.util.List;

/**
 * Thin Java facade over the Rust multi-agent team runtime.
 *
 * <p>The hierarchical (msgbus) team is the master/slave path: a
 * {@code supervisor} member dispatches to worker agents registered as P2P
 * tools. Members are added with JSON specs; see the JNI contract in
 * {@code JniMultiAgent}.
 *
 * <p>Team execution uses standalone sessions. The stream path returns only the
 * supervisor's final result (plus {@code stream_end}); it is not token-level
 * streaming. There is no team cancel API — call {@link #close()} after the turn
 * finishes (it does not interrupt an in-flight invoke).
 */
public final class MultiAgentTeam implements AutoCloseable {

    /** JSON API version accepted by the native bridge. */
    public static final int API_VERSION = 1;

    private static final ObjectMapper MAPPER = new ObjectMapper();

    /** Receives team stream frames. */
    @FunctionalInterface
    public interface StreamCallback {
        void onChunk(String type, String payloadJson);
    }

    private final long handle;

    private MultiAgentTeam(long handle) {
        this.handle = handle;
    }

    /** Native bridge API version. */
    public static int apiVersion() {
        JsonNode root = parse(JniMultiAgent.nativeApiVersion());
        int version = root.path("apiVersion").asInt(-1);
        if (version != API_VERSION) {
            throw new MultiAgentException(120601, "",
                    "unsupported multi-agent API version: " + version);
        }
        return version;
    }

    /** Create a team from a JSON team spec. */
    public static MultiAgentTeam create(String specJson) {
        JsonNode root = requireType(JniMultiAgent.nativeCreate(specJson), "ok");
        long handle = root.path("handle").asLong(0L);
        if (handle <= 0L) {
            throw new MultiAgentException(120603, "", "nativeCreate returned no handle");
        }
        return new MultiAgentTeam(handle);
    }

    public long handle() {
        return handle;
    }

    /** Add a {@code react} or {@code supervisor} member. */
    public void addAgent(String memberJson) {
        requireType(JniMultiAgent.nativeAddAgent(handle, memberJson), "ok");
    }

    /**
     * Run one turn and return the raw result JSON.
     *
     * @throws MultiAgentException on a bridge/team/model error
     */
    public String invoke(String messageJson) {
        JsonNode root = requireType(JniMultiAgent.nativeInvoke(handle, messageJson), "result");
        return root.path("result").toString();
    }

    /**
     * Stream the supervisor's frames, ending with {@code stream_end}.
     *
     * @throws MultiAgentException if the team could not be rebuilt or failed
     *         before producing frames
     */
    public void stream(String messageJson, StreamCallback callback) {
        JniStreamCallback bridge = (type, payloadJson) -> callback.onChunk(type, payloadJson);
        requireType(JniMultiAgent.nativeStream(handle, messageJson, bridge), "streamed");
    }

    public List<String> listAgents() {
        JsonNode root = requireType(JniMultiAgent.nativeListAgents(handle), "ok");
        List<String> agents = new ArrayList<>();
        JsonNode array = root.path("agents");
        if (array.isArray()) {
            array.forEach(node -> agents.add(node.asText()));
        }
        return agents;
    }

    public String cardJson() {
        return requireType(JniMultiAgent.nativeGetCard(handle), "ok")
                .path("card").toString();
    }

    /**
     * Agent runtime selected in the team spec ({@code react} default,
     * {@code duplex} opt-in). Provider construction is host-owned; the runtime
     * value is the configuration/read seam.
     */
    public AgentRuntime agentRuntime() {
        JsonNode root = requireType(JniMultiAgent.nativeAgentRuntime(handle), "ok");
        AgentRuntime runtime = AgentRuntime.fromWire(root.path("agentRuntime").asText(""));
        if (runtime == null) {
            throw new MultiAgentException(120601, "",
                    "unexpected agent runtime: " + root.path("agentRuntime"));
        }
        return runtime;
    }

    /**
     * Attach the duplex turn runtime to this team. The team must have been
     * created with {@code agentRuntime=duplex} and carry a
     * {@code duplex_supervisor} member; otherwise turn calls report
     * {@code TEAM_DUPLEX_DISABLED}.
     */
    public DuplexTeamRuntime duplexRuntime() {
        return DuplexTeamRuntime.attach(handle);
    }

    /** Remove the native handle. Idempotent. */
    @Override
    public void close() {
        JniMultiAgent.nativeDestroy(handle);
    }

    private static JsonNode requireType(String json, String expectedType) {
        JsonNode root = parse(json);
        String type = root.path("result_type").asText("");
        if ("error".equals(type)) {
            throw new MultiAgentException(
                    root.path("code").asInt(120601),
                    root.path("status").asText(""),
                    root.path("message").asText("multi-agent bridge error"));
        }
        if (!expectedType.equals(type)) {
            throw new MultiAgentException(120601, "",
                    "unexpected multi-agent response type: " + type);
        }
        return root;
    }

    private static JsonNode parse(String json) {
        try {
            JsonNode root = MAPPER.readTree(json);
            if (root == null) {
                throw new MultiAgentException(120601, "", "empty multi-agent response");
            }
            return root;
        } catch (MultiAgentException error) {
            throw error;
        } catch (com.fasterxml.jackson.core.JsonProcessingException error) {
            throw new MultiAgentException(120601, "",
                    "invalid multi-agent response: " + json);
        }
    }
}
