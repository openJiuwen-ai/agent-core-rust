package com.openjiuwen.jni;

/**
 * Callback interface for true streaming of ReActAgent output.
 *
 * Rust calls {@link #onChunk(String, String)} for each OutputSchema chunk
 * as the ReAct loop produces it (token-by-token for LLM output, tool calls,
 * tool results, reasoning, usage, final answer), instead of collecting all
 * chunks and returning them at once.
 *
 * <p><b>Threading:</b> {@code onChunk} is invoked on a tokio worker thread
 * (attached to the JVM via {@code attach_current_thread_permanently}),
 * not the thread that called {@code streamCb}. Implementations must be
 * thread-safe (e.g. synchronize on the output sink).
 */
public interface JniStreamCallback {
    /**
     * Receive one stream chunk.
     *
     * @param type         chunk type: "llm_output" | "llm_reasoning" | "llm_usage" |
     *                     "tool_call" | "tool_result" | "answer" | "error"
     * @param payloadJson  JSON string of the chunk's payload
     */
    void onChunk(String type, String payloadJson);
}
