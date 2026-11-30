package com.openjiuwen.jni;

/**
 * Interface for Java workflow node callbacks invoked by the Rust workflow
 * engine (C39.1).
 *
 * <p>The Java workflow shell ({@code com.openjiuwen.core.workflow.Workflow})
 * adapts whatever component object the caller registered to this shape, so a
 * node on the Rust engine is always a JSON-in / JSON-out call.
 *
 * <p>Input is the engine's schema-projected node input (see
 * {@code JniWorkflow.nativeAddComponent}'s {@code argsJson}
 * {@code inputs_schema}), passed as a JSON string; the return value is the
 * node's output JSON, which becomes the payload committed to the node's state
 * and the input of its successors.
 */
public interface JniWorkflowComponent {
    /**
     * Run this node over its inputs.
     *
     * @param inputsJson JSON string with the node's resolved inputs
     * @return JSON string with the node's output
     */
    String invoke(String inputsJson);
}
