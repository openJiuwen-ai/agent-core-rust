/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.workflow;

import java.util.ArrayList;
import java.util.Collections;
import java.util.List;

/**
 * The declared branch targets of a {@link BranchRouter}, for the visualizer.
 * <p>
 * Mirrors Python's {@code DrawableBranchRouter} ({@code datas} / {@code targets})
 * and the Java reference type of the same name: {@link #getTargets()} is the
 * comp id of each declared branch, {@link #getDatas()} its label. The shell hands
 * them to the engine as the conditional edge's draw labels; routing itself is
 * still decided by the router at run time
 * (see {@code jni_workflow.rs}, {@code drawable_branch_targets}).
 */
public class DrawableBranchRouter {

    private final List<String> targets = new ArrayList<>();
    private final List<String> datas = new ArrayList<>();

    /**
     * The comp id of each declared branch, in declaration order.
     */
    public List<String> getTargets() {
        return Collections.unmodifiableList(targets);
    }

    /**
     * The label of each declared branch, in declaration order.
     */
    public List<String> getDatas() {
        return Collections.unmodifiableList(datas);
    }

    /**
     * Record one declared branch (an empty label falls back to the target id).
     */
    public void addTarget(String target, String label) {
        targets.add(target);
        datas.add(label == null || label.isEmpty() ? target : label);
    }
}
