/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent.delegation;

import com.openjiuwen.core.duplexagent.schema.BackgroundCompletionQueryFormatter;
import com.openjiuwen.core.duplexagent.schema.BackgroundDelegationCompletionPayload;

/**
 * Default {@link BackgroundCompletionQueryFormatter} matching legacy {@code buildSyntheticUserQuery} text.
 * <p>
 * Prefer {@link BackgroundCompletionQueryFormatter#DEFAULT} at call sites; this class remains for
 * explicit wiring and tests.
 */
public final class DefaultBackgroundCompletionQueryFormatter implements BackgroundCompletionQueryFormatter {

    public static final DefaultBackgroundCompletionQueryFormatter INSTANCE =
            new DefaultBackgroundCompletionQueryFormatter();

    private DefaultBackgroundCompletionQueryFormatter() {
    }

    @Override
    public String format(BackgroundDelegationCompletionPayload payload) {
        return BackgroundCompletionQueryFormatter.DEFAULT.format(payload);
    }
}
