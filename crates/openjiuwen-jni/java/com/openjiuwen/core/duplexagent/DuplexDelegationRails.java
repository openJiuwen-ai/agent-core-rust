/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent;

import com.openjiuwen.core.duplexagent.async.rails.McpInputRespRail;
import com.openjiuwen.core.duplexagent.delegation.InFlightLocalToolInterruptRail;
import com.openjiuwen.core.duplexagent.delegation.RemoteAgentDelegationRail;
import com.openjiuwen.core.duplexagent.react.AbandonedCallHistoryFilterRail;
import com.openjiuwen.core.duplexagent.react.BackgroundHistoryRail;
import com.openjiuwen.core.duplexagent.react.TaskScopedModelFilterRail;
import com.openjiuwen.core.singleagent.rail.AgentRail;

import java.util.List;

/**
 * Public registration entry for duplex remote / local in-flight delegation rails.
 * <p>
 * Prefer this over constructing {@link RemoteAgentDelegationRail} /
 * {@link InFlightLocalToolInterruptRail} / background-history rails directly.
 * <p>
 * Application bootstraps should usually set {@link com.openjiuwen.core.duplexagent.base.DuplexControllerConfig}
 * ({@code railRole}, {@code enableMcpInputResp}, {@code allowParallelSessionQueries},
 * session-UA flags) and let {@link DuplexReActAgent#configure} install these rails.
 */
public final class DuplexDelegationRails {

    private DuplexDelegationRails() {
    }

    /**
     * Background-history merge mode for {@link #forWorkerUaAtomicity(WorkerBgHistory)}.
     * Mirrors {@link BackgroundHistoryRail.Mode} without requiring that type at call sites.
     */
    public enum WorkerBgHistory {
        /** No shared-buffer merge (rail is effectively a no-op for history). */
        ISOLATED,
        /** Merge full shared session history after system messages. */
        FULL_SESSION,
        /** Merge shared history but drop in-flight placeholders. */
        SINCE_PLACEHOLDER;

        BackgroundHistoryRail.Mode toRailMode() {
            return switch (this) {
                case ISOLATED -> BackgroundHistoryRail.Mode.ISOLATED;
                case FULL_SESSION -> BackgroundHistoryRail.Mode.FULL_SESSION;
                case SINCE_PLACEHOLDER -> BackgroundHistoryRail.Mode.SINCE_PLACEHOLDER;
            };
        }
    }

    /** SA / host: remote A2A agent tool delegation (pending, placeholder, U*). */
    public static AgentRail forHost() {
        return new RemoteAgentDelegationRail();
    }

    /** DA / worker: close local tools interrupted by barge after synthetic placeholder. */
    public static AgentRail forWorker() {
        return new InFlightLocalToolInterruptRail();
    }

    /**
     * Standard DA UA-atomicity stack: worker interrupt + background history + abandoned-call filter.
     * <p>
     * Register each rail (order preserved; priorities are set on the rail instances).
     */
    public static List<AgentRail> forWorkerUaAtomicity(WorkerBgHistory history) {
        WorkerBgHistory mode = history != null ? history : WorkerBgHistory.ISOLATED;
        return List.of(
                forWorker(),
                new BackgroundHistoryRail(mode.toRailMode()),
                new AbandonedCallHistoryFilterRail());
    }

    /**
     * Parallel session-query isolation for model calls (host or worker).
     * Register when {@code allowParallelSessionQueries} is enabled.
     */
    public static AgentRail forParallelSessionQueries() {
        return new TaskScopedModelFilterRail();
    }

    /**
     * Resume an MCP task from {@code input_required} via {@code submit_mcp_input_resp}.
     * Installed by the rust core when {@code enableMcpInputResp} is true.
     * Behaviour is in the rust core (see `mcp_input_resp_rail.rs`); this returns
     * the thin-shell placeholder for API parity.
     */
    public static AgentRail forMcpInputResp() {
        return new McpInputRespRail();
    }
}
