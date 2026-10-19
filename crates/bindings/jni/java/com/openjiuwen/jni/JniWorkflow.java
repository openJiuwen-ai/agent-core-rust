package com.openjiuwen.jni;

/**
 * JNI bridge for the Rust workflow engine (C39.1).
 *
 * <p>The Java {@code com.openjiuwen.core.workflow.Workflow} shell builds a
 * workflow here call by call and holds the resulting handle; the graph and its
 * execution live in Rust ({@code openjiuwen-core}), and every node is a
 * {@link JniWorkflowComponent} callback (core rule: Rust implements behavior,
 * Java only delegates).
 *
 * <p>A workflow is created with {@link #nativeCreate(String)} and released with
 * {@link #nativeRelease(long)}; a handle that was never created (or was
 * released) makes every other call answer an error object rather than throw.
 * Builders answer {@code "ok"} or an error object; the Java shell converts the
 * latter into an exception.
 *
 * <p>The native methods are registered by Rust {@code JNI_OnLoad} via
 * {@code register_workflow_methods}. Until then they raise
 * {@link UnsatisfiedLinkError}.
 */
public final class JniWorkflow {

    static {
        NativeLibLoader.load();
    }

    private JniWorkflow() {
    }

    /**
     * Create a workflow handle.
     *
     * @param cardJson snake_case JSON of the workflow card
     *                 ({@code id} / {@code name} / {@code description} /
     *                 {@code version} / {@code input_params}); an empty id
     *                 leaves the generated one; an empty argument asks for the
     *                 default card
     * @return the handle, or 0 when the argument could not be read (malformed
     *         JSON, or a value that is not a JSON object) — a 0 handle is
     *         reported as unknown by every other call
     */
    public static native long nativeCreate(String cardJson);

    /**
     * Register the start component.
     *
     * @param handle         the workflow handle
     * @param compId         the component id
     * @param component      the node body (a JSON-in / JSON-out callback)
     * @param argsJson       snake_case JSON with {@code inputs_schema},
     *                       {@code outputs_schema} and {@code name}
     * @return {@code "ok"} or an error object
     */
    public static native String nativeSetStartComp(long handle, String compId,
                                                   JniWorkflowComponent component, String argsJson);

    /**
     * Register an ordinary component.
     *
     * @param handle    the workflow handle
     * @param compId    the component id
     * @param component the node body
     * @param argsJson  snake_case JSON of {@code AddWorkflowCompArgs}:
     *                  {@code wait_for_all}, {@code inputs_schema},
     *                  {@code outputs_schema}, {@code stream_inputs_schema},
     *                  {@code stream_outputs_schema}, {@code comp_ability},
     *                  {@code max_retries}, {@code timeout}, {@code name}
     * @return {@code "ok"} or an error object
     */
    public static native String nativeAddComponent(long handle, String compId,
                                                   JniWorkflowComponent component, String argsJson);

    /**
     * Register the end component.
     *
     * @param handle    the workflow handle
     * @param compId    the component id
     * @param component the node body
     * @param argsJson  the same keys as {@link #nativeAddComponent} plus
     *                  {@code response_mode}
     * @return {@code "ok"} or an error object
     */
    public static native String nativeSetEndComp(long handle, String compId,
                                                 JniWorkflowComponent component, String argsJson);

    /**
     * Add a data edge.
     *
     * @param handle      the workflow handle
     * @param srcCompIdJson a JSON string (one source) or a JSON array of strings
     * @param targetCompId the target component id
     * @return {@code "ok"} or an error object
     */
    public static native String nativeAddConnection(long handle, String srcCompIdJson,
                                                    String targetCompId);

    /**
     * Add a streaming data edge (the graph still gets a normal edge).
     *
     * @param handle       the workflow handle
     * @param srcCompId    the source component id
     * @param targetCompId the target component id
     * @return {@code "ok"} or an error object
     */
    public static native String nativeAddStreamConnection(long handle, String srcCompId,
                                                          String targetCompId);

    /**
     * Add a conditional edge.
     *
     * @param handle            the workflow handle
     * @param srcCompId         the source component id
     * @param router            decides the target(s) from the source's output
     * @param branchTargetsJson JSON array of target ids (label = id) or object
     *                          of target id to label, for the visualizer only
     * @return {@code "ok"} or an error object
     */
    public static native String nativeAddConditionalConnection(long handle, String srcCompId,
                                                               JniWorkflowRouter router,
                                                               String branchTargetsJson);

    /**
     * Run the workflow to completion.
     *
     * @param handle     the workflow handle
     * @param inputsJson JSON workflow inputs
     * @param sessionId  optional session id (empty for a fresh session)
     * @return {@code {"state": "COMPLETED", "result": ...}} or an error object
     */
    public static native String nativeInvoke(long handle, String inputsJson, String sessionId);

    /**
     * Run the workflow and collect its chunks.
     *
     * @param handle          the workflow handle
     * @param inputsJson      JSON workflow inputs
     * @param sessionId       optional session id
     * @param streamModesJson JSON array of mode names ({@code output} /
     *                        {@code trace} / {@code custom}); empty for the
     *                        engine default
     * @return JSON array of chunk objects, or an error object
     */
    public static native String nativeStream(long handle, String inputsJson, String sessionId,
                                             String streamModesJson);

    /**
     * Render the workflow structure as Mermaid source.
     *
     * @param handle            the workflow handle
     * @param title             the diagram title (empty for {@code Workflow})
     * @param expandSubgraphJson JSON {@code true}/{@code false} or an integer
     *                          level
     * @return the Mermaid script, or an error object
     */
    public static native String nativeDraw(long handle, String title, String expandSubgraphJson);

    /**
     * Drop a workflow handle (idempotent).
     *
     * @param handle the handle to release
     */
    public static native void nativeRelease(long handle);
}
