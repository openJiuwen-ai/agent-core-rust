/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent.schema;

/**
 * Narrow SPI so delegation publishers can resolve a query formatter without depending on
 * {@code react.ReactRuntimeConfig}.
 */
public interface BackgroundCompletionQueryFormatterSource {

    BackgroundCompletionQueryFormatter getBackgroundCompletionQueryFormatter();
}
