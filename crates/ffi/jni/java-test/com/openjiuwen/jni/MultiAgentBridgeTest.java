package com.openjiuwen.jni;

import com.fasterxml.jackson.databind.JsonNode;
import com.fasterxml.jackson.databind.ObjectMapper;
import com.fasterxml.jackson.databind.node.ArrayNode;
import com.fasterxml.jackson.databind.node.ObjectNode;
import com.openjiuwen.core.multiagent.AgentRuntime;
import com.openjiuwen.core.multiagent.DuplexTeamRuntime;
import com.openjiuwen.core.multiagent.MultiAgentException;
import com.openjiuwen.core.multiagent.MultiAgentTeam;
import com.openjiuwen.core.multiagent.TeamTurnHandle;
import com.openjiuwen.core.multiagent.TeamTurnSnapshot;
import com.openjiuwen.core.multiagent.TeamTurnStatus;
import com.openjiuwen.core.runner.Runner;
import org.junit.jupiter.api.BeforeAll;
import org.junit.jupiter.api.Test;

import java.util.List;
import java.util.UUID;
import java.util.concurrent.BlockingQueue;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.concurrent.Future;
import java.util.concurrent.LinkedBlockingQueue;
import java.util.concurrent.TimeUnit;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

/**
 * CI-safe contract test for the multi-agent JNI bridge.
 *
 * <p>The team is configured with an unreachable model endpoint
 * ({@code http://127.0.0.1:1/v1}, timeout 1s, no retries), so the test proves
 * create/add/list/getCard/invoke/stream/destroy and error envelopes without a
 * real LLM. A real-model smoke lives in the downstream multi-system-local
 * module.
 */
class MultiAgentBridgeTest {

    private static final ObjectMapper JSON = new ObjectMapper();

    @BeforeAll
    static void startRunner() {
        // Team member registration requires the global agent registry and the
        // team executor bridge installed by Runner.start().
        Runner.start();
    }

    @Test
    void hierarchicalTeamLifecycleAndErrorEnvelope() throws Exception {
        assertEquals(1, MultiAgentTeam.apiVersion());

        String suffix = UUID.randomUUID().toString().substring(0, 8);
        String teamId = "team-" + suffix;
        String supervisorId = "sup-" + suffix;
        String carId = "car-" + suffix;
        String deviceId = "device-" + suffix;

        ObjectNode supervisorCard = card(supervisorId);
        ObjectNode deviceCard = workerCard(deviceId);

        ObjectNode teamSpec = JSON.createObjectNode();
        teamSpec.put("apiVersion", 1);
        teamSpec.put("kind", "hierarchical");
        teamSpec.set("card", card(teamId));
        ObjectNode teamConfig = teamSpec.putObject("config");
        teamConfig.put("max_agents", 8);
        teamConfig.put("message_timeout", 10.0);
        teamConfig.put("timeout", 5.0);
        teamConfig.set("supervisor_agent", supervisorCard);

        long handle;
        try (MultiAgentTeam team = MultiAgentTeam.create(teamSpec.toString())) {
            handle = team.handle();
            ObjectNode carCard = workerCard(carId);
            team.addAgent(reactMember(carCard).toString());
            team.addAgent(reactMember(deviceCard).toString());
            team.addAgent(supervisorMember(supervisorCard, carCard, deviceCard).toString());

            assertEquals(List.of(carId, deviceId, supervisorId), team.listAgents());
            assertTrue(team.cardJson().contains(teamId));

            // Unreachable model: invoke must fail with a structured error, not hang.
            assertInvokeFailsFast(team);

            // Team stream only emits the supervisor final result (or an error
            // frame) and always terminates with stream_end.
            BlockingQueue<String> frames = new LinkedBlockingQueue<>();
            team.stream("{\"query\":\"hello\",\"conversation_id\":\"bridge-2\"}",
                    (type, payloadJson) -> frames.add(type));
            assertTrue(frames.contains("stream_end"), frames.toString());
        }

        // After close the handle is gone; unknown handles report 120600.
        assertHandleGone(handle);
    }

    /** close 之后 handle 失效：listAgents 报 120600，destroy 幂等。 */
    private static void assertHandleGone(long handle) throws Exception {
        JsonNode afterClose = JSON.readTree(JniMultiAgent.nativeListAgents(handle));
        assertEquals("error", afterClose.path("result_type").asText());
        assertEquals(120600, afterClose.path("code").asInt());

        JsonNode unknown = JSON.readTree(JniMultiAgent.nativeListAgents(0L));
        assertEquals("error", unknown.path("result_type").asText());
        assertEquals(120600, unknown.path("code").asInt());

        JsonNode destroyed = JSON.readTree(JniMultiAgent.nativeDestroy(handle));
        assertEquals("ok", destroyed.path("result_type").asText());
        assertEquals(false, destroyed.path("removed").asBoolean(true));
    }


    /** 不可达模型时 invoke 必须快速失败并抛 MultiAgentException，不能挂住。 */
    private static void assertInvokeFailsFast(MultiAgentTeam team) throws Exception {
        ExecutorService executor = Executors.newFixedThreadPool(1);
        try {
            Future<Boolean> future = executor.submit(() -> {
                try {
                    team.invoke("{\"query\":\"hello\",\"conversation_id\":\"bridge-1\"}");
                    return false;
                } catch (MultiAgentException expected) {
                    return true;
                }
            });
            assertTrue(future.get(30, TimeUnit.SECONDS),
                    "unreachable model must surface a MultiAgentException");
        } finally {
            executor.shutdownNow();
        }
    }


    @Test
    void invalidSpecReturnsPayloadError() throws Exception {
        JsonNode result = JSON.readTree(
                JniMultiAgent.nativeCreate("{\"kind\":\"hierarchical\"}"));
        assertEquals("error", result.path("result_type").asText());
        assertEquals(120603, result.path("code").asInt());
    }

    @Test
    void agentRuntimeDefaultsToReactAndCanBeSelected() {
        String suffix = UUID.randomUUID().toString().substring(0, 8);
        ObjectNode spec = JSON.createObjectNode();
        spec.put("apiVersion", 1);
        spec.put("kind", "hierarchical");
        spec.set("card", card("team-" + suffix));
        spec.putObject("config").set("supervisor_agent", card("sup-" + suffix));

        try (MultiAgentTeam team = MultiAgentTeam.create(spec.toString())) {
            assertEquals(AgentRuntime.REACT, team.agentRuntime());
        }

        spec.put("agentRuntime", "duplex");
        try (MultiAgentTeam team = MultiAgentTeam.create(spec.toString())) {
            assertEquals(AgentRuntime.DUPLEX, team.agentRuntime());
        }
    }

    @Test
    void duplexRuntimeIsRejectedForHandoffTeams() throws Exception {
        String suffix = UUID.randomUUID().toString().substring(0, 8);
        ObjectNode spec = JSON.createObjectNode();
        spec.put("apiVersion", 1);
        spec.put("kind", "handoff");
        spec.put("agentRuntime", "duplex");
        spec.set("card", card("handoff-" + suffix));

        JsonNode result = JSON.readTree(JniMultiAgent.nativeCreate(spec.toString()));
        assertEquals("error", result.path("result_type").asText());
        assertTrue(result.path("message").asText("").contains("hierarchical"),
                result.toString());
    }

    private static ObjectNode card(String id) {
        ObjectNode card = JSON.createObjectNode();
        card.put("id", id);
        card.put("name", id);
        card.put("description", id);
        return card;
    }

    private static ObjectNode workerCard(String id) {
        ObjectNode card = card(id);
        ObjectNode input = JSON.createObjectNode();
        input.put("type", "object");
        input.putArray("required").add("query");
        input.putObject("properties").putObject("query").put("type", "string");
        card.set("input_params", input);
        return card;
    }

    private static ObjectNode reactMember(ObjectNode card) {
        ObjectNode member = JSON.createObjectNode();
        member.put("apiVersion", 1);
        member.put("kind", "react");
        member.set("card", card);
        ObjectNode config = member.putObject("config");
        config.put("model_name", "unreachable");
        config.put("model_provider", "openai");
        config.put("api_key", "x");
        config.put("api_base", "http://127.0.0.1:1/v1");
        ArrayNode prompt = config.putArray("prompt_template");
        prompt.addObject().put("role", "system").put("content", "worker");
        config.put("prompt_mode", "full");
        config.put("max_iterations", 1);
        config.set("model_client_config", modelClient());
        config.set("model_config_obj", modelRequest());
        member.putArray("toolCards");
        return member;
    }

    private static ObjectNode supervisorMember(ObjectNode supervisorCard,
                                               ObjectNode... workers) {
        ObjectNode member = JSON.createObjectNode();
        member.put("apiVersion", 1);
        member.put("kind", "supervisor");
        member.set("card", supervisorCard);
        ArrayNode agents = member.putArray("agents");
        for (ObjectNode worker : workers) {
            agents.add(worker);
        }
        member.set("modelClient", modelClient());
        member.set("modelRequest", modelRequest());
        member.put("systemPrompt", "Delegate to the worker agents.");
        member.put("maxIterations", 1);
        member.put("maxParallelSubAgents", 2);
        return member;
    }

    @Test
    void duplexTurnApiRejectsReactTeams() {
        String suffix = UUID.randomUUID().toString().substring(0, 8);
        ObjectNode spec = JSON.createObjectNode();
        spec.put("apiVersion", 1);
        spec.put("kind", "hierarchical");
        spec.set("card", card("team-react-turn-" + suffix));
        ObjectNode config = spec.putObject("config");
        ObjectNode supervisorCard = card("sup-react-turn-" + suffix);
        config.set("supervisor_agent", supervisorCard);

        try (MultiAgentTeam team = MultiAgentTeam.create(spec.toString())) {
            team.addAgent(supervisorMember(supervisorCard,
                    workerCard("worker-react-turn-" + suffix)).toString());
            DuplexTeamRuntime runtime = team.duplexRuntime();
            MultiAgentException error = assertThrows(MultiAgentException.class,
                    () -> runtime.startTurn("sess-react", "{\"query\":\"hi\"}"));
            assertEquals("TEAM_DUPLEX_DISABLED", error.status());
        }
    }

    @Test
    void duplexTurnApiStartsListsCancelsAndStreamsEvents() throws Exception {
        String suffix = UUID.randomUUID().toString().substring(0, 8);
        String sessionId = "sess-duplex-" + suffix;
        ObjectNode spec = JSON.createObjectNode();
        spec.put("apiVersion", 1);
        spec.put("kind", "hierarchical");
        spec.put("agentRuntime", "duplex");
        spec.set("card", card("team-duplex-turn-" + suffix));
        ObjectNode config = spec.putObject("config");
        ObjectNode supervisorCard = card("sup-duplex-turn-" + suffix);
        config.set("supervisor_agent", supervisorCard);
        ObjectNode duplex = config.putObject("duplex");
        duplex.put("lateResultPolicy", "merge");

        try (MultiAgentTeam team = MultiAgentTeam.create(spec.toString())) {
            team.addAgent(duplexSupervisorMember(supervisorCard,
                    workerCard("worker-duplex-turn-" + suffix)).toString());
            assertEquals(AgentRuntime.DUPLEX, team.agentRuntime());

            DuplexTeamRuntime runtime = team.duplexRuntime();
            BlockingQueue<String> events = new LinkedBlockingQueue<>();
            runtime.setListener(events::add);

            TeamTurnHandle turn = runtime.startTurn(sessionId, "{\"query\":\"hi\"}");
            assertNotNull(turn.turnId());
            assertNotNull(turn.status());

            String event = events.poll(10, TimeUnit.SECONDS);
            assertNotNull(event, "a TURN_* event must reach the listener");
            assertTrue(event.contains("\"turnId\""), event);

            List<TeamTurnSnapshot> turns = runtime.listTurns(sessionId);
            assertEquals(1, turns.size(), turns.toString());
            assertEquals(turn.turnId(), turns.get(0).turnId());

            TeamTurnSnapshot snapshot = runtime.status(turn.turnId());
            assertNotNull(snapshot.status());
            assertFalse(snapshot.turnSessionId().isEmpty());

            boolean cancelled = runtime.cancelTurn(turn.turnId());
            TeamTurnSnapshot after = runtime.status(turn.turnId());
            if (cancelled) {
                assertEquals(TeamTurnStatus.CANCELLED, after.status(),
                        "first cancel wins");
            } else {
                assertTrue(after.status().isTerminal(),
                        "cancel returned false only for a terminal turn: " + after.status());
            }
            assertTrue(runtime.sweep() >= 0);
        }
    }

    private static ObjectNode duplexSupervisorMember(ObjectNode supervisorCard,
                                                     ObjectNode... workers) {
        ObjectNode member = supervisorMember(supervisorCard, workers);
        member.put("kind", "duplex_supervisor");
        return member;
    }

    private static ObjectNode modelClient() {
        ObjectNode client = JSON.createObjectNode();
        client.put("client_id", "client-" + UUID.randomUUID());
        client.put("client_provider", "openai");
        client.put("api_key", "x");
        client.put("api_base", "http://127.0.0.1:1/v1");
        client.put("timeout", 1.0);
        client.put("max_retries", 0);
        client.put("verify_ssl", false);
        return client;
    }

    private static ObjectNode modelRequest() {
        ObjectNode request = JSON.createObjectNode();
        request.put("model", "unreachable");
        request.put("temperature", 0.0);
        request.put("top_p", 1.0);
        request.put("max_tokens", 64);
        return request;
    }
}
