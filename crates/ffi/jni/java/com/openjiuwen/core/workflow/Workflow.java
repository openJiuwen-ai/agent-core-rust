/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.workflow;

import com.fasterxml.jackson.core.JsonProcessingException;
import com.fasterxml.jackson.databind.ObjectMapper;
import com.fasterxml.jackson.databind.PropertyNamingStrategies;
import com.openjiuwen.core.common.exception.BaseError;
import com.openjiuwen.core.common.exception.ErrorHelper;
import com.openjiuwen.core.common.exception.StatusCode;
import com.openjiuwen.core.common.utils.SchemaUtils;
import com.openjiuwen.core.context.ModelContext;
import com.openjiuwen.core.session.BaseSession;
import com.openjiuwen.core.session.Session;
import com.openjiuwen.core.session.WorkflowSessionApi;
import com.openjiuwen.core.session.stream.OutputSchema;
import com.openjiuwen.core.session.stream.StreamMode;
import com.openjiuwen.jni.JniWorkflow;
import com.openjiuwen.jni.JniWorkflowComponent;
import com.openjiuwen.jni.JniWorkflowRouter;

import java.util.ArrayList;
import java.util.Collection;
import java.util.Iterator;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.function.Function;

/**
 * The workflow facade: build a workflow call by call, then run it.
 *
 * <p><b>The engine is Rust.</b> Every construction call is delegated through
 * {@code com.openjiuwen.jni.JniWorkflow} to {@code openjiuwen-core}, which owns
 * the graph, the scheduler and the run; this class holds the resulting handle
 * and adapts Java objects to the JSON-in / JSON-out callbacks the bridge calls
 * (core rule: Rust implements behavior, Java only delegates).
 *
 * <p>That is also why this class is a facade over the bridge and not over a
 * Java {@code BaseWorkflow}: the Java reference implementation owns a
 * {@code PregelGraph} / {@code StreamGraph} / {@code ActorManager}, none of which
 * exist here. The signatures below mirror the reference surface
 * ({@code setStartComp} / {@code addWorkflowComp} / {@code setEndComp} /
 * {@code addConnection} / {@code addStreamConnection} /
 * {@code addConditionalConnection} / {@code invoke} / {@code stream} /
 * {@code draw}) but the behaviour is the Rust engine's.
 *
 * <h2>Which session does a component see?</h2>
 *
 * {@code invoke} / {@code stream} take a session the reference would wrap into a
 * {@code WorkflowSessionApi}; the shell does the same and hands that view to
 * every component callback of the run. Only the session <em>id</em> crosses the
 * JNI boundary (the engine keys its run on it), so the view's state, stream and
 * interaction surfaces are documentedly unwired: {@link WorkflowSessionApi}
 * carries no such methods to begin with, and a component that needs them needs
 * the Java engine this shell does not carry.
 *
 * <h2>Divergences from the Java reference (documented)</h2>
 *
 * <ol>
 *   <li>Components are JSON in / JSON out. A component is anything that is a
 *       {@link ComponentComposable} or a {@code Function<Object,Object>}; its
 *       inputs are the engine's projected inputs (a Map / List / scalar) and its
 *       return value is serialized as JSON. There is no Java graph engine to
 *       adapt an arbitrary object against, so an object of any other shape is
 *       rejected at registration ({@code WORKFLOW_COMPONENT_ABILITY_INVALID}).</li>
 *   <li>A component's return value is always serialized as JSON, so returning a
 *       bare {@code String} yields a JSON <em>string</em>; return a Map / List /
 *       {@code JsonNode} for a structured node output.</li>
 *   <li>{@code stream} is eager: the engine run completes inside the call and the
 *       chunks are then iterated, rather than being produced incrementally.</li>
 *   <li>{@code invoke}'s {@code isSub} and {@code skipInputsValidate} flags have
 *       no counterpart in the bridge: {@code isSub=true} raises (sub-workflow
 *       execution needs the Java engine) and {@code skipInputsValidate} is inert
 *       because the shell performs no input validation of its own.</li>
 *   <li>{@code draw} is Mermaid-only; {@code drawBytes} (png / svg) is not
 *       offered. The diagram is empty when the engine is not built with
 *       {@code WORKFLOW_DRAWABLE}.</li>
 *   <li>One instance runs one workflow at a time: a run is serialized on this
 *       object's monitor.</li>
 * </ol>
 *
 * <p>Close the workflow to drop its engine handle; the handle is a
 * process-global resource (see {@code JniWorkflow}).
 */
public class Workflow implements AutoCloseable {

    private static final ObjectMapper MAPPER = new ObjectMapper();

    /** The card crosses the bridge with snake_case keys ({@code input_params}). */
    private static final ObjectMapper CARD_MAPPER = new ObjectMapper()
            .setPropertyNamingStrategy(PropertyNamingStrategies.SNAKE_CASE);

    private final WorkflowCard card;
    private final long handle;
    private final Object runLock = new Object();

    /** The run's session view, visible to component callbacks; set per run. */
    private volatile WorkflowSessionApi currentSession;

    /** The run's model context, visible to component callbacks; set per run. */
    private volatile ModelContext currentContext;

    /**
     * Create a workflow with a generated card.
     */
    public Workflow() {
        this(null);
    }

    /**
     * Create a workflow.
     *
     * @param card the workflow card; null asks for a generated one
     */
    public Workflow(WorkflowCard card) {
        this.card = card != null ? card : new WorkflowCard();
        String cardJson;
        try {
            cardJson = CARD_MAPPER.writeValueAsString(this.card);
        } catch (JsonProcessingException e) {
            throw ErrorHelper.buildError(StatusCode.WORKFLOW_COMPONENT_SCHEMA_INVALID,
                    "the workflow card could not be serialized: " + e.getMessage(), null, e,
                    Map.of("comp_id", "workflow_card", "workflow", String.valueOf(this.card.getId())));
        }
        this.handle = JniWorkflow.nativeCreate(cardJson);
        if (this.handle == 0) {
            throw ErrorHelper.buildError(StatusCode.WORKFLOW_COMPONENT_SCHEMA_INVALID,
                    "the engine could not read the workflow card JSON", null, null,
                    Map.of("comp_id", "workflow_card", "workflow", String.valueOf(this.card.getId())));
        }
    }

    /**
     * The workflow card this facade was built with.
     */
    public WorkflowCard getCard() {
        return card;
    }

    // =========================================================================
    // Construction
    // =========================================================================

    /**
     * Register the start component.
     *
     * @param startCompId  the component id
     * @param component    a {@link ComponentComposable} or a
     *                     {@code Function<Object,Object>}
     * @param inputsSchema the start node's inputs schema (a Map, a POJO, or a
     *                     {@code Class<?>} for reflection-based schema), or null
     * @return this
     */
    public Workflow setStartComp(String startCompId, Object component, Object inputsSchema) {
        return setStartComp(startCompId, component, inputsSchema, null);
    }

    /**
     * Register the start component.
     *
     * @param startCompId   the component id
     * @param component     the node body
     * @param inputsSchema  the inputs schema (or null)
     * @param outputsSchema the outputs schema (or null)
     * @return this
     */
    public Workflow setStartComp(String startCompId, Object component, Object inputsSchema,
                                 Object outputsSchema) {
        Map<String, Object> args = new LinkedHashMap<>();
        putSchema(args, "inputs_schema", inputsSchema, startCompId);
        putSchema(args, "outputs_schema", outputsSchema, startCompId);
        return checkBuilder(JniWorkflow.nativeSetStartComp(handle, startCompId,
                body(component, null, startCompId), writeJson(args)), "setStartComp(" + startCompId + ")");
    }

    /**
     * Register an ordinary component (the {@code INVOKE} ability).
     *
     * @param compId        the component id
     * @param component     the node body
     * @param inputsSchema  the inputs schema (or null)
     * @return this
     */
    public Workflow addWorkflowComp(String compId, Object component, Object inputsSchema) {
        return addWorkflowComp(new CompSpec(compId, component, null, inputsSchema, null, null, null, null));
    }

    /**
     * Register an ordinary component (the {@code INVOKE} ability).
     *
     * @param compId         the component id
     * @param component      the node body
     * @param inputsSchema   the inputs schema (or null)
     * @param outputsSchema  the outputs schema (or null)
     * @return this
     */
    public Workflow addWorkflowComp(String compId, Object component, Object inputsSchema,
                                    Object outputsSchema) {
        return addWorkflowComp(new CompSpec(compId, component, null, inputsSchema, outputsSchema, null, null, null));
    }

    /**
     * Register an ordinary component, declaring every registration arg.
     *
     * @param compId              the component id
     * @param component           the node body
     * @param waitForAll          whether the node waits for all of its inputs; null
     *                            leaves the engine default
     * @param inputsSchema        the inputs schema (or null)
     * @param outputsSchema       the outputs schema (or null)
     * @param streamInputsSchema  the streaming inputs schema (or null)
     * @param streamOutputsSchema the streaming outputs schema (or null)
     * @param compAbility         the abilities to register; null or empty means
     *                            {@link ComponentAbility#INVOKE}. The first one
     *                            decides which method of a
     *                            {@link ComponentExecutable} the callback runs;
     *                            the engine is told all of them
     * @return this
     */
    /** 追加工作流组件入参。 */
    public record CompSpec(String compId, Object component, Boolean waitForAll, Object inputsSchema,
            Object outputsSchema, Object streamInputsSchema, Object streamOutputsSchema,
            List<ComponentAbility> compAbility) {
    }

    public Workflow addWorkflowComp(CompSpec spec) {
        String compId = spec.compId();
        Object component = spec.component();
        Boolean waitForAll = spec.waitForAll();
        Object inputsSchema = spec.inputsSchema();
        Object outputsSchema = spec.outputsSchema();
        Object streamInputsSchema = spec.streamInputsSchema();
        Object streamOutputsSchema = spec.streamOutputsSchema();
        List<ComponentAbility> compAbility = spec.compAbility();
        Map<String, Object> args = new LinkedHashMap<>();
        if (waitForAll != null) {
            args.put("wait_for_all", waitForAll);
        }
        putSchema(args, "inputs_schema", inputsSchema, compId);
        putSchema(args, "outputs_schema", outputsSchema, compId);
        putSchema(args, "stream_inputs_schema", streamInputsSchema, compId);
        putSchema(args, "stream_outputs_schema", streamOutputsSchema, compId);
        if (compAbility != null && !compAbility.isEmpty()) {
            List<String> abilities = new ArrayList<>(compAbility.size());
            for (ComponentAbility ability : compAbility) {
                abilities.add(ability.toInternal());
            }
            args.put("comp_ability", abilities);
        }
        return checkBuilder(JniWorkflow.nativeAddComponent(handle, compId,
                        body(component, primaryAbility(compAbility), compId), writeJson(args)),
                "addWorkflowComp(new CompSpec(" + compId + "))");
    }

    /**
     * Register the end component (the {@code INVOKE} ability).
     *
     * @param endCompId     the component id
     * @param component     the node body
     * @param inputsSchema  the inputs schema (or null)
     * @return this
     */
    public Workflow setEndComp(String endCompId, Object component, Object inputsSchema) {
        return setEndComp(new EndCompSpec(endCompId, component, inputsSchema, null, null, null, null));
    }

    /**
     * Register the end component (the {@code INVOKE} ability).
     *
     * @param endCompId      the component id
     * @param component      the node body
     * @param inputsSchema   the inputs schema (or null)
     * @param outputsSchema  the outputs schema (or null)
     * @return this
     */
    public Workflow setEndComp(String endCompId, Object component, Object inputsSchema,
                               Object outputsSchema) {
        return setEndComp(new EndCompSpec(endCompId, component, inputsSchema, outputsSchema, null, null, null));
    }

    /**
     * Register the end component, declaring every registration arg.
     *
     * @param endCompId           the component id
     * @param component           the node body
     * @param inputsSchema        the inputs schema (or null)
     * @param outputsSchema       the outputs schema (or null)
     * @param streamInputsSchema  the streaming inputs schema (or null)
     * @param streamOutputsSchema the streaming outputs schema (or null)
     * @param responseMode        {@code "streaming"} makes the end node answer
     *                            chunks (the {@link ComponentAbility#STREAM}
     *                            ability); anything else is a plain response
     * @return this
     */
    /** 设置结束组件入参。 */
    public record EndCompSpec(String endCompId, Object component, Object inputsSchema,
            Object outputsSchema, Object streamInputsSchema, Object streamOutputsSchema,
            String responseMode) {
    }

    public Workflow setEndComp(EndCompSpec spec) {
        String endCompId = spec.endCompId();
        Object component = spec.component();
        Object inputsSchema = spec.inputsSchema();
        Object outputsSchema = spec.outputsSchema();
        Object streamInputsSchema = spec.streamInputsSchema();
        Object streamOutputsSchema = spec.streamOutputsSchema();
        String responseMode = spec.responseMode();
        Map<String, Object> args = new LinkedHashMap<>();
        putSchema(args, "inputs_schema", inputsSchema, endCompId);
        putSchema(args, "outputs_schema", outputsSchema, endCompId);
        putSchema(args, "stream_inputs_schema", streamInputsSchema, endCompId);
        putSchema(args, "stream_outputs_schema", streamOutputsSchema, endCompId);
        if (responseMode != null) {
            args.put("response_mode", responseMode);
        }
        ComponentAbility ability = "streaming".equals(responseMode)
                ? ComponentAbility.STREAM : ComponentAbility.INVOKE;
        return checkBuilder(JniWorkflow.nativeSetEndComp(handle, endCompId,
                        body(component, ability, endCompId), writeJson(args)),
                "setEndComp(new EndCompSpec(" + endCompId + "))");
    }

    /**
     * Add a data edge.
     *
     * @param srcCompId    the source component id, or a list of source ids
     * @param targetCompId the target component id
     * @return this
     */
    public Workflow addConnection(Object srcCompId, String targetCompId) {
        return checkBuilder(JniWorkflow.nativeAddConnection(handle, edgeSourceJson(srcCompId),
                targetCompId), "addConnection(" + srcCompId + "->" + targetCompId + ")");
    }

    /**
     * Add a streaming data edge (the graph still gets a normal edge).
     *
     * @param srcCompId    the source component id
     * @param targetCompId the target component id
     * @return this
     */
    public Workflow addStreamConnection(String srcCompId, String targetCompId) {
        return checkBuilder(JniWorkflow.nativeAddStreamConnection(handle, srcCompId, targetCompId),
                "addStreamConnection(" + srcCompId + "->" + targetCompId + ")");
    }

    /**
     * Add a conditional edge.
     *
     * @param srcCompId the source component id
     * @param router    a {@link Router} / {@link BranchRouter}, any
     *                  {@code Function<Object,Object>}, or a lambda: it is handed
     *                  the source node's output and answers one target comp id, a
     *                  list of them, or null / empty for "fire nothing"
     * @return this
     */
    public Workflow addConditionalConnection(String srcCompId, Object router) {
        return checkBuilder(JniWorkflow.nativeAddConditionalConnection(handle, srcCompId,
                        routerAdapter(router, srcCompId), branchTargetsJson(router)),
                "addConditionalConnection(" + srcCompId + ")");
    }

    /**
     * Add a conditional edge (the lambda overload, {@code @FunctionalInterface}
     * friendly).
     *
     * @param srcCompId the source component id
     * @param router    the routing function
     * @return this
     */
    public Workflow addConditionalConnection(String srcCompId, Function<Object, Object> router) {
        return addConditionalConnection(srcCompId, (Object) router);
    }

    // =========================================================================
    // Execution
    // =========================================================================

    /**
     * Run the workflow to completion.
     *
     * @param inputs  the workflow inputs: a Map / POJO, or a String holding JSON
     * @param session the session: null, a session id, a {@link Session} /
     *                {@link BaseSession}, or a {@link WorkflowSessionApi}
     * @param context the model context handed to this run's components (may be null)
     * @return the run's output
     */
    public WorkflowOutput invoke(Object inputs, Object session, ModelContext context) {
        return invoke(inputs, session, context, false);
    }

    /**
     * Run the workflow to completion.
     *
     * @param inputs  the workflow inputs
     * @param session the session
     * @param context the model context
     * @param isSub   must be false: sub-workflow execution needs the Java engine
     * @return the run's output
     */
    public WorkflowOutput invoke(Object inputs, Object session, ModelContext context, boolean isSub) {
        return invoke(inputs, session, context, isSub, false);
    }

    /**
     * Run the workflow to completion.
     *
     * @param inputs            the workflow inputs
     * @param session           the session
     * @param context           the model context
     * @param isSub             must be false: sub-workflow execution needs the
     *                          Java engine
     * @param skipInputsValidate inert: the shell validates no inputs of its own
     *                          (the engine does)
     * @return the run's output
     */
    public WorkflowOutput invoke(Object inputs, Object session, ModelContext context, boolean isSub,
                                 boolean skipInputsValidate) {
        if (isSub) {
            throw new UnsupportedOperationException("Workflow.invoke(isSub=true): sub-workflow execution"
                    + " needs the java graph engine, which the thin shell does not carry");
        }
        String inputsJson = inputsJson(inputs);
        String resultJson = runBound(session, context,
                sessionId -> JniWorkflow.nativeInvoke(handle, inputsJson, sessionId));
        Object parsed = parseResult(resultJson, "Workflow.invoke");
        throwIfError(parsed, "Workflow.invoke");
        if (parsed instanceof Map<?, ?> map) {
            WorkflowExecutionState state = WorkflowExecutionState.fromWire(map.get("state"));
            return new WorkflowOutput(map.get("result"),
                    state != null ? state : WorkflowExecutionState.COMPLETED);
        }
        return new WorkflowOutput(parsed, WorkflowExecutionState.COMPLETED);
    }

    /**
     * Run the workflow and collect its chunks (output mode).
     *
     * @param inputs  the workflow inputs
     * @param session the session
     * @param context the model context
     * @return the run's chunks, in emission order
     */
    public Iterator<WorkflowChunk> stream(Object inputs, Object session, ModelContext context) {
        return stream(inputs, session, context, List.of(StreamMode.OUTPUT));
    }

    /**
     * Run the workflow and collect its chunks.
     *
     * @param inputs      the workflow inputs
     * @param session     the session
     * @param context     the model context
     * @param streamModes the stream modes to collect; null or empty means the
     *                    engine default
     * @return the run's chunks, in emission order
     */
    public Iterator<WorkflowChunk> stream(Object inputs, Object session, ModelContext context,
                                          List<StreamMode> streamModes) {
        String inputsJson = inputsJson(inputs);
        String modesJson = modesJson(streamModes);
        String resultJson = runBound(session, context,
                sessionId -> JniWorkflow.nativeStream(handle, inputsJson, sessionId, modesJson));
        Object parsed = parseResult(resultJson, "Workflow.stream");
        throwIfError(parsed, "Workflow.stream");
        if (!(parsed instanceof Collection<?> entries)) {
            throw ErrorHelper.buildError(StatusCode.WORKFLOW_EXECUTION_ERROR,
                    "Workflow.stream answered no chunk array", null, null,
                    Map.of("reason", "expected a JSON array, got "
                                    + (parsed == null ? "null" : parsed.getClass().getSimpleName()),
                            "workflow", String.valueOf(card.getId())));
        }
        List<WorkflowChunk> chunks = new ArrayList<>(entries.size());
        for (Object entry : entries) {
            if (entry instanceof Map<?, ?> chunk) {
                chunks.add(new OutputSchema(textValue(chunk.get("type")),
                        intValue(chunk.get("index")), chunk.get("payload")));
            }
        }
        return chunks.iterator();
    }

    /**
     * Run the workflow and collect its chunks.
     *
     * @param inputs            the workflow inputs
     * @param session           the session
     * @param context           the model context
     * @param streamModes       the stream modes to collect
     * @param isSub             must be false: sub-workflow streaming needs the
     *                          Java engine
     * @param skipInputsValidate inert
     * @return the run's chunks, in emission order
     */
    public Iterator<WorkflowChunk> stream(Object inputs, Object session, ModelContext context,
                                          List<StreamMode> streamModes, boolean isSub,
                                          boolean skipInputsValidate) {
        if (isSub) {
            throw new UnsupportedOperationException("Workflow.stream(isSub=true): sub-workflow streaming"
                    + " needs the java graph engine, which the thin shell does not carry");
        }
        return stream(inputs, session, context, streamModes);
    }

    // =========================================================================
    // Visualization
    // =========================================================================

    /**
     * Render the workflow structure as Mermaid source.
     *
     * @return the Mermaid script, or an empty string when the engine is not
     *         built with {@code WORKFLOW_DRAWABLE}
     */
    public String draw() {
        return draw("", "mermaid", false, false);
    }

    /**
     * Render the workflow structure as Mermaid source.
     *
     * @param title the diagram title (empty for the default)
     * @return the Mermaid script
     */
    public String draw(String title) {
        return draw(title, "mermaid", false, false);
    }

    /**
     * Render the workflow structure as Mermaid source.
     *
     * @param title          the diagram title
     * @param outputFormat   {@code "mermaid"} (the only supported format)
     * @param expandSubgraph {@code true} / {@code false}, or an integer level
     * @return the Mermaid script
     */
    public String draw(Object title, String outputFormat, Object expandSubgraph) {
        return draw(title, outputFormat, expandSubgraph, false);
    }

    /**
     * Render the workflow structure as Mermaid source.
     *
     * @param title           the diagram title
     * @param outputFormat    {@code "mermaid"} (the only supported format); the
     *                        reference's png / svg are not offered
     * @param expandSubgraph  {@code true} / {@code false}, or an integer level
     * @param enableAnimation accepted for signature compatibility; the renderer
     *                        has no animation, so it is ignored
     * @return the Mermaid script
     */
    public String draw(Object title, String outputFormat, Object expandSubgraph,
                       Object enableAnimation) {
        if (outputFormat != null && !outputFormat.isEmpty()
                && !"mermaid".equalsIgnoreCase(outputFormat)) {
            throw new UnsupportedOperationException(
                    "Workflow.draw: only mermaid output is supported, got \"" + outputFormat + "\"");
        }
        String drawn = JniWorkflow.nativeDraw(handle, title == null ? "" : title.toString(),
                expandJson(expandSubgraph));
        if (drawn == null) {
            return "";
        }
        // Diagram source never starts with '{'; an error object does.
        if (drawn.startsWith("{")) {
            Object parsed = tryParse(drawn);
            if (parsed != null) {
                throwIfError(parsed, "Workflow.draw");
            }
        }
        return drawn;
    }

    // =========================================================================
    // Lifecycle
    // =========================================================================

    /**
     * Drop the engine handle (idempotent). Every later call on this instance is
     * answered as an unknown handle.
     */
    @Override
    public void close() {
        JniWorkflow.nativeRelease(handle);
    }

    @Override
    public String toString() {
        return "Workflow{id=" + card.getId() + ", name=" + card.getName() + '}';
    }

    // =========================================================================
    // Component / router adaptation
    // =========================================================================

    /**
     * Adapt a Java object to the JSON-in / JSON-out callback the bridge calls.
     * The returned body reads the run's session view and model context at call
     * time (they are set per run by {@link #runBound}).
     */
    private JniWorkflowComponent body(Object component, ComponentAbility ability, String compId) {
        if (component == null) {
            throw componentInvalid(compId, ability, "the component is null");
        }
        if (component instanceof ComponentComposable composable) {
            // 在构造组件时读取当前运行的会话/上下文，lambda 内不再直接引用字段。
            WorkflowSessionApi session = currentSession;
            ModelContext context = currentContext;
            return inputsJson -> writeJson(composable.run(ability, fromJson(inputsJson),
                    session, context));
        }
        if (component instanceof Function<?, ?> function) {
            @SuppressWarnings("unchecked")
            Function<Object, Object> callable = (Function<Object, Object>) function;
            return inputsJson -> writeJson(callable.apply(fromJson(inputsJson)));
        }
        throw componentInvalid(compId, ability, "a component must implement ComponentComposable or be"
                + " a Function<Object,Object>, got " + component.getClass().getName());
    }

    private BaseError componentInvalid(String compId, ComponentAbility ability, String reason) {
        return ErrorHelper.buildError(StatusCode.WORKFLOW_COMPONENT_ABILITY_INVALID,
                reason, null, null,
                Map.of("comp_id", String.valueOf(compId),
                        "ability", String.valueOf(ability),
                        "workflow", String.valueOf(card.getId())));
    }

    /**
     * Adapt a router to the bridge's selection callback: the source node's
     * output in, the selected target id(s) out.
     */
    private JniWorkflowRouter routerAdapter(Object router, String srcCompId) {
        if (router instanceof BranchRouter branchRouter) {
            return sourceOutputJson -> selectionJson(branchRouter.apply(fromJson(sourceOutputJson)),
                    srcCompId);
        }
        if (router instanceof Function<?, ?> function) {
            @SuppressWarnings("unchecked")
            Function<Object, Object> callable = (Function<Object, Object>) function;
            return sourceOutputJson -> selectionJson(callable.apply(fromJson(sourceOutputJson)),
                    srcCompId);
        }
        throw ErrorHelper.buildError(StatusCode.WORKFLOW_CONDITION_EDGE_INVALID,
                "a router must be a BranchRouter or a Function<Object,Object>, got "
                        + (router == null ? "null" : router.getClass().getName()), null, null,
                Map.of("src_cmp_id", String.valueOf(srcCompId),
                        "workflow", String.valueOf(card.getId())));
    }

    private String selectionJson(Object selection, String srcCompId) {
        if (selection == null) {
            return "";
        }
        if (selection instanceof String id) {
            return id;
        }
        if (selection instanceof Collection<?> targets) {
            List<String> ids = new ArrayList<>(targets.size());
            for (Object target : targets) {
                if (!(target instanceof String id) || id.isEmpty()) {
                    throw ErrorHelper.buildError(StatusCode.WORKFLOW_CONDITION_EDGE_INVALID,
                            "a router must answer target comp ids, got "
                                    + (target == null ? "null" : target.getClass().getName()),
                            null, null,
                            Map.of("src_cmp_id", String.valueOf(srcCompId),
                                    "workflow", String.valueOf(card.getId())));
                }
                ids.add(id);
            }
            return writeJson(ids);
        }
        throw ErrorHelper.buildError(StatusCode.WORKFLOW_CONDITION_EDGE_INVALID,
                "a router must answer one target comp id or a list of them, got "
                        + selection.getClass().getName(), null, null,
                Map.of("src_cmp_id", String.valueOf(srcCompId),
                        "workflow", String.valueOf(card.getId())));
    }

    /**
     * The conditional edge's draw labels: the declared branch targets of a
     * {@link BranchRouter}, as a {@code {target: label}} object. A router with no
     * declaration contributes none.
     */
    private String branchTargetsJson(Object router) {
        if (!(router instanceof BranchRouter branchRouter)) {
            return "[]";
        }
        DrawableBranchRouter drawable = branchRouter.getDrawableBranchRouter();
        List<String> targets = drawable.getTargets();
        List<String> labels = drawable.getDatas();
        if (targets.isEmpty()) {
            return "[]";
        }
        Map<String, String> named = new LinkedHashMap<>();
        for (int index = 0; index < targets.size(); index++) {
            named.put(targets.get(index), labels.get(index));
        }
        return writeJson(named);
    }

    private static ComponentAbility primaryAbility(List<ComponentAbility> compAbility) {
        if (!(compAbility != null && !compAbility.isEmpty())) {
            throw new IllegalStateException("primaryAbility() returned no value");
        }
        return compAbility.get(0);
    }

    // =========================================================================
    // Run binding
    // =========================================================================

    /**
     * Bind the run's session view and model context for the duration of one
     * engine call, so the component callbacks of that run can see them.
     */
    private String runBound(Object session, ModelContext context, Function<String, String> call) {
        WorkflowSessionApi view = sessionView(session);
        synchronized (runLock) {
            currentSession = view;
            currentContext = context;
            try {
                return call.apply(view.getSessionId());
            } finally {
                currentSession = null;
                currentContext = null;
            }
        }
    }

    /**
     * The session view handed to this run's components and to the engine. A null
     * or blank session gets a generated id, so a component always sees a session
     * whose id is the engine's.
     */
    private WorkflowSessionApi sessionView(Object session) {
        if (session == null) {
            return new WorkflowSessionApi(null, null, null);
        }
        if (session instanceof WorkflowSessionApi api) {
            return api;
        }
        return sessionViewFromValue(session);
    }

    /**
     * 从 String / Session / BaseSession 形态的入参构造 session 视图；非法类型报错。
     *
     * @param session 非 null 且不是 {@link WorkflowSessionApi} 的会话入参
     * @return 会话视图
     * @throws com.openjiuwen.core.common.exception.BaseError 入参类型不受支持时抛出
     */
    private WorkflowSessionApi sessionViewFromValue(Object session) {
        if (session instanceof String text) {
            return text.isBlank()
                    ? new WorkflowSessionApi(null, null, null)
                    : new WorkflowSessionApi(null, text, null);
        }
        if (!(session instanceof Session base)) {
            throw ErrorHelper.buildError(StatusCode.WORKFLOW_EXECUTE_SESSION_INVALID,
                    "a session must be null, a String, a Session/BaseSession or a WorkflowSessionApi, got "
                            + session.getClass().getName(), null, null,
                    Map.of("workflow", String.valueOf(card.getId())));
        }
        String sessionId = base.getSessionId();
        if (sessionId == null || sessionId.isBlank()) {
            return new WorkflowSessionApi(null, null, null);
        }
        return new WorkflowSessionApi(base instanceof BaseSession parent ? parent : null,
                sessionId, null);
    }

    // =========================================================================
    // Argument marshalling
    // =========================================================================

    /** A builder call answers {@code "ok"} or an error object. */
    private Workflow checkBuilder(String resultJson, String what) {
        if ("ok".equals(resultJson)) {
            return this;
        }
        throw nativeFailure(resultJson, StatusCode.WORKFLOW_COMPILE_ERROR, what);
    }

    private BaseError nativeFailure(String resultJson, StatusCode status, String what) {
        Object parsed = tryParse(resultJson);
        String reason = String.valueOf(resultJson);
        if (parsed instanceof Map<?, ?> map && "error".equals(map.get("result_type"))) {
            reason = map.get("message") + " (native code " + map.get("code") + ")";
        }
        return ErrorHelper.buildError(status, what + " failed: " + reason, null, null,
                Map.of("workflow", String.valueOf(card.getId())));
    }

    private void throwIfError(Object parsed, String what) {
        if (parsed instanceof Map<?, ?> map && "error".equals(map.get("result_type"))) {
            throw ErrorHelper.buildError(StatusCode.WORKFLOW_EXECUTION_ERROR,
                    what + " failed: " + map.get("message") + " (native code " + map.get("code") + ")",
                    null, null, Map.of("workflow", String.valueOf(card.getId())));
        }
    }

    private static Object parseResult(String resultJson, String what) {
        if (resultJson == null || resultJson.isEmpty()) {
            throw new IllegalStateException(what + " answered an empty result");
        }
        return readJson(resultJson, what + " result");
    }

    /** Null when the text is not JSON at all (used to tell source from an error object). */
    private static Object tryParse(String text) {
        if (text == null || text.isEmpty()) {
            throw new IllegalStateException("tryParse() returned no value");
        }
        try {
            return MAPPER.readValue(text, Object.class);
        } catch (JsonProcessingException e) {
            throw new IllegalStateException("tryParse() returned no value");
        }
    }

    private static Object readJson(String text, String what) {
        try {
            return MAPPER.readValue(text, Object.class);
        } catch (JsonProcessingException e) {
            throw new IllegalStateException("Failed to parse " + what + ": " + e.getMessage(), e);
        }
    }

    private static Object fromJson(String inputsJson) {
        if (inputsJson == null || inputsJson.isEmpty()) {
            throw new IllegalStateException("fromJson() returned no value");
        }
        return readJson(inputsJson, "node inputs");
    }

    /** The inputs the engine will see: a Map / POJO, or a String holding JSON. */
    private String inputsJson(Object inputs) {
        if (inputs == null) {
            return "{}";
        }
        if (inputs instanceof String text) {
            return jsonTextOrEmpty(text);
        }
        return writeJson(inputs);
    }

    /**
     * 校验字符串形态的 inputs：空白串按空对象处理，其余必须是合法 JSON。
     *
     * @param text 字符串形态的 inputs
     * @return 原样返回的 JSON 文本，或空白串对应的 {@code "{}"}
     * @throws com.openjiuwen.core.common.exception.BaseError 文本不是合法 JSON 时抛出
     */
    private String jsonTextOrEmpty(String text) {
        if (text.isBlank()) {
            return "{}";
        }
        if (tryParse(text) == null) {
            throw ErrorHelper.buildError(StatusCode.WORKFLOW_EXECUTE_INPUT_INVALID,
                    "a String input must hold JSON", null, null,
                    Map.of("inputs", text, "workflow", String.valueOf(card.getId())));
        }
        return text;
    }

    private String edgeSourceJson(Object srcCompId) {
        if (srcCompId instanceof String id) {
            return writeJson(id);
        }
        if (srcCompId instanceof Collection<?> ids) {
            List<String> sources = new ArrayList<>(ids.size());
            for (Object id : ids) {
                if (!(id instanceof String text) || text.isEmpty()) {
                    throw ErrorHelper.buildError(StatusCode.WORKFLOW_EDGE_INVALID,
                            "a source id must be a non-empty string", null, null,
                            Map.of("src_cmp_id", String.valueOf(id),
                                    "workflow", String.valueOf(card.getId())));
                }
                sources.add(text);
            }
            return writeJson(sources);
        }
        throw ErrorHelper.buildError(StatusCode.WORKFLOW_EDGE_INVALID,
                "a source must be a comp id or a list of comp ids, got "
                        + (srcCompId == null ? "null" : srcCompId.getClass().getName()),
                null, null, Map.of("workflow", String.valueOf(card.getId())));
    }

    private static String modesJson(List<StreamMode> streamModes) {
        if (streamModes == null || streamModes.isEmpty()) {
            return "[]";
        }
        List<String> modes = new ArrayList<>(streamModes.size());
        for (StreamMode mode : streamModes) {
            modes.add(mode.getMode());
        }
        return writeJson(modes);
    }

    private static String expandJson(Object expandSubgraph) {
        if (expandSubgraph instanceof Boolean || expandSubgraph instanceof Number) {
            return expandSubgraph.toString();
        }
        if (expandSubgraph instanceof String text && !text.isBlank()) {
            return text;
        }
        return "false";
    }

    /** A schema arg: a Map, a POJO, or a {@code Class<?>} for a reflected schema. */
    private void putSchema(Map<String, Object> args, String key, Object schema, String compId) {
        if (schema == null) {
            return;
        }
        if (schema instanceof Class<?> clazz) {
            args.put(key, SchemaUtils.getSchemaDict(clazz));
            return;
        }
        try {
            MAPPER.valueToTree(schema);
        } catch (IllegalArgumentException e) {
            throw ErrorHelper.buildError(StatusCode.WORKFLOW_COMPONENT_SCHEMA_INVALID,
                    "the " + key + " could not be serialized: " + e.getMessage(), null, e,
                    Map.of("comp_id", String.valueOf(compId),
                            "workflow", String.valueOf(card.getId())));
        }
        args.put(key, schema);
    }

    private static String writeJson(Object value) {
        try {
            return MAPPER.writeValueAsString(value);
        } catch (JsonProcessingException e) {
            throw new IllegalStateException("Failed to serialize a value for the engine: "
                    + e.getMessage(), e);
        }
    }

    private static String textValue(Object value) {
        return value == null ? "" : value.toString();
    }

    private static int intValue(Object value) {
        return value instanceof Number number ? number.intValue() : 0;
    }
}
