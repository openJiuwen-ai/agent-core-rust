/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.controller.modules.matcher;

import com.openjiuwen.core.common.exception.ErrorHelper;
import com.openjiuwen.core.common.exception.StatusCode;
import com.openjiuwen.core.controller.schema.DataFrame;
import com.openjiuwen.core.controller.schema.Event;
import com.openjiuwen.core.controller.schema.InputEvent;

import java.util.ArrayList;
import java.util.List;

/**
 * Utilities for extracting user query text from controller input events.
 */
public final class MatcherQueryUtils {

    private MatcherQueryUtils() {
    }

    public static String extractQuery(Event event) {
        if (!(event instanceof InputEvent inputEvent)) {
            throw new IllegalArgumentException("Event must be an InputEvent for matcher routing");
        }
        List<DataFrame.TextDataFrame> texts = new ArrayList<>();
        boolean hasFiles = false;
        boolean hasJsons = false;
        for (DataFrame frame : inputEvent.getInputData()) {
            if (frame instanceof DataFrame.TextDataFrame textFrame) {
                texts.add(textFrame);
            } else if (frame instanceof DataFrame.FileDataFrame) {
                hasFiles = true;
            } else if (frame instanceof DataFrame.JsonDataFrame) {
                hasJsons = true;
            }
        }
        if (hasFiles) {
            throw ErrorHelper.buildError(StatusCode.AGENT_CONTROLLER_RUNTIME_ERROR,
                    "error_msg", "Inputs with files are not supported for matcher routing.");
        }
        if (!texts.isEmpty()) {
            if (texts.size() > 1) {
                throw ErrorHelper.buildError(StatusCode.AGENT_CONTROLLER_RUNTIME_ERROR,
                        "error_msg", "Multiple text inputs are not supported for matcher routing.");
            }
            return texts.get(0).text();
        }
        if (hasJsons) {
            return extractQueryFromJson(inputEvent.getInputData());
        }
        throw ErrorHelper.buildError(StatusCode.AGENT_CONTROLLER_RUNTIME_ERROR,
                "error_msg", "No text input found for matcher routing.");
    }

    private static String extractQueryFromJson(List<DataFrame> frames) {
        String query = null;
        for (DataFrame frame : frames) {
            if (!(frame instanceof DataFrame.JsonDataFrame jsonFrame) || jsonFrame.data() == null) {
                continue;
            }
            String candidate = firstNonBlankString(
                    jsonFrame.data().get("query"),
                    jsonFrame.data().get("message"),
                    jsonFrame.data().get("text"));
            if (candidate == null) {
                continue;
            }
            if (query != null && !query.equals(candidate)) {
                throw ErrorHelper.buildError(StatusCode.AGENT_CONTROLLER_RUNTIME_ERROR,
                        "error_msg", "Multiple text inputs are not supported for matcher routing.");
            }
            query = candidate;
        }
        if (query == null || query.isBlank()) {
            throw ErrorHelper.buildError(StatusCode.AGENT_CONTROLLER_RUNTIME_ERROR,
                    "error_msg", "No query field found in json input for matcher routing.");
        }
        return query;
    }

    private static String firstNonBlankString(Object... candidates) {
        for (Object candidate : candidates) {
            if (candidate == null) {
                continue;
            }
            String text = String.valueOf(candidate);
            if (!text.isBlank()) {
                return text;
            }
        }
        return null;
    }
}
