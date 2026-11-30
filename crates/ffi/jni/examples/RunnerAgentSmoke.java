import com.fasterxml.jackson.databind.JsonNode;
import com.fasterxml.jackson.databind.ObjectMapper;
import com.fasterxml.jackson.databind.node.ObjectNode;

import com.openjiuwen.core.foundation.llm.schema.ModelClientConfig;
import com.openjiuwen.core.foundation.llm.schema.ModelRequestConfig;
import com.openjiuwen.core.runner.Runner;
import com.openjiuwen.jni.JniReActAgent;

import java.nio.file.Files;
import java.nio.file.Path;
import java.util.Iterator;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;
/**
 * Phase 3d-4 runtime smoke for the Rust agent-execution sink behind
 * {@code Runner.runAgent} / {@code runAgentStreaming}.
 *
 * <p>Loads {@code libjiuwenrust_jni.so}, reads the gitignored
 * {@code apiconfig.json} from disk (NEVER committed), registers a
 * {@link JniReActAgent} with a DashScope-backed {@link ModelClientConfig}, then
 * invokes it through the Java {@link Runner} facade:
 * {@code Runner.runAgent(id, {query}, null, null)} and
 * {@code Runner.runAgentStreaming(id, {query}, null, null, List.of())}.
 *
 * <p>No {@link UnsatisfiedLinkError} (natives registered) and no
 * {@link UnsupportedOperationException} (Rust path is live) means step 3d-4
 * passes. Real network - the ReAct loop makes one HTTP round trip to DashScope.
 *
 * <p>Run:
 * <pre>
 *   java -cp <agent-core-rust jar>:<jackson-databind>:<jackson-core>:\
 *          <jackson-annotations>:<slf4j-api>:<gson>:<reactor-core>:\
 *          <reactive-streams> \
 *        -Djava.library.path=<dir of libjiuwenrust_jni.so> \
 *        RunnerAgentSmoke <path-to-apiconfig.json>
 * </pre>
 */
public class RunnerAgentSmoke {
    private static final Logger LOG = LoggerFactory.getLogger(RunnerAgentSmoke.class);
    private static final ObjectMapper JSON = new ObjectMapper();

    public static void main(String[] args) throws Exception {
        String configPath = args.length >= 1 ? args[0]
                : "/home/liwei/code/Jiuwen-BBP/openjiuwen_demo/apiconfig.json";

        JsonNode cfg = JSON.readTree(Files.readString(Path.of(configPath)));
        String apiBase = cfg.get("API_BASE").asText();
        String apiKey = cfg.get("API_KEY").asText();
        String provider = cfg.get("MODEL_PROVIDER").asText();
        String modelName = cfg.get("MODEL_NAME").asText();
        boolean verifySsl = !cfg.has("LLM_SSL_VERIFY")
                || !"False".equalsIgnoreCase(cfg.get("LLM_SSL_VERIFY").asText());

        LOG.info("[smoke] provider=" + provider + " model=" + modelName
                + " apiBase=" + apiBase + " (key redacted)");

        ObjectNode reactConfig = buildReactConfig(provider, apiKey, apiBase, modelName, verifySsl);

        // NativeLibLoader static block in JniReActAgent loads the .so; this
        // throws UnsatisfiedLinkError if the native methods aren't registered.
        JniReActAgent agent = new JniReActAgent("smoke-react", "SmokeReAct", "smoke react agent");
        agent.configure(JSON.writeValueAsString(reactConfig));
        LOG.info("[smoke] JniReActAgent registered (id=smoke-react)");

        // ---- Non-streaming runAgent ----
        Map<String, Object> inputs = new LinkedHashMap<>();
        inputs.put("query", "Reply with exactly the word PONG and nothing else.");
        Map<String, Object> resultMap = runAgentResultMap(inputs);
        Object output = resultMap.get("output");
        String outputStr = output == null ? "" : String.valueOf(output);
        LOG.info("[smoke] runAgent OK: result_type=" + resultMap.get("result_type")
                + " output=" + (outputStr.length() > 200 ? outputStr.substring(0, 200) + "..." : outputStr));
        if (outputStr.isBlank()) {
            throw new IllegalStateException("runAgent returned empty output");
        }

        // ---- Streaming runAgentStreaming ----
        // Collects all chunks on the Rust side; Java iterates the JSON array.
        // We only assert the call doesn't throw (the react stream emits
        // {type, payload} chunks whose shape isn't reduced to {output} here).
        Iterator<Object> stream = Runner.runAgentStreaming("smoke-react", inputs, null, null, List.of());
        int chunkCount = 0;
        while (stream.hasNext()) {
            stream.next();
            chunkCount++;
        }
        LOG.info("[smoke] runAgentStreaming OK: " + chunkCount + " chunks");

        agent.destroy();
        LOG.info("[smoke] STEP 3d-4 PASS - Runner.runAgent/runAgentStreaming route to Rust agent sink");
    }

    /** 跑一次非流式 runAgent 并确认返回 Map，取出 output。 */
    private static Map<String, Object> runAgentResultMap(Map<String, Object> inputs) {
        Object result = Runner.runAgent("smoke-react", inputs, null, null);
        if (!(result instanceof Map<?, ?>)) {
            throw new IllegalStateException("runAgent returned non-Map: "
                    + (result == null ? "null" : result.getClass().getName()));
        }
        @SuppressWarnings("unchecked")
        Map<String, Object> resultMap = (Map<String, Object>) result;
        return resultMap;
    }


    /** 组装 ReAct 配置 JSON（含内嵌 model client/config）。 */
    private static ObjectNode buildReactConfig(String provider, String apiKey, String apiBase,
            String modelName, boolean verifySsl) {
        ModelClientConfig clientConfig = ModelClientConfig.builder()
                .clientProvider(provider)
                .apiKey(apiKey)
                .apiBase(apiBase)
                .timeout(60.0)
                .maxRetries(2)
                .verifySsl(verifySsl)
                .build();
        ModelRequestConfig requestConfig = ModelRequestConfig.builder()
                .modelName(modelName)
                .build();

        ObjectNode reactConfig = JSON.createObjectNode();
        reactConfig.put("model_name", modelName);
        reactConfig.put("model_provider", provider);
        reactConfig.put("api_key", apiKey);
        reactConfig.put("api_base", apiBase);
        reactConfig.put("max_iterations", 1);
        reactConfig.set("model_client_config", JSON.valueToTree(clientConfig));
        reactConfig.set("model_config_obj", JSON.valueToTree(requestConfig));
        return reactConfig;
    }

}
