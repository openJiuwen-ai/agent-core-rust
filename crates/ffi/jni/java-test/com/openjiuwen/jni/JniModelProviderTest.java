package com.openjiuwen.jni;

import com.openjiuwen.core.foundation.llm.schema.ModelClientConfig;
import com.openjiuwen.core.singleagent.ReActAgent;
import com.openjiuwen.core.singleagent.agents.ReActAgentConfig;
import com.openjiuwen.core.singleagent.schema.AgentCard;

import org.junit.jupiter.api.Test;

import java.util.Map;
import java.util.UUID;
import java.util.concurrent.atomic.AtomicInteger;

import static org.junit.jupiter.api.Assertions.assertDoesNotThrow;
import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

/**
 * CI-safe contract for {@link JniModelProvider}: registration semantics plus one
 * full ReAct loop driven entirely by a host callback (no model endpoint).
 */
class JniModelProviderTest {

    private static final JniModelProvider.HostModelCall STUB =
            requestJson -> "{\"role\":\"assistant\",\"content\":\"ok\",\"finish_reason\":\"stop\"}";

    private static String uniqueClientId(String prefix) {
        return prefix + "-" + UUID.randomUUID();
    }

    @Test
    void register_accepts_new_client_id() {
        assertDoesNotThrow(
                () -> JniModelProvider.register(uniqueClientId("jni-model-provider-test"), STUB));
    }

    @Test
    void register_rejects_duplicate_client_id() {
        String clientId = uniqueClientId("jni-model-provider-dup");
        JniModelProvider.register(clientId, STUB);

        assertThrows(IllegalStateException.class,
                () -> JniModelProvider.register(clientId, STUB));
    }

    @Test
    void register_rejects_blank_client_id() {
        assertThrows(IllegalStateException.class,
                () -> JniModelProvider.register("   ", STUB));
    }

    @Test
    void register_rejects_null_client_id() {
        assertThrows(IllegalStateException.class,
                () -> JniModelProvider.register(null, STUB));
    }

    @Test
    void register_rejects_null_callback() {
        assertThrows(IllegalStateException.class,
                () -> JniModelProvider.register(uniqueClientId("jni-model-provider-null"), null));
    }

    @Test
    void custom_provider_drives_one_react_loop() {
        String clientId = uniqueClientId("jni-model-provider-loop");
        AtomicInteger calls = new AtomicInteger();
        JniModelProvider.register(clientId, requestJson -> {
            calls.incrementAndGet();
            return "{\"role\":\"assistant\",\"content\":\"done\",\"finish_reason\":\"stop\"}";
        });

        ModelClientConfig clientConfig = ModelClientConfig.builder()
                .clientId(clientId)
                .clientProvider("Custom")
                .apiKey("")
                .apiBase("")
                .timeout(30)
                .build();
        ReActAgentConfig config = ReActAgentConfig.builder()
                .modelName("mock-model")
                .modelProvider("Custom")
                .modelClientConfig(clientConfig)
                .build();

        AgentCard card = new AgentCard();
        card.setName("jni_model_provider_ci");
        card.setDescription("custom provider bridge regression");

        ReActAgent agent = new ReActAgent(card);
        try {
            agent.configure(config);
            Object result = agent.invoke(
                    Map.of("query", "hi", "conversation_id", "jni-model-provider-conv"),
                    null);

            assertNotNull(result);
            assertEquals(1, calls.get(), "host callback must run exactly once");
            assertTrue(String.valueOf(result).contains("done"),
                    "result should carry the host answer, got: " + result);
        } finally {
            agent.destroy();
        }
    }
}
