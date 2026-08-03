/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent.delegation;

import com.openjiuwen.core.duplexagent.schema.SyntheticTaContent;
import com.openjiuwen.core.duplexagent.schema.InFlightSyntheticTaFormatter;

/**
 * Default {@link InFlightSyntheticTaFormatter} matching legacy hardcoded placeholder text.
 * <p>
 * Prefer {@link InFlightSyntheticTaFormatter#DEFAULT} at call sites; this class remains for
 * explicit wiring and tests.
 */
public final class DefaultInFlightSyntheticTaFormatter implements InFlightSyntheticTaFormatter {

    public static final DefaultInFlightSyntheticTaFormatter INSTANCE =
            new DefaultInFlightSyntheticTaFormatter();

    private DefaultInFlightSyntheticTaFormatter() {
    }

    @Override
    public SyntheticTaContent format(String toolName, String userQuery) {
        return InFlightSyntheticTaFormatter.DEFAULT.format(toolName, userQuery);
    }

    static String formatToolMessageContent(String toolName, String userQuery) {
        return InFlightSyntheticTaFormatter.DEFAULT.format(toolName, userQuery).toolMessageContent();
    }

    static String formatAssistantMessageContent(String toolName) {
        return InFlightSyntheticTaFormatter.DEFAULT.format(toolName, null).assistantMessageContent();
    }
}
