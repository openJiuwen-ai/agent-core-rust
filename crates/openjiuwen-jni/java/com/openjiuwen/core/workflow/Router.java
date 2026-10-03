/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.workflow;

import java.util.function.Function;

/**
 * Conditional-edge router: given the source node's output, decide the target(s).
 * <p>
 * Mirrors Python's {@code openjiuwen.core.graph.router.Router} and the
 * Java reference interface of the same name. That reference declares
 * {@code Router} in {@code com.openjiuwen.core.graph}; the thin shell carries no
 * Java graph package, so it lives here beside the workflow facade.
 * <p>
 * The decision is made in Java; the engine only walks the conditional edge the
 * returned ids select
 * ({@code com.openjiuwen.jni.JniWorkflowRouter} shape: one comp id, a JSON
 * array of comp ids, or empty for "fire nothing").
 */
@FunctionalInterface
public interface Router extends Function<Object, Object> {
}
