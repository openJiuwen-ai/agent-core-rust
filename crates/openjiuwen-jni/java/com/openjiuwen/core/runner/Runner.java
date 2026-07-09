/*
 * agent-core-rust — API compatible with agent-core-java (0.1.12)
 */

package com.openjiuwen.core.runner;

import com.openjiuwen.core.runner.resourcemanager.ResourceMgr;

/**
 * Runner singleton class that provides access to the global resource manager.
 * <p>
 * Simplified version of agent-core-java's {@code Runner} — only the
 * resourceMgr() method that jiuwen_sa_java uses.
 */
public final class Runner {

    private static final ResourceMgr RESOURCE_MGR = new ResourceMgr();

    private Runner() {}

    /**
     * Get the resource manager for tool instances.
     */
    public static ResourceMgr resourceMgr() {
        return RESOURCE_MGR;
    }
}
