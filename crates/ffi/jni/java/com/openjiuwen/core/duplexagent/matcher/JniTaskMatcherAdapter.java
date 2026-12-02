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
            task = GSON.fromJson(taskJson, Task.class);
        }
        List<ToolCall> calls = delegate.buildToolCalls(result, ctx, task);
        return GSON.toJson(calls != null ? calls : List.of(), TOOL_CALL_LIST);
    }

    @SuppressWarnings("unchecked")
    private static MatchContext hydrateContext(String contextJson) {
        Map<String, Object> map = parseContextMap(contextJson);
        String sessionId = sessionIdFromMap(map);
        AgentSessionApi session = sessionId != null
                ? new AgentSessionApi(sessionId)
                : null;
        MatchContext ctx = new MatchContext(session);
        for (String q : historyQueriesFromMap(map)) {
            if (q != null) {
                ctx.addHistoryQuery(q);
            }
        }
        ctx.configureSessionUaAtomicity(isUaAtomicityEnabled(map));
        return ctx;
    }

    /**
     * 解析 matcher 上下文 JSON。
     *
     * @param contextJson 上下文 JSON（可能为 null 或空白）
     * @return 解析出的键值表；入参为空或解析结果为 null 时返回空表
     */
    @SuppressWarnings("unchecked")
    private static Map<String, Object> parseContextMap(String contextJson) {
        if (contextJson == null || contextJson.isBlank()) {
            return Collections.emptyMap();
        }
        Map<String, Object> map = GSON.fromJson(contextJson, Map.class);
        return map != null ? map : Collections.emptyMap();
    }

    /**
     * 从上下文里取会话 ID（驼峰键优先，其次下划线键）。
     *
     * @param map 上下文键值表
     * @return 会话 ID；键缺失时返回 null
     */
    private static String sessionIdFromMap(Map<String, Object> map) {
        Object sid = firstPresent(map, "sessionId", "session_id");
        return sid == null ? null : String.valueOf(sid);
    }

    /**
     * 从上下文里取历史 query 列表（驼峰键优先，其次下划线键）。
     *
     * @param map 上下文键值表
     * @return 历史 query 列表；键缺失时返回空列表
     */
    private static List<String> historyQueriesFromMap(Map<String, Object> map) {
        Object hq = firstPresent(map, "historyQueries", "history_queries");
        if (hq == null) {
            return Collections.emptyList();
        }
        List<String> historyQueries = GSON.fromJson(GSON.toJson(hq), STRING_LIST);
        return historyQueries != null ? historyQueries : Collections.emptyList();
    }

    /**
     * 判断会话 UA 原子性开关是否打开（驼峰键优先，其次下划线键）。
     *
     * @param map 上下文键值表
     * @return 开关打开时返回 true
     */
    private static boolean isUaAtomicityEnabled(Map<String, Object> map) {
        Object uaFlag = firstPresent(map, "sessionUaAtomicityEnabled", "session_ua_atomicity_enabled");
        return Boolean.TRUE.equals(uaFlag) || "true".equalsIgnoreCase(String.valueOf(uaFlag));
    }

    /**
     * 按顺序返回第一个存在的键值。
     *
     * @param map   上下文键值表
     * @param key   首选键名
     * @param alias 备用键名
     * @return 命中的原始值；两个键都不存在时返回 null
     */
    private static Object firstPresent(Map<String, Object> map, String key, String alias) {
        Object value = map.get(key);
        return value != null ? value : map.get(alias);
    }
}
