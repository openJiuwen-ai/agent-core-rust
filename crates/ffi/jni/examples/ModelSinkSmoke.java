import com.fasterxml.jackson.databind.JsonNode;
import com.fasterxml.jackson.databind.ObjectMapper;

import com.openjiuwen.core.foundation.llm.Model;
import com.openjiuwen.core.foundation.llm.schema.AssistantMessage;
import com.openjiuwen.core.foundation.llm.schema.AssistantMessageChunk;
import com.openjiuwen.core.foundation.llm.schema.BaseMessage;
import com.openjiuwen.core.foundation.llm.schema.ModelClientConfig;
import com.openjiuwen.core.foundation.llm.schema.ModelRequestConfig;
import com.openjiuwen.core.foundation.llm.schema.UserMessage;

import java.nio.file.Files;
import java.nio.file.Path;
import java.util.List;
import java.util.Map;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;
/**
 * Phase 3d-1 runtime smoke for the Rust LLM {@code Model} sink.
 *
 * <p>Loads {@code libjiuwenrust_jni.so}, reads the gitignored
 * {@code apiconfig.json} from disk (NEVER committed), builds a
 * {@link ModelClientConfig} for DashScope (OpenAI-compatible endpoint), then
 * {@code new Model(config, requestConfig).invoke(messages, null, ..., Map.of())}
 * and asserts the returned {@link AssistantMessage} has non-empty content.
 *
 * <p>No {@link UnsatisfiedLinkError} (natives registered) and no
 * {@link UnsupportedOperationException} (Rust path is live) means step 3d-1
 * passes. Real network — one HTTP round trip to DashScope.
 *
 * <p>Run:
 * <pre>
 *   java -cp <agent-core-rust jar>:<jackson-databind>:<jackson-core>:\
 *          <jackson-annotations>:<slf4j-api>:<gson>:<reactor-core>:\
 *          <reactive-streams> \
 *        -Djava.library.path=<dir of libjiuwenrust_jni.so> \
 *        ModelSinkSmoke <path-to-apiconfig.json>
 * </pre>
 */
public class ModelSinkSmoke {
    private static final Logger LOG = LoggerFactory.getLogger(ModelSinkSmoke.class);
    private static final ObjectMapper JSON = new ObjectMapper();

    public static void main(String[] args) throws Exception {
        SmokeConfig cfg = readConfig(args);
        LOG.info("[smoke] provider=" + cfg.provider() + " model=" + cfg.modelName()
                + " apiBase=" + cfg.apiBase() + " (key redacted)");

        // The NativeLibLoader static block in JniModelClient loads the .so; this
        // throws UnsatisfiedLinkError if the native methods aren't registered.
        Model model = buildModel(cfg);
        LOG.info("[smoke] Rust Model built (JniModelClient handle created)");

        List<BaseMessage> messages = List.of(
                new UserMessage("Reply with exactly the word PONG and nothing else.")
        );
        AssistantMessage result = invokeOnce(model, messages);

        if (result == null) {
            throw new IllegalStateException("invoke returned null AssistantMessage");
        }
        String content = result.getContent() == null ? "" : result.getContent().toString();
        LOG.info("[smoke] invoke OK: role=" + result.getRole()
                + " content=" + (content.length() > 200 ? content.substring(0, 200) + "..." : content)
                + " finishReason=" + result.getFinishReason());
        if (content.isBlank()) {
            throw new IllegalStateException("invoke returned empty content");
        }

        // Also exercise the streaming path (same Rust sink, nativeStream →
        // Model::stream_with_config). Collects all chunks into a JSON array
        // on the Rust side; Java deserializes to a List and iterates.
        java.util.Iterator<AssistantMessageChunk> chunks = model.stream(
                new Model.CallSpec(messages, null, null, null, null, null, null, null, null, Map.of()));
        int chunkCount = 0;
        StringBuilder streamContent = new StringBuilder();
        while (chunks.hasNext()) {
            AssistantMessageChunk c = chunks.next();
            chunkCount++;
            if (c.getContent() != null) {
                streamContent.append(c.getContent());
            }
        }
        if (chunkCount == 0) {
            throw new IllegalStateException("stream returned zero chunks");
        }
        LOG.info("[smoke] stream OK: " + chunkCount + " chunks, content="
                + (streamContent.length() > 80 ? streamContent.substring(0, 80) + "..." : streamContent));

        LOG.info("[smoke] STEP 3d-1 PASS — Rust LLM sink live end-to-end (invoke + stream)");
    }

    /** 冒烟配置：从 apiconfig.json 读出的五项。 */
    private record SmokeConfig(String provider, String apiKey, String apiBase,
            String modelName, boolean verifySsl) {
    }

    /** 读配置：默认路径与 RunnerAgentSmoke 一致。 */
    private static SmokeConfig readConfig(String[] args) throws Exception {
        String configPath = args.length >= 1 ? args[0]
                : "/home/liwei/code/Jiuwen-BBP/openjiuwen_demo/apiconfig.json";
        JsonNode cfg = JSON.readTree(Files.readString(Path.of(configPath)));
        boolean verifySsl = !cfg.has("LLM_SSL_VERIFY")
                || !"False".equalsIgnoreCase(cfg.get("LLM_SSL_VERIFY").asText());
        return new SmokeConfig(cfg.get("MODEL_PROVIDER").asText(), cfg.get("API_KEY").asText(),
                cfg.get("API_BASE").asText(), cfg.get("MODEL_NAME").asText(), verifySsl);
    }

    /** 非流式调用一次（其余参数走默认）。 */
    private static AssistantMessage invokeOnce(Model model, List<BaseMessage> messages) throws Exception {
        return model.invoke(
                new Model.CallSpec(messages, null, null, null, null, null, null, null, null, Map.of()));
    }


    /** 组装 Rust 侧 Model（内嵌 client/config）。 */
    private static Model buildModel(SmokeConfig cfg) {
        ModelClientConfig clientConfig = ModelClientConfig.builder()
                .clientProvider(cfg.provider())
                .apiKey(cfg.apiKey())
                .apiBase(cfg.apiBase())
                .timeout(60.0)
                .maxRetries(2)
                .verifySsl(cfg.verifySsl())
                .build();
        ModelRequestConfig requestConfig = ModelRequestConfig.builder()
                .modelName(cfg.modelName())
                .build();
        return new Model(clientConfig, requestConfig);
    }

}
