/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.runner.drunner;

/**
 * Phase 3c stub for {@code DistributedRunner}.
 * <p>
 * Only the topic-formatting helper required by the app is retained here. The
 * {@code ensureStarted}/{@code messageQueue}/{@code replySubscription}/
 * {@code shutdown}/{@code replyTopic} entry points and the backing
 * {@code dmessage_queue} subtree are intentionally omitted; full distributed
 * runner behavior sinks to Rust in Phase 3d.
 *
 * @since 0.1.12
 */
public final class DistributedRunner {

    private DistributedRunner() {
    }

    /**
     * Build the agent topic name from the agent id and version.
     * <p>
     * Pure string concatenation retained on the Java side as formatting (no
     * template resolution against {@code RunnerConfig} is needed on production
     * paths targeted by Phase 3c).
     *
     * @param agentId the agent identifier
     * @param version the agent version
     * @return {@code agentId + "_" + version}
     */
    public static String agentTopic(String agentId, String version) {
        return agentId + "_" + version;
    }
}
