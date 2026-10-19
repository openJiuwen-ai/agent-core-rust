package com.openjiuwen.jni;

/**
 * JSON callback surface for duplex {@code TaskMatcher} bridged into rust
 * {@code MatcherRegistry}. Mirrors the shape used by {@link JniTaskExecutor}.
 */
public interface JniTaskMatcher {

    String getMatcherId();

    int getPriority();

    /**
     * @param query       user query
     * @param contextJson minimal MatchContext ({@code sessionId}, {@code historyQueries}, …)
     * @return MatchResult JSON (camelCase record fields)
     */
    String match(String query, String contextJson);

    /**
     * @param resultJson  MatchResult JSON
     * @param contextJson MatchContext JSON
     * @param taskJson    Task JSON (may be {@code null}/empty)
     * @return JSON array of ToolCall objects
     */
    String buildToolCalls(String resultJson, String contextJson, String taskJson);
}
