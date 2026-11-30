import com.openjiuwen.extensions.a2a.server.A2aAgentHandler;
import com.openjiuwen.extensions.a2a.server.A2aRequestContext;
import com.openjiuwen.extensions.a2a.server.OpenJiuwenA2aServer;

import java.util.Iterator;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;
/**
 * Demo A2A server - a stand-in for the future {@code jiuwen_media} agent.
 *
 * <p>Implements {@link A2aAgentHandler} and serves via the Rust-backed
 * {@link OpenJiuwenA2aServer} (a2a-server-lf / axum JSON-RPC, reached through
 * JNI). Verifies the full Rust-server + Java-handler round trip: a Rust
 * {@code probe_a2a} client posts to the endpoint, the LF server routes it to
 * {@code JavaExecutor}, which calls back into {@link #stream(Map, A2aRequestContext)}
 * and emits {@code response_chunk} + {@code response_result} artifacts.
 *
 * <p>Run:
 * <pre>
 *   # 1. build + install the agent-core-rust jar (provides OpenJiuwenA2aServer +
 *   #    JniA2aServer + the libjiuwenrust_jni.so native lib):
 *   ./build.sh
 *
 *   # 2. start this demo server (blocks):
 *   java -cp <agent-core-rust jar>:<jackson-databind>:<jackson-annotations>:\
 *          <slf4j-api>:<slf4j-simple>:<gson> \
 *        -Djava.library.path=<dir of libjiuwenrust_jni.so> \
 *        JiuwenMediaEchoDemo
 *
 *   # 3. from another shell, run the Rust probe against it:
 *   cargo run -p openjiuwen-core --example probe_a2a -- \
 *       --endpoint http://127.0.0.1:9998/a2a/jsonrpc/ --query "hello media"
 *   # expect: events (ArtifactUpdate x N + Task), final text "media: hello media"
 * </pre>
 */
public class JiuwenMediaEchoDemo {
    private static final Logger LOG = LoggerFactory.getLogger(JiuwenMediaEchoDemo.class);
    public static void main(String[] args) throws Exception {
        String host = "127.0.0.1";
        int port = 9998;
        // allow `java JiuwenMediaEchoDemo 9998` to override the port
        if (args.length >= 1) {
            port = Integer.parseInt(args[0]);
        }

        A2aAgentHandler handler = new EchoHandler();
        OpenJiuwenA2aServer server = OpenJiuwenA2aServer.builder(handler)
                .host(host)
                .port(port)
                .build();
        server.start();
        LOG.info("[demo] jiuwen_media echo server listening at "
                + server.getEndpoint() + " (agent='" + server.getAgentName() + "')");
        LOG.info("[demo] press Ctrl+C to stop");

        // block until interrupted
        Thread.currentThread().join();
    }

    /**
     * Echo handler: streams the query back word-by-word (one chunk per word)
     * prefixed with "media: ". For a single-word query it yields one chunk.
     */
    static final class EchoHandler implements A2aAgentHandler {
        @Override
        public String getAgentName() {
            return "jiuwen_media";
        }

        @Override
        public String getAgentDescription() {
            return "Demo media agent (echo) backed by the Rust A2A server";
        }

        @Override
        public Map<String, Object> invoke(Map<String, Object> inputs, A2aRequestContext ctx) throws Exception {
            String query = String.valueOf(inputs.getOrDefault("query", ""));
            Map<String, Object> result = new LinkedHashMap<>();
            result.put("output", "media: " + query);
            return result;
        }

        @Override
        public Iterator<Map<String, Object>> stream(Map<String, Object> inputs, A2aRequestContext ctx) throws Exception {
            String query = String.valueOf(inputs.getOrDefault("query", ""));
            String[] words = ("media: " + query).split(" ");
            List<Map<String, Object>> chunks = new java.util.ArrayList<>();
            for (String w : words) {
                Map<String, Object> chunk = new LinkedHashMap<>();
                chunk.put("output", w + " ");
                chunks.add(chunk);
            }
            return chunks.iterator();
        }

        @Override
        public void cancel(String taskId) {
            LOG.info("[demo] cancel requested for task " + taskId);
        }
    }
}
