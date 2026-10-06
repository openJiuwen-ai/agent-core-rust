package com.openjiuwen.jni;

/**
 * Interface for Java conditional-edge routers invoked by the Rust workflow
 * engine (C39.1).
 *
 * <p>Python's {@code add_conditional_connection} takes a callable over the
 * session, and a {@code BranchRouter} is handed the session at compile time.
 * The Rust engine's selector seam takes no arguments at all, so a Java router
 * receives the <b>source node's output</b> instead — the same choice the C++
 * capi bridge made (see {@code jni_workflow.rs}, divergence 3).
 */
public interface JniWorkflowRouter {
    /**
     * Choose the target(s) of a conditional edge.
     *
     * @param sourceOutputJson JSON string with the source node's last output
     *                         ({@code null} when it has not run)
     * @return one target component id, a JSON array of component ids, or an
     *         empty string when no edge should fire
     */
    String select(String sourceOutputJson);
}
