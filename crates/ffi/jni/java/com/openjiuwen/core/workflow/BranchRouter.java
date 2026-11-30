/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.workflow;

import com.openjiuwen.core.common.exception.ErrorHelper;
import com.openjiuwen.core.common.exception.StatusCode;
import com.openjiuwen.core.workflow.component.Branch;

import java.util.ArrayList;
import java.util.Collections;
import java.util.List;

/**
 * A router made of declared branches: the first branch whose condition matches
 * the source node's output wins, and its target(s) are the edge's selection.
 * <p>
 * Mirrors the Java reference {@code BranchRouter} ({@code implements Router}; a
 * router is a {@code Function<Object,Object>}), including its "no branch matched"
 * behaviour: {@link #apply} raises
 * {@link StatusCode#COMPONENT_BRANCH_EXECUTION_ERROR} rather than firing
 * nothing, so an exhausted router is a loud failure. Use a plain
 * {@code Function<Object,Object>} router when "no match" should mean "fire
 * nothing".
 * <p>
 * <b>Divergences from the reference:</b> conditions are evaluated against the
 * source node's output instead of the workflow session (see {@link Branch}), and
 * there is no {@code setSession} — there is no session to set.
 */
public class BranchRouter implements Router {

    private final boolean reportTrace;
    private final List<Branch> branches = new ArrayList<>();

    /**
     * Auto-generated for codecheck compliance.
     */
    public BranchRouter() {
        this(false);
    }

    /**
     * @param reportTrace whether the engine should trace the routing decision
     */
    public BranchRouter(boolean reportTrace) {
        this.reportTrace = reportTrace;
    }

    /**
     * Declare a branch. Order matters: the first matching branch wins.
     *
     * @param condition a {@code Predicate} over the source node's output, a
     *                  {@code Boolean} constant, or null for "always"
     * @param target    one target comp id or a list of comp ids
     * @param branchId  the branch label (may be empty)
     * @throws com.openjiuwen.core.common.exception.BaseError
     *         ({@code COMPONENT_BRANCH_PARAM_INVALID}) when the condition or the
     *         target has an unsupported shape
     */
    public void addBranch(Object condition, Object target, String branchId) {
        branches.add(new Branch(condition, target, branchId));
    }

    /**
     * The declared branches, in declaration order.
     */
    public List<Branch> getBranches() {
        return Collections.unmodifiableList(branches);
    }

    /**
     * Auto-generated for codecheck compliance.
     */
    public boolean isReportTrace() {
        return reportTrace;
    }

    /**
     * The declared targets, for the visualizer (routing is still decided by
     * {@link #apply}).
     */
    public DrawableBranchRouter getDrawableBranchRouter() {
        DrawableBranchRouter drawable = new DrawableBranchRouter();
        for (Branch branch : branches) {
            for (String target : branch.getTarget()) {
                drawable.addTarget(target, branch.getBranchId());
            }
        }
        return drawable;
    }

    /**
     * Pick the first branch whose condition matches.
     *
     * @param input the source node's output
     * @return the matching branch's target comp id(s)
     * @throws com.openjiuwen.core.common.exception.BaseError
     *         ({@code COMPONENT_BRANCH_EXECUTION_ERROR}) when no branch matches
     */
    @Override
    public Object apply(Object input) {
        for (Branch branch : branches) {
            if (branch.matches(input)) {
                return branch.getTarget();
            }
        }
        throw ErrorHelper.buildError(StatusCode.COMPONENT_BRANCH_EXECUTION_ERROR,
                "reason", "no branch matched the source node output");
    }

    @Override
    public String toString() {
        return "BranchRouter{branches=" + branches.size() + ", reportTrace=" + reportTrace + '}';
    }
}
