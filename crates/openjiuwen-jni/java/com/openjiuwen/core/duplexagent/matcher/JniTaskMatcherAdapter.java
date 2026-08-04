/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent.matcher;

import com.google.gson.Gson;
import com.google.gson.GsonBuilder;
import com.google.gson.reflect.TypeToken;
import com.openjiuwen.core.controller.schema.Task;
import com.openjiuwen.core.foundation.llm.schema.ToolCall;
import com.openjiuwen.core.session.AgentSessionApi;
import com.openjiuwen.jni.JniTaskMatcher;

import java.lang.reflect.Type;
import java.util.Collections;
import java.util.List;
import java.util.Map;

/**
 * Wraps a Java {@link TaskMatcher} as a {@link JniTaskMatcher} for rust dual-write.
 */
public final class JniTaskMatcherAdapter implements JniTaskMatcher {

    private static final Gson GSON = new GsonBuilder().disableHtmlEscaping().create();
    private static final Type TOOL_CALL_LIST = new TypeToken<List<ToolCall>>() { }.getType();
    private static final Type STRING_LIST = new TypeToken<List<String>>() { }.getType();

    private final TaskMatcher delegate;

    public JniTaskMatcherAdapter(TaskMatcher delegate) {
        this.delegate = delegate;
    }

    @Override
    public String getMatcherId() {
        return delegate.getMatcherId();
    }

    @Override
    public int getPriority() {
        return delegate.getPriority();
    }

    @Override
    public String match(String query, String contextJson) {
        MatchContext ctx = hydrateContext(contextJson);
        MatchResult result = delegate.match(query, ctx);
        return GSON.toJson(result);
    }

    @Override
    public String buildToolCalls(String resultJson, String contextJson, String taskJson) {
        MatchResult result = GSON.fromJson(resultJson, MatchResult.class);
        MatchContext ctx = hydrateContext(contextJson);
        Task task = null;
        if (taskJson != null && !taskJson.isBlank()) {
            try {
                task = GSON.fromJson(taskJson, Task.class);
            } catch (RuntimeException ignored) {
                task = null;
            }
        }
        List<ToolCall> calls = delegate.buildToolCalls(result, ctx, task);
        return GSON.toJson(calls != null ? calls : List.of(), TOOL_CALL_LIST);
    }

    @SuppressWarnings("unchecked")
    private static MatchContext hydrateContext(String contextJson) {
        String sessionId = null;
        List<String> historyQueries = Collections.emptyList();
        boolean ua = false;
        if (contextJson != null && !contextJson.isBlank()) {
            try {
                Map<String, Object> map = GSON.fromJson(contextJson, Map.class);
                if (map != null) {
                    Object sid = map.get("sessionId");
                    if (sid == null) {
                        sid = map.get("session_id");
                    }
                    if (sid != null) {
                        sessionId = String.valueOf(sid);
                    }
                    Object hq = map.get("historyQueries");
                    if (hq == null) {
                        hq = map.get("history_queries");
                    }
                    if (hq != null) {
                        historyQueries = GSON.fromJson(GSON.toJson(hq), STRING_LIST);
                        if (historyQueries == null) {
                            historyQueries = Collections.emptyList();
                        }
                    }
                    Object uaFlag = map.get("sessionUaAtomicityEnabled");
                    if (uaFlag == null) {
                        uaFlag = map.get("session_ua_atomicity_enabled");
                    }
                    ua = Boolean.TRUE.equals(uaFlag) || "true".equalsIgnoreCase(String.valueOf(uaFlag));
                }
            } catch (RuntimeException ignored) {
                // fall through with empty context
            }
        }
        AgentSessionApi session = sessionId != null
                ? new AgentSessionApi(sessionId)
                : null;
        MatchContext ctx = new MatchContext(session);
        for (String q : historyQueries) {
            if (q != null) {
                ctx.addHistoryQuery(q);
            }
        }
        ctx.configureSessionUaAtomicity(ua);
        return ctx;
    }
}
