package com.openjiuwen.jni;

/**
 * JNI bridge for the simple heuristic token counter.
 *
 * <p>The tokenisation heuristic (CJK chars * 8 + others, /4) and the
 * message/tool framing live in Rust at {@code jni_token_counter.rs}. The Java
 * {@code SimpleTokenCounter} is a thin delegator that serialises messages/tools
 * to JSON and calls these native methods. No behavioural logic lives in Java
 * (core rule: Rust implements behaviour, Java is a thin delegation glue layer).
 *
 * <p>The native methods are registered by Rust {@code JNI_OnLoad}.
 */
public final class JniTokenCounter {

    static {
        NativeLibLoader.load();
    }

    private JniTokenCounter() {
    }

    /**
     * Count tokens in a plain text string via the Rust CJK heuristic.
     *
     * @param text the text to count
     * @return the estimated token count
     */
    public static native int nativeCount(String text);

    /**
     * Count tokens across a JSON-serialised list of {@code BaseMessage}.
     *
     * @param messagesJson SNAKE_CASE JSON array of messages
     * @return the estimated total token count
     */
    public static native int nativeCountMessages(String messagesJson);

    /**
     * Count tokens across a JSON-serialised list of {@code ToolInfo}.
     *
     * @param toolsJson SNAKE_CASE JSON array of tool definitions
     * @return the estimated total token count
     */
    public static native int nativeCountTools(String toolsJson);
}
