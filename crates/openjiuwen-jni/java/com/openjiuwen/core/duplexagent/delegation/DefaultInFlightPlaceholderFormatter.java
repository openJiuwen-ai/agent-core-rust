/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent.delegation;

import com.openjiuwen.core.duplexagent.schema.InFlightPlaceholderContent;
import com.openjiuwen.core.duplexagent.schema.InFlightPlaceholderFormatter;

/**
 * Default {@link InFlightPlaceholderFormatter} matching legacy hardcoded placeholder text.
 * <p>
 * Prefer {@link InFlightPlaceholderFormatter#DEFAULT} at call sites; this class remains for
 * explicit wiring and tests.
 */
public final class DefaultInFlightPlaceholderFormatter implements InFlightPlaceholderFormatter {

    public static final DefaultInFlightPlaceholderFormatter INSTANCE =
            new DefaultInFlightPlaceholderFormatter();

    private DefaultInFlightPlaceholderFormatter() {
    }

    @Override
    public InFlightPlaceholderContent format(String toolName, String userQuery) {
        return InFlightPlaceholderFormatter.DEFAULT.format(toolName, userQuery);
    }

    static String formatToolMessageContent(String toolName, String userQuery) {
        return InFlightPlaceholderFormatter.DEFAULT.format(toolName, userQuery).toolMessageContent();
    }

    static String formatAssistantMessageContent(String toolName) {
        return InFlightPlaceholderFormatter.DEFAULT.format(toolName, null).assistantMessageContent();
    }
}
