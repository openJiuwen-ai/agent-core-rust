/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.controller.modules.matcher.coordinator;

import com.openjiuwen.core.controller.modules.matcher.MatchResult;

import java.util.ArrayList;
import java.util.Collections;
import java.util.List;

/**
 * Aggregated result from {@link MatcherRunner}.
 */
public class MatcherRunResult {

    private final boolean hasMatch;
    private final MatchResult matchedResult;
    private final List<MatchResult> completedResults;
    private final String errorMessage;

    private MatcherRunResult(
            boolean hasMatch,
            MatchResult matchedResult,
            List<MatchResult> completedResults,
            String errorMessage
    ) {
        this.hasMatch = hasMatch;
        this.matchedResult = matchedResult;
        this.completedResults = completedResults != null
                ? List.copyOf(completedResults)
                : List.of();
        this.errorMessage = errorMessage;
    }

    public static MatcherRunResult matched(
            MatchResult matched,
            List<MatchResult> currentPriorityResults,
            List<MatchResult> allCompletedResults
    ) {
        List<MatchResult> combined = new ArrayList<>();
        if (currentPriorityResults != null) {
            combined.addAll(currentPriorityResults);
        }
        if (allCompletedResults != null) {
            combined.addAll(allCompletedResults);
        }
        return new MatcherRunResult(true, matched, combined, null);
    }

    public static MatcherRunResult noMatch(List<MatchResult> allResults) {
        return new MatcherRunResult(false, null, allResults, null);
    }

    public static MatcherRunResult error(String error, List<MatchResult> results) {
        return new MatcherRunResult(false, null, results, error);
    }

    public boolean hasMatch() {
        return hasMatch;
    }

    public MatchResult getMatchedResult() {
        return matchedResult;
    }

    public List<MatchResult> getCompletedResults() {
        return completedResults;
    }

    public String getErrorMessage() {
        return errorMessage;
    }
}
