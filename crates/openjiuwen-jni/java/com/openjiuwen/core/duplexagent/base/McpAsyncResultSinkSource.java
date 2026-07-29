/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent.base;

import com.openjiuwen.core.duplexagent.async.api.McpAsyncTaskResultSink;

/**
 * @deprecated Use {@link com.openjiuwen.core.duplexagent.async.api.McpAsyncResultSinkSource}.
 */
@Deprecated
public interface McpAsyncResultSinkSource extends com.openjiuwen.core.duplexagent.async.api.McpAsyncResultSinkSource {

    @Override
    McpAsyncTaskResultSink getMcpAsyncTaskResultSink();
}
