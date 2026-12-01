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
 * 工作流门面：先逐个声明组件与连线，再运行。
 *
 * <p><b>执行引擎由 Rust 实现。</b>所有构建与运行调用都经
 * {@code com.openjiuwen.jni.JniWorkflow} 转交给 {@code openjiuwen-core}，
 * 由它持有图结构、调度器与运行状态；本类只保存返回的句柄，并把 Java 对象
 * 适配成桥接层所需的 JSON 进出回调（分工原则：行为在 Rust，Java 只做转接）。
 *
 * <p>因此本类是桥接层的门面，而不是 Java {@code BaseWorkflow} 的门面：
 * Java 参考实现自带 {@code PregelGraph} / {@code StreamGraph} 等图模型，
 * 而这里的图完全由引擎侧持有。
 */
public class Workflow implements AutoCloseable {

    private static final ObjectMapper MAPPER = new ObjectMapper();

    /** 卡片以 snake_case 键跨桥传输（{@code input_params}). */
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
     * 创建使用自动生成卡片的工作流。
     */
    public Workflow() {
        this(null);
    }

    /**
     * 创建工作流。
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
     * 本次构建所用的工作流卡片。
     */
    public WorkflowCard getCard() {
        return card;
    }

    // =========================================================================
    // Construction
    // =========================================================================

    /**
     * 注册起始组件。
     *
     * @param startCompId  组件 ID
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
     * 注册起始组件。
     *
     * @param startCompId   组件 ID
     * @param component     节点实现
     * @param inputsSchema  输入 schema，可为 null
     * @param outputsSchema 输出 schema，可为 null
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
     * 注册普通组件（默认使用 {@code INVOKE} 能力）。
     *
     * @param compId        组件 ID
     * @param component     节点实现
     * @param inputsSchema  输入 schema，可为 null
     * @return this
     */
    public Workflow addWorkflowComp(String compId, Object component, Object inputsSchema) {
        return addWorkflowComp(new CompSpec(compId, component, null, inputsSchema, null, null, null, null));
    }

    /**
     * 注册普通组件（默认使用 {@code INVOKE} 能力）。
     *
     * @param compId         组件 ID
     * @param component      节点实现
     * @param inputsSchema   输入 schema，可为 null
     * @param outputsSchema  输出 schema，可为 null
     * @return this
     */
    public Workflow addWorkflowComp(String compId, Object component, Object inputsSchema,
                                    Object outputsSchema) {
        return addWorkflowComp(new CompSpec(compId, component, null, inputsSchema, outputsSchema, null, null, null));
    }

    /**
     * 注册普通组件，并完整声明所有注册参数。
     *
     * @param compId              组件 ID
     * @param component           节点实现
     * @param waitForAll          是否等待全部输入就绪；null 表示沿用引擎默认值
     *                            leaves the engine default
     * @param inputsSchema        输入 schema，可为 null
     * @param outputsSchema       输出 schema，可为 null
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
     * 注册结束组件（默认使用 {@code INVOKE} 能力）。
     *
     * @param endCompId     组件 ID
     * @param component     节点实现
     * @param inputsSchema  输入 schema，可为 null
     * @return this
     */
    public Workflow setEndComp(String endCompId, Object component, Object inputsSchema) {
        return setEndComp(new EndCompSpec(endCompId, component, inputsSchema, null, null, null, null));
    }

    /**
     * 注册结束组件（默认使用 {@code INVOKE} 能力）。
     *
     * @param endCompId      组件 ID
     * @param component      节点实现
     * @param inputsSchema   输入 schema，可为 null
     * @param outputsSchema  输出 schema，可为 null
     * @return this
     */
    public Workflow setEndComp(String endCompId, Object component, Object inputsSchema,
                               Object outputsSchema) {
        return setEndComp(new EndCompSpec(endCompId, component, inputsSchema, outputsSchema, null, null, null));
    }

    /**
     * 注册结束组件，并完整声明所有注册参数。
     *
     * @param endCompId           组件 ID
     * @param component           节点实现
     * @param inputsSchema        输入 schema，可为 null
     * @param outputsSchema       输出 schema，可为 null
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
     * 添加一条数据连线。
     *
     * @param srcCompId    源组件 ID, or a list of source ids
     * @param targetCompId 目标组件 ID
     * @return this
     */
    public Workflow addConnection(Object srcCompId, String targetCompId) {
        return checkBuilder(JniWorkflow.nativeAddConnection(handle, edgeSourceJson(srcCompId),
                targetCompId), "addConnection(" + srcCompId + "->" + targetCompId + ")");
    }

    /**
     * 添加一条流式数据连线（图结构中仍按普通连线登记）。
     *
     * @param srcCompId    源组件 ID
     * @param targetCompId 目标组件 ID
     * @return this
     */
    public Workflow addStreamConnection(String srcCompId, String targetCompId) {
        return checkBuilder(JniWorkflow.nativeAddStreamConnection(handle, srcCompId, targetCompId),
                "addStreamConnection(" + srcCompId + "->" + targetCompId + ")");
    }

    /**
     * 添加一条条件连线。
     *
     * @param srcCompId 源组件 ID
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
     * 添加一条条件连线（lambda 重载，{@code @FunctionalInterface}
     * friendly).
     *
     * @param srcCompId 源组件 ID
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
     * 运行工作流直至结束。
     *
     * @param inputs  工作流输入: a Map / POJO, or a String holding JSON
     * @param session 会话: null, a session id, a {@link Session} /
     *                {@link BaseSession}, or a {@link WorkflowSessionApi}
     * @param context 模型上下文 handed to this run's components (may be null)
     * @return 运行结果
     */
    public WorkflowOutput invoke(Object inputs, Object session, ModelContext context) {
        return invoke(inputs, session, context, false);
    }

    /**
     * 运行工作流直至结束。
     *
     * @param inputs  工作流输入
     * @param session 会话
     * @param context 模型上下文
     * @param isSub   必须为 false；子工作流执行依赖 Java 引擎
     * @return 运行结果
     */
    public WorkflowOutput invoke(Object inputs, Object session, ModelContext context, boolean isSub) {
        return invoke(inputs, session, context, isSub, false);
    }

    /**
     * 运行工作流直至结束。
     *
     * @param inputs            工作流输入
     * @param session           会话
     * @param context           模型上下文
     * @param isSub             必须为 false；子工作流执行依赖
     *                          Java 图引擎
     * @param skipInputsValidate inert: the shell validates no inputs of its own
     *                          (the engine does)
     * @return 运行结果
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
     * 运行工作流并收集输出分片（仅 OUTPUT 模式）。
     *
     * @param inputs  工作流输入
     * @param session 会话
     * @param context 模型上下文
     * @return 按产出顺序返回的分片
     */
    public Iterator<WorkflowChunk> stream(Object inputs, Object session, ModelContext context) {
        return stream(inputs, session, context, List.of(StreamMode.OUTPUT));
    }

    /**
     * 运行工作流并收集输出分片。
     *
     * @param inputs      工作流输入
     * @param session     会话
     * @param context     模型上下文
     * @param streamModes 要收集的流模式；null 或空表示使用引擎默认值
     *                    engine default
     * @return 按产出顺序返回的分片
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
     * 运行工作流并收集输出分片。
     *
     * @param inputs            工作流输入
     * @param session           会话
     * @param context           模型上下文
     * @param streamModes       the stream modes to collect
     * @param isSub             must be false: sub-workflow streaming needs the
     *                          Java 图引擎
     * @param skipInputsValidate inert
     * @return 按产出顺序返回的分片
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
     * 把工作流结构渲染为 Mermaid 文本。
     *
     * @return Mermaid 文本, or an empty string when the engine is not
     *         built with {@code WORKFLOW_DRAWABLE}
     */
    public String draw() {
        return draw("", "mermaid", false, false);
    }

    /**
     * 把工作流结构渲染为 Mermaid 文本。
     *
     * @param title 图表标题 (empty for the default)
     * @return Mermaid 文本
     */
    public String draw(String title) {
        return draw(title, "mermaid", false, false);
    }

    /**
     * 把工作流结构渲染为 Mermaid 文本。
     *
     * @param title          图表标题
     * @param outputFormat   "mermaid"（唯一支持的格式）
     * @param expandSubgraph true/false 或整数层级
     * @return Mermaid 文本
     */
    public String draw(Object title, String outputFormat, Object expandSubgraph) {
        return draw(title, outputFormat, expandSubgraph, false);
    }

    /**
     * 把工作流结构渲染为 Mermaid 文本。
     *
     * @param title           图表标题
     * @param outputFormat    "mermaid"（唯一支持的格式）; the
     *                        reference's png / svg are not offered
     * @param expandSubgraph  true/false 或整数层级
     * @param enableAnimation accepted for signature compatibility; the renderer
     *                        has no animation, so it is ignored
     * @return Mermaid 文本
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
     * 释放引擎句柄（幂等）。调用后本实例的其余方法均不可再用；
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
     * 把 Java 对象适配为桥接层调用的 JSON 进出回调。
     * 返回的回调在调用时读取本次运行的会话视图与模型上下文
     * （两者由 {@link #runBound} 在每次运行时设置）。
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
     * 把路由适配为桥接层的选择回调：源节点的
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
     * 条件连线用于绘图的标签：该路由器声明的各个分支目标；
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
     * 在一次引擎调用期间绑定该次运行的会话视图与模型上下文，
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
     * 交给本次运行各组件与引擎的会话视图；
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

    /** 文本并非 JSON 时返回 null（用于区分绘图源码与错误对象or object). */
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

    /** 引擎可见的入参：Map、POJO 或 JSON 字符串. */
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
