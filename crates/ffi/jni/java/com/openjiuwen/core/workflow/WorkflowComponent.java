/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.workflow;

import com.openjiuwen.core.context.ModelContext;
import com.openjiuwen.core.session.WorkflowSessionApi;

import java.util.function.Function;

/**
 * A component that declares the ability it is built for.
 * <p>
 * Mirrors the Java reference {@code WorkflowComponent} (abstract, extends
 * {@code ComponentExecutable}). Use it when the node's ability is known at
 * construction time, so the shell need not be told:
 *
 * <pre>{@code
 * Workflow wf = new Workflow(card)
 *     .setStartComp("start", new WorkflowComponent(ComponentAbility.STREAM) {
 *         @Override
 *         public Object stream(Object inputs, WorkflowSessionApi session, ModelContext context) {
 *             return Map.of("q", 7);
 *         }
 *     }, null);
 * }</pre>
 * <p>
 * An ability passed at registration (the {@code compAbility} argument of
 * {@link Workflow#addWorkflowComp}) wins over the declared one.
 */
public abstract class WorkflowComponent extends ComponentExecutable {

    private final ComponentAbility ability;

    /**
     * A component whose default ability is {@link ComponentAbility#INVOKE}.
     */
    protected WorkflowComponent() {
        this(ComponentAbility.INVOKE);
    }

    /**
     * @param ability the default ability; null means {@link ComponentAbility#INVOKE}
     */
    protected WorkflowComponent(ComponentAbility ability) {
        this.ability = ability != null ? ability : ComponentAbility.INVOKE;
    }

    /**
     * The ability this component declares.
     */
    public ComponentAbility getAbility() {
        return ability;
    }

    /**
     * A component from a plain function (the {@code INVOKE} ability).
     * <p>
     * This is the shorthand for the common case, where a node is just
     * "inputs in, output out":
     *
     * <pre>{@code
     * wf.setStartComp("start", WorkflowComponent.of(inputs -> Map.of("q", 7)), null);
     * }</pre>
     *
     * @param function the node body; its argument is the engine's projected
     *                 inputs and its result is serialized as JSON
     * @return the component
     */
    public static WorkflowComponent of(Function<Object, Object> function) {
        return of(ComponentAbility.INVOKE, function);
    }

    /**
     * A component from a plain function, declaring the ability it is built for.
     *
     * @param ability  the ability; null means {@link ComponentAbility#INVOKE}
     * @param function the node body
     * @return the component
     */
    public static WorkflowComponent of(ComponentAbility ability, Function<Object, Object> function) {
        if (function == null) {
            throw new IllegalArgumentException("a workflow component needs a function");
        }
        ComponentAbility declared = ability != null ? ability : ComponentAbility.INVOKE;
        return new WorkflowComponent(declared) {
            @Override
            public Object invoke(Object inputs, WorkflowSessionApi session, ModelContext context) {
                return function.apply(inputs);
            }

            @Override
            public Object stream(Object inputs, WorkflowSessionApi session, ModelContext context) {
                return function.apply(inputs);
            }

            @Override
            public Object collect(Object inputs, WorkflowSessionApi session, ModelContext context) {
                return function.apply(inputs);
            }

            @Override
            public Object transform(Object inputs, WorkflowSessionApi session, ModelContext context) {
                return function.apply(inputs);
            }
        };
    }

    @Override
    public Object run(ComponentAbility requested, Object inputs, WorkflowSessionApi session,
                      ModelContext context) {
        return super.run(requested != null ? requested : ability, inputs, session, context);
    }
}
