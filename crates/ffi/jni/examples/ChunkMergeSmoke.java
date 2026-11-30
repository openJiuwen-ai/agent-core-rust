import com.openjiuwen.core.foundation.llm.schema.AssistantMessageChunk;
import com.openjiuwen.core.foundation.llm.schema.ToolCall;

import java.util.List;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;
/**
 * Phase 3d-2 runtime smoke for the Rust chunk-merge sink.
 *
 * <p>Builds two {@link AssistantMessageChunk} instances with content + a
 * tool-call delta fragment each, calls {@link AssistantMessageChunk#merge},
 * and asserts the Rust merger concatenated content + bucketed the tool-call
 * fragments by index (concatenated arguments, preserved name/id).
 *
 * <p>No {@link UnsatisfiedLinkError} (nativeMergeChunks registered in
 * JNI_OnLoad) and no fallback (the {@code merge} catch path stays silent)
 * means step 3d-2 passes. Pure-local — no network.
 *
 * <p>Run:
 * <pre>
 *   java -cp <agent-core-rust jar>:<jackson-databind>:<jackson-core>:\
 *          <jackson-annotations>:<gson> \
 *        -Djava.library.path=<dir of libjiuwenrust_jni.so> \
 *        ChunkMergeSmoke
 * </pre>
 */
public class ChunkMergeSmoke {
    private static final Logger LOG = LoggerFactory.getLogger(ChunkMergeSmoke.class);
    public static void main(String[] args) {
        AssistantMessageChunk left = AssistantMessageChunk.builder()
                .content("hel")
                .toolCalls(List.of(
                        ToolCall.builder()
                                .index(0)
                                .id("call_1")
                                .type("function")
                                .name("search")
                                .arguments("{\"q\":")
                                .build()
                ))
                .build();

        AssistantMessageChunk right = AssistantMessageChunk.builder()
                .content("lo")
                .toolCalls(List.of(
                        ToolCall.builder()
                                .index(0)
                                .arguments(" \"hi\"}")
                                .build()
                ))
                .finishReason("stop")
                .build();

        AssistantMessageChunk merged = left.merge(right);

        if (merged.getContent() == null || !"hello".equals(merged.getContent())) {
            throw new IllegalStateException("merge content wrong: " + merged.getContent());
        }
        if (merged.getToolCalls() == null || merged.getToolCalls().size() != 1) {
            throw new IllegalStateException("merge tool_calls size wrong: "
                    + (merged.getToolCalls() == null ? "null" : merged.getToolCalls().size()));
        }
        ToolCall tc = merged.getToolCalls().get(0);
        if (!"search".equals(tc.getName())) {
            throw new IllegalStateException("merge tool name lost: " + tc.getName());
        }
        if (!"call_1".equals(tc.getId())) {
            throw new IllegalStateException("merge tool id lost: " + tc.getId());
        }
        if (!"{\"q\": \"hi\"}".equals(tc.getArguments())) {
            throw new IllegalStateException("merge arguments not concatenated: " + tc.getArguments());
        }
        if (!"stop".equals(merged.getFinishReason())) {
            throw new IllegalStateException("merge finish_reason lost: " + merged.getFinishReason());
        }

        LOG.info("[smoke] merge OK: content=" + merged.getContent()
                + " tool=" + tc.getName() + " args=" + tc.getArguments()
                + " finish=" + merged.getFinishReason());
        LOG.info("[smoke] STEP 3d-2 PASS — Rust chunk-merge sink live");
    }
}
