/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.controller.modules.matcher.coordinator;

import com.openjiuwen.core.controller.modules.matcher.MatchResult;

import java.util.List;

/**
 * Result of {@link ParallelCoordinator#coordinate}.
 */
public class CoordinatorResult {

    public enum ResultSource {
        MATCHER,
        LLM,
        ERROR
    }

    private final ResultSource source;
    private final MatchResult matchResult;
    private final LlmPendingResult llmPending;
    private final List<MatchResult> allMatcherResults;
    private final String errorMessage;

    private CoordinatorResult(
            ResultSource source,
            MatchResult matchResult,
            LlmPendingResult llmPending,
            List<MatchResult> allMatcherResults,
            String errorMessage
    ) {
        this.source = source;
        this.matchResult = matchResult;
        this.llmPending = llmPending;
        this.allMatcherResults = allMatcherResults != null ? List.copyOf(allMatcherResults) : List.of();
        this.errorMessage = errorMessage;
    }

    public static CoordinatorResult fromMatcher(MatchResult match, List<MatchResult> all) {
        return new CoordinatorResult(ResultSource.MATCHER, match, null, all, null);
    }

    public static CoordinatorResult fromLlm(LlmPendingResult pending, List<MatchResult> all) {
        return new CoordinatorResult(ResultSource.LLM, null, pending, all, null);
    }

    public static CoordinatorResult error(String error, List<MatchResult> all) {
        return new CoordinatorResult(ResultSource.ERROR, null, null, all, error);
    }

    public ResultSource getSource() {
        return source;
    }

    public MatchResult getMatchResult() {
        return matchResult;
    }

    public LlmPendingResult getLlmPending() {
        return llmPending;
    }

    public List<MatchResult> getAllMatcherResults() {
        return allMatcherResults;
    }

    public String getErrorMessage() {
        return errorMessage;
    }

    public boolean isMatcher() {
        return source == ResultSource.MATCHER;
    }

    public boolean isLlm() {
        return source == ResultSource.LLM;
    }

    public boolean isError() {
        return source == ResultSource.ERROR;
    }
}
