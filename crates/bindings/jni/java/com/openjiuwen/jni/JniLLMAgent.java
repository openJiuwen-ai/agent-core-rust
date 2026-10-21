package com.openjiuwen.jni;

import com.google.gson.Gson;
import java.util.Map;

/** JSON boundary for Rust LLMAgent and the same LongTermMemory instance. */
public final class JniLLMAgent {
    private static final Gson GSON = new Gson();
    private final String agentId;

    public JniLLMAgent(String configJson, String memoryJson) {
        // JNI_OnLoad resolves this class while registering methods. Loading
        // here avoids re-entering NativeLibLoader from class initialization.
        NativeLibLoader.load();
        String result = nativeCreate(configJson, memoryJson);
        Map<?, ?> parsed = GSON.fromJson(result, Map.class);
        if (parsed == null || parsed.get("agent_id") == null) {
            // Native parse errors deliberately exclude supplied configuration.
            throw new IllegalArgumentException(parsed == null ? "LLMAgent creation failed" : String.valueOf(parsed.get("message")));
        }
        agentId = String.valueOf(parsed.get("agent_id"));
    }

    private static native String nativeCreate(String configJson, String memoryJson);
    public native String invoke(String inputsJson, String conversationId);
    public native String waitForMemory();
    public native String searchMemory(String query, String userId, String scopeId, int limit);
    public native String destroy();
}
