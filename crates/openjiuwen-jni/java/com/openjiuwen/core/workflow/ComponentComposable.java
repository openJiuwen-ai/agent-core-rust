/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.workflow;

import com.openjiuwen.core.context.ModelContext;
import com.openjiuwen.core.session.WorkflowSessionApi;

/**
 * A Java object that can be registered as a workflow node.
 * <p>
 * The Java reference interface of the same name carries
 * {@code addComponent(Graph graph, String nodeId, boolean waitForAll)} and
 * {@code toExecutable()}. Neither can exist here: the thin shell ships no Java
 * graph engine (the graph lives in Rust), and a node body crosses the boundary
 * as JSON. What the engine needs from a component is therefore exactly one
 * thing — "run this ability on these inputs" — which is
 * {@link #run(ComponentAbility, Object, WorkflowSessionApi, ModelContext)}.
 * <p>
 * A component that is a plain {@code Function<Object,Object>} needs no
 * interface at all: the shell adapts it as well. An object of any other shape is
 * rejected at registration time.
 *
 * @see ComponentExecutable
 * @see WorkflowComponent
 */
public interface ComponentComposable {

    /**
     * Run one ability of this component.
     *
     * @param ability the ability registered for the node; null asks for the
     *                component's own default
     * @param inputs  the engine's projected inputs (a Map / List / scalar, or
     *                null when the node declares no inputs schema)
     * @param session this run's session view — never null; it carries the run's
     *                session id and envs, while state / stream / interaction are
     *                documentedly unwired (nothing crosses the boundary but the
     *                session id)
     * @param context the {@link ModelContext} the caller passed to
     *                {@link Workflow#invoke} / {@link Workflow#stream}; null when
     *                the caller passed none
     * @return the node's output value; it is serialized as JSON on the way back
     *         to the engine, so it must be JSON-serializable
     */
    Object run(ComponentAbility ability, Object inputs, WorkflowSessionApi session, ModelContext context);
}
