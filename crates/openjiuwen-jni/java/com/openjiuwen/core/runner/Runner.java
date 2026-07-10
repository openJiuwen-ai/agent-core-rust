/*
 * agent-core-rust — API compatible with agent-core-java (0.1.12)
 */

package com.openjiuwen.core.runner;

import com.openjiuwen.core.context.ModelContext;
import com.openjiuwen.core.runner.resourcemanager.ResourceMgr;
import com.openjiuwen.core.runner.base.Result;
import com.openjiuwen.core.session.stream.StreamMode;
import com.openjiuwen.core.singleagent.schema.AgentCard;
import com.openjiuwen.jni.JniRunner;

import java.util.Iterator;
import java.util.List;
import java.util.Map;
import java.util.function.Supplier;

/**
 * Runner singleton class that provides access to the global resource manager
 * and runs agents.
 * <p>
 * Signature-mirrored thin-delegator skeleton: {@link #runAgent},
 * {@link #runAgentStreaming} and {@link #release} mirror agent-core-java's
 * static facade so cockpit consumers ({@code RunnerA2aAgentHandler},
 * {@code ReActControllerAgent}) compile unchanged.
 *
 * <p><b>Phase 3c state:</b> method bodies raise
 * {@link UnsupportedOperationException} — the Rust agent-execution sink and
 * the native {@code JniRunner} bridge are wired in Phase 3d. Until then this
 * jar satisfies compile-time symbol resolution only.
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

    // ========== Lifecycle ==========

    /**
     * Start the runner (initialize global resources).
     * <p>Delegates to the Rust {@code Runner::start} (process-global flag flip,
     * idempotent) via the {@code JniRunner} native bridge. The Rust runtime is
     * the live runtime; this Java facade only delegates (core rule).
     *
     * @return true on success
     */
    public static boolean start() {
        JniRunner.nativeStart();
        return true;
    }

    /**
     * Stop the runner and clean up resources.
     * <p>Delegates to the Rust {@code Runner::stop} (process-global flag flip,
     * idempotent) via the {@code JniRunner} native bridge.
     *
     * @return true on success
     */
    public static boolean stop() {
        JniRunner.nativeStop();
        return true;
    }

    // ========== Agent execution ==========

    /**
     * Execute a single agent with given inputs.
     *
     * @param agent   Agent name (String) or agent instance
     * @param inputs  Input data for the agent
     * @param session Session ID or session instance
     * @param context Model context
     * @return Agent execution result
     */
    public static Object runAgent(Object agent, Object inputs, Object session, ModelContext context) {
        throw new UnsupportedOperationException("Runner.runAgent not wired until Phase 3d");
    }

    /**
     * Execute a single agent with given inputs and environment overrides.
     */
    public static Object runAgent(Object agent, Object inputs, Object session, ModelContext context,
                                  Map<String, Object> envs) {
        throw new UnsupportedOperationException("Runner.runAgent(envs) not wired until Phase 3d");
    }

    /**
     * Execute a single agent with streaming output support.
     *
     * @param agent       Agent name (String) or agent instance
     * @param inputs      Input data for the agent
     * @param session     Session ID or session instance
     * @param context     Model context
     * @param streamModes Types of streaming data to output
     * @return Iterator of streaming chunks
     */
    public static Iterator<Object> runAgentStreaming(Object agent, Object inputs, Object session,
                                                      ModelContext context, List<StreamMode> streamModes) {
        throw new UnsupportedOperationException("Runner.runAgentStreaming not wired until Phase 3d");
    }

    /**
     * Execute a single agent with streaming output support and environment overrides.
     */
    public static Iterator<Object> runAgentStreaming(Object agent, Object inputs, Object session,
                                                      ModelContext context, List<StreamMode> streamModes,
                                                      Map<String, Object> envs) {
        throw new UnsupportedOperationException("Runner.runAgentStreaming(envs) not wired until Phase 3d");
    }

    // ========== Release ==========

    /**
     * Release resources associated with a session.
     * <p>Delegates to the Rust {@code Runner::release(sessionId)} (clears the
     * session's checkpointer state on the tokio runtime; idempotent) via the
     * {@code JniRunner} native bridge.
     *
     * @param sessionId ID of the session to clean up
     */
    public static void release(String sessionId) {
        JniRunner.nativeRelease(sessionId == null ? "" : sessionId);
    }
}
