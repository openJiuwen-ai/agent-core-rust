package com.openjiuwen.jni;

import com.fasterxml.jackson.databind.ObjectMapper;
import com.openjiuwen.core.foundation.llm.schema.AssistantMessageChunk;
import com.fasterxml.jackson.core.JsonProcessingException;

/**
 * JNI bridge for streaming assistant-message-chunk merging.
 *
 * <p>{@link AssistantMessageChunk#merge(AssistantMessageChunk)} delegates here so that
 * the actual fragment-merge logic (content merge, tool-call bucketing by
 * {@code index > id > name > anon} with pure-arguments / fallback-name heuristics,
 * finish_reason / parser_content / reasoning_content merge) runs in Rust on the
 * {@code openjiuwen_core} streaming merge path — the Java side only serializes the
 * two chunks to JSON, calls the native merger, and deserializes the result. No
 * behavioral logic lives in Java (core rule: Rust implements behavior, Java is a
 * thin delegation glue layer).
 *
 * <p>JSON at the boundary:
 * <ul>
 *   <li>{@code nativeMergeChunks(leftJson, rightJson)} — two
 *       {@link AssistantMessageChunk} JSON objects</li>
 *   <li>returns the merged {@link AssistantMessageChunk} as JSON</li>
 * </ul>
 *
 * <p>The native method is registered by Rust {@code JNI_OnLoad}. Until the Rust
 * merger is wired (step 3c), the native method is unlinked — calling
 * {@link AssistantMessageChunk#merge} will raise {@link UnsatisfiedLinkError},
 * which the caller catches and degrades gracefully.
 */
public final class JniChunkMerge {

    private static final ObjectMapper MAPPER = new ObjectMapper();

    static {
        NativeLibLoader.load();
    }

    private JniChunkMerge() {
    }

    /**
     * Merge two assistant message chunks via the Rust streaming merger.
     *
     * @param leftJson  JSON of the left {@link AssistantMessageChunk}
     * @param rightJson JSON of the right {@link AssistantMessageChunk}
     * @return JSON of the merged {@link AssistantMessageChunk}
     */
    public static native String nativeMergeChunks(String leftJson, String rightJson);

    /**
     * Serialize both chunks, call the native merger, deserialize the result.
     *
     * @param left  the base chunk
     * @param right the chunk to merge in
     * @return a new merged {@link AssistantMessageChunk}
     */
    public static AssistantMessageChunk mergeChunks(AssistantMessageChunk left,
                                                    AssistantMessageChunk right) {
        try {
            String leftJson = MAPPER.writeValueAsString(left);
            String rightJson = MAPPER.writeValueAsString(right);
            String resultJson = nativeMergeChunks(leftJson, rightJson);
            if (resultJson == null || resultJson.isEmpty()) {
                return left;
            }
            return MAPPER.readValue(resultJson, AssistantMessageChunk.class);
        } catch (JsonProcessingException t) {
            throw com.openjiuwen.core.common.exception.ErrorHelper.buildError(com.openjiuwen.core.common.exception.StatusCode.ERROR,
                    "JniChunkMerge.mergeChunks failed: " + t.getMessage(), null, t, java.util.Map.of());
        }
    }
}
