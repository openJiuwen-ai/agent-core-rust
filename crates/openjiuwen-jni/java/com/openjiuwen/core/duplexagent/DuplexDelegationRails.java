/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent;

import com.openjiuwen.core.duplexagent.delegation.InFlightLocalToolInterruptRail;
import com.openjiuwen.core.duplexagent.delegation.RemoteAgentDelegationRail;
import com.openjiuwen.core.singleagent.rail.AgentRail;

/**
 * Public registration entry for duplex remote / local in-flight delegation rails.
 * <p>
 * Prefer this over constructing {@link RemoteAgentDelegationRail} /
 * {@link InFlightLocalToolInterruptRail} directly.
 */
public final class DuplexDelegationRails {

    private DuplexDelegationRails() {
    }

    /** SA / host: remote A2A agent tool delegation (pending, placeholder, U*). */
    public static AgentRail forHost() {
        return new RemoteAgentDelegationRail();
    }

    /** DA / worker: close local tools interrupted by barge after synthetic placeholder. */
    public static AgentRail forWorker() {
        return new InFlightLocalToolInterruptRail();
    }
}
