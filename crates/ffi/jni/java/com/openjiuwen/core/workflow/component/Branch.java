/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.workflow.component;

import com.openjiuwen.core.common.exception.ErrorHelper;
import com.openjiuwen.core.common.exception.StatusCode;

import java.util.Collection;
import java.util.List;
import java.util.function.Predicate;

/**
 * One branch of a {@link com.openjiuwen.core.workflow.BranchRouter}.
 * <p>
 * Mirrors the Java reference {@code com.openjiuwen.core.workflow.component.Branch}
 * with one deliberate difference: the reference evaluates a
 * {@code Condition} against the workflow session, while the thin shell has no
 * session to evaluate against (nothing but the session id crosses the JNI
 * boundary, and the router is handed the source node's own output). A condition
 * here is therefore a {@link Predicate} over that output, or a {@link Boolean}
 * constant.
 */
public class Branch {

    private final Object condition;
    private final List<String> target;
    private final String branchId;

    /**
     * @param condition a {@link Predicate} over the source node's output, a
     *                  {@link Boolean} constant, or null for "always"
     * @param target    one target comp id or a list of them; must be non-empty
     * @param branchId  the branch label (may be empty)
     */
    public Branch(Object condition, Object target, String branchId) {
        if (!(condition == null || condition instanceof Boolean || condition instanceof Predicate)) {
            throw ErrorHelper.buildError(StatusCode.COMPONENT_BRANCH_PARAM_INVALID,
                    "reason", "a branch condition must be a Predicate, a Boolean or null, got "
                            + condition.getClass().getName());
        }
        this.condition = condition;
        this.target = normalizeTarget(target);
        this.branchId = branchId;
    }

    private static List<String> normalizeTarget(Object target) {
        if (target instanceof String id) {
            if (id.isEmpty()) {
                throw ErrorHelper.buildError(StatusCode.COMPONENT_BRANCH_PARAM_INVALID,
                        "reason", "a branch target id must not be empty");
            }
            return List.of(id);
        }
        if (target instanceof Collection<?> ids) {
            if (ids.isEmpty()) {
                throw ErrorHelper.buildError(StatusCode.COMPONENT_BRANCH_PARAM_INVALID,
                        "reason", "a branch needs at least one target");
            }
            List<String> normalized = new java.util.ArrayList<>(ids.size());
            for (Object id : ids) {
                if (!(id instanceof String text) || text.isEmpty()) {
                    throw ErrorHelper.buildError(StatusCode.COMPONENT_BRANCH_PARAM_INVALID,
                            "reason", "a branch target id must be a non-empty string");
                }
                normalized.add(text);
            }
            return List.copyOf(normalized);
        }
        throw ErrorHelper.buildError(StatusCode.COMPONENT_BRANCH_PARAM_INVALID,
                "reason", "a branch target must be a comp id or a list of comp ids, got "
                        + (target == null ? "null" : target.getClass().getName()));
    }

    /**
     * Auto-generated for codecheck compliance.
     */
    public Object getCondition() {
        return condition;
    }

    /**
     * The target comp id(s) this branch selects.
     */
    public List<String> getTarget() {
        return target;
    }

    /**
     * Auto-generated for codecheck compliance.
     */
    public String getBranchId() {
        return branchId;
    }

    /**
     * Does this branch fire for the source node's output?
     */
    public boolean matches(Object sourceOutput) {
        if (condition == null) {
            return true;
        }
        if (condition instanceof Boolean constant) {
            return constant;
        }
        @SuppressWarnings("unchecked")
        Predicate<Object> predicate = (Predicate<Object>) condition;
        return predicate.test(sourceOutput);
    }
}
