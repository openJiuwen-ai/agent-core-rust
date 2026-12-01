import com.fasterxml.jackson.databind.JsonNode;
import com.fasterxml.jackson.databind.ObjectMapper;
import com.fasterxml.jackson.databind.node.ObjectNode;

import com.openjiuwen.core.foundation.llm.schema.ModelClientConfig;
import com.openjiuwen.core.foundation.llm.schema.ModelRequestConfig;
import com.openjiuwen.jni.JniControllerAgent;

import java.nio.file.Files;
import java.nio.file.Path;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;
/**
 * Phase 3d-6 runtime smoke for the Rust controller-execution sink behind
 * {@link JniControllerAgent}.
 *
 * <p>Loads {@code libjiuwenrust_jni.so}, reads the gitignored
 * {@code apiconfig.json} from disk (NEVER committed), builds a
 * {@link JniControllerAgent} whose config carries a DashScope-backed
 * {@code react_config} (so {@code ctrl_native_create} wires the built-in
 * ReAct task executor for the default task type), then invokes it with a plain
 * query and asserts a non-empty answer comes back.
 *
 * <p>This exercises the controller execution path that was a stub before 3d-6:
 * {@code Controller.stream} now submits a default task, {@code TaskScheduler}
 * actually dispatches it to the registered executor, and
 * {@code ReactTaskExecutor} runs the proven {@code ReActAgent} ReAct loop
 * (3d-4) and emits a {@code task_completion} chunk that the scheduler writes to
 * the session stream. No {@link UnsatisfiedLinkError} (natives registered) and
 * no {@link UnsupportedOperationException} / timeout (Rust execution path is
 * live) means step 3d-6 passes. Real network - the ReAct loop makes one HTTP
 * round trip to DashScope.
 *
 * <p>Run:
 * <pre>
 *   java -cp <agent-core-rust jar>:<jackson-databind>:<jackson-core>:\
 *          <jackson-annotations>:<slf4j-api>:<gson>:<reactor-core>:\
 *          <reactive-streams> \
 *        -Djava.library.path=<dir of libjiuwenrust_jni.so> \
 *        ControllerAgentSmoke <path-to-apiconfig.json>
 * </pre>
 */
public class ControllerAgentSmoke {
    private static final Logger LOG = LoggerFactory.getLogger(ControllerAgentSmoke.class);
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

        String controllerConfigJson = buildControllerConfig(
                provider, apiKey, apiBase, modelName, verifySsl);

        // NativeLibLoader static block in JniControllerAgent loads the .so;
        // this throws UnsatisfiedLinkError if natives aren't registered.
        JniControllerAgent agent = new JniControllerAgent(
                "smoke-controller", "SmokeController", "smoke controller agent",
                controllerConfigJson);
        LOG.info("[smoke] JniControllerAgent created (id=" + agent.getAgentId() + ")");

        // ---- Non-streaming invoke ----
        ObjectNode inputs = JSON.createObjectNode();
        inputs.put("query", "Reply with exactly the word PONG and nothing else.");

        String resultJson = agent.invoke(JSON.writeValueAsString(inputs), null);
        JsonNode result = JSON.readTree(resultJson);

        // jni_result_or_error returns the raw ControllerOutput on Ok, or
        // {code, message, result_type:"error"} on Err.
        if ("error".equals(result.path("result_type").asText())) {
            throw new IllegalStateException("invoke returned error: " + resultJson);
        }

        String output = extractFirstText(result);
        LOG.info("[smoke] invoke OK: output=" + output);
        if (output.isBlank()) {
            throw new IllegalStateException("invoke returned empty output: " + resultJson);
        }

        agent.destroy();
        LOG.info("[smoke] STEP 3d-6 PASS - JniControllerAgent.invoke routes through the "
                + "Rust controller execution sink (default-task submit -> scheduler dispatch -> "
                + "ReAct executor -> session stream)");
    }

    /** 组装 ControllerConfig（react_config 内嵌 model client/config）。 */
    private static String buildControllerConfig(String provider, String apiKey, String apiBase,
            String modelName, boolean verifySsl) throws Exception {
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

        ObjectNode controllerConfig = JSON.createObjectNode();
        controllerConfig.put("default_task_type", "react");
        controllerConfig.put("stream_first_frame_timeout", 60.0);
        controllerConfig.put("schedule_interval", 0.2);
        controllerConfig.set("react_config", reactConfig);
        return JSON.writeValueAsString(controllerConfig);
    }


    /** Walk the ControllerOutput JSON tree for the first non-blank DataFrame text. */
    private static String extractFirstText(JsonNode node) {
        if (node == null || node.isNull()) {
            return "";
        }
        return searchText(node);
    }

    /**
     * 按节点类型分派文本查找。
     *
     * @param node 待遍历节点（非 null）
     * @return 第一个非空文本；找不到返回空串
     */
    private static String searchText(JsonNode node) {
        if (node.isObject()) {
            return searchObjectText(node);
        }
        if (node.isArray()) {
            return searchChildrenText(node);
        }
        return "";
    }

    /**
     * 对象节点：先看自身的 {@code text} 字段，再递归子节点。
     *
     * @param node 对象节点
     * @return 第一个非空文本；找不到返回空串
     */
    private static String searchObjectText(JsonNode node) {
        JsonNode text = node.get("text");
        if (text != null && text.isTextual() && !text.asText().isBlank()) {
            return text.asText();
        }
        return searchChildrenText(node);
    }

    /**
     * 依次递归子节点，返回第一个非空文本。
     *
     * @param node 父节点
     * @return 第一个非空文本；找不到返回空串
     */
    private static String searchChildrenText(JsonNode node) {
        for (JsonNode child : node) {
            String found = extractFirstText(child);
            if (!found.isBlank()) {
                return found;
            }
        }
        return "";
    }
}
