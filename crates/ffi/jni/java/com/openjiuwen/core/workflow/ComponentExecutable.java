/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.workflow;

import com.openjiuwen.core.context.ModelContext;
import com.openjiuwen.core.session.WorkflowSessionApi;

/**
 * Base class for workflow components: one method per ability.
 * <p>
 * Mirrors Python's {@code ComponentExecutable} and the Java reference class of
 * the same name, with one deliberate signature difference: the reference takes
 * {@code NodeSessionApi} (a wrapper over the Java graph engine's
 * {@code NodeSession}), which this repo does not carry. The thin shell passes a
 * {@link WorkflowSessionApi} view instead — see
 * {@link ComponentComposable#run}.
 * <p>
 * A component overrides just the abilities it implements. The abilities it does
 * not implement answer {@link #invoke} by default (so a stream-only component
 * overrides {@code stream} alone); {@code invoke} itself raises
 * {@link UnsupportedOperationException} when nothing is overridden, so an
 * unimplemented ability fails loudly instead of silently answering null.
 */
public abstract class ComponentExecutable implements ComponentComposable {

    /**
     * Run this component on the engine's projected inputs (the {@code INVOKE}
     * ability).
     *
     * @param inputs  the projected inputs
     * @param session this run's session view
     * @param context the caller's model context (may be null)
     * @return the node's output value
     */
    public Object invoke(Object inputs, WorkflowSessionApi session, ModelContext context) {
        throw notSupported("invoke");
    }

    /**
     * Streaming ability; defaults to {@link #invoke}.
     */
    public Object stream(Object inputs, WorkflowSessionApi session, ModelContext context) {
        return invoke(inputs, session, context);
    }

    /**
     * Collect ability; defaults to {@link #invoke}.
     */
    public Object collect(Object inputs, WorkflowSessionApi session, ModelContext context) {
        return invoke(inputs, session, context);
    }

    /**
     * Transform ability; defaults to {@link #invoke}.
     */
    public Object transform(Object inputs, WorkflowSessionApi session, ModelContext context) {
        return invoke(inputs, session, context);
    }

    @Override
    public Object run(ComponentAbility ability, Object inputs, WorkflowSessionApi session,
                      ModelContext context) {
        ComponentAbility requested = ability != null ? ability : ComponentAbility.INVOKE;
        switch (requested) {
            case STREAM:
                return stream(inputs, session, context);
            case COLLECT:
                return collect(inputs, session, context);
            case TRANSFORM:
                return transform(inputs, session, context);
            default:
                return invoke(inputs, session, context);
        }
    }

    private static UnsupportedOperationException notSupported(String ability) {
        return new UnsupportedOperationException(
                "this component implements no " + ability + " ability");
    }
}
