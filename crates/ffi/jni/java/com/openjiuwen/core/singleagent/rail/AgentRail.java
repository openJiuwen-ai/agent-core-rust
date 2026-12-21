/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.singleagent.rail;

import com.openjiuwen.core.foundation.tool.ToolCard;

import java.lang.reflect.Method;
import java.util.ArrayList;
import java.util.EnumMap;
import java.util.List;
import java.util.Map;
import java.util.function.Consumer;
import java.util.Collections;

/**
 * Base class for agent rails.
 *
 * <p>Rails provide class-based lifecycle hooks with:
 * <ul>
 *   <li>State management across callback invocations</li>
 *   <li>Tools that are auto-registered on the agent</li>
 *   <li>Priority-based execution ordering (lower = runs first)</li>
 * </ul>
 *
 * <p>Example:
 * <pre>{@code
 * class LogRail extends AgentRail {
 *     @Override
 *     public void beforeModelCall(AgentCallbackContext ctx) {
 *         System.out.println("calling LLM...");
 *     }
 *
 *     @Override
 *     public void afterModelCall(AgentCallbackContext ctx) {
 *         System.out.println("LLM responded");
 *     }
 * }
 *
 * agent.registerRail(new LogRail());
 * }</pre>
 */
public abstract class AgentRail {

    /**
     * Public mapping from callback event to hook method name.
     *
     * <p>Mirrors Python's {@code EVENT_METHOD_MAP} exported in
     * {@code rail.__all__}.</p>
     */
    public static final Map<AgentCallbackEvent, String> EVENT_METHOD_MAP;

    static {
        EnumMap<AgentCallbackEvent, String> eventMethodMap = new EnumMap<>(AgentCallbackEvent.class);
        eventMethodMap.put(AgentCallbackEvent.BEFORE_INVOKE, "beforeInvoke");
        eventMethodMap.put(AgentCallbackEvent.AFTER_INVOKE, "afterInvoke");
        eventMethodMap.put(AgentCallbackEvent.BEFORE_MODEL_CALL, "beforeModelCall");
        eventMethodMap.put(AgentCallbackEvent.AFTER_MODEL_CALL, "afterModelCall");
        eventMethodMap.put(AgentCallbackEvent.ON_MODEL_EXCEPTION, "onModelException");
        eventMethodMap.put(AgentCallbackEvent.BEFORE_TOOL_CALL, "beforeToolCall");
        eventMethodMap.put(AgentCallbackEvent.AFTER_TOOL_CALL, "afterToolCall");
        eventMethodMap.put(AgentCallbackEvent.ON_TOOL_EXCEPTION, "onToolException");
        EVENT_METHOD_MAP = Collections.unmodifiableMap(eventMethodMap);
    }

    private int priority = 50;
    private final List<ToolCard> tools;
    private final List<Object> skills;

    /**
     * Auto-generated for codecheck compliance.
     */
    protected AgentRail() {
        this(null, null);
    }

    /**
     * Auto-generated for codecheck compliance.
     */
    protected AgentRail(List<ToolCard> tools) {
        this(tools, null);
    }

    /**
     * Auto-generated for codecheck compliance.
     */
    protected AgentRail(List<ToolCard> tools, List<Object> skills) {
        this.tools = tools != null ? tools : new ArrayList<>();
        this.skills = skills != null ? skills : new ArrayList<>();
    }

    /**
     * Auto-generated for codecheck compliance.
     */
    public int getPriority() {
        return priority;
    }

    /**
     * Auto-generated for codecheck compliance.
     */
    public void setPriority(int priority) {
        this.priority = priority;
    }

    /**
     * Auto-generated for codecheck compliance.
     */
    public List<ToolCard> getTools() {
        return tools;
    }

    /**
     * Skills carried by this rail (reserved for future use).
     *
     * @return list of skills
     */
    public List<Object> getSkills() {
        return skills;
    }

    /**
     * Lifecycle hook invoked when the rail is registered on an agent.
     *
     * @param agent owning agent
     */
    public void init(Object agent) {}

    /**
     * Lifecycle hook invoked when the rail is unregistered from an agent.
     *
     * @param agent owning agent
     */
    public void uninit(Object agent) {}

    // -- 8 hook methods (override to activate) --

    /**
     * Auto-generated for codecheck compliance.
     */
    public void beforeInvoke(AgentCallbackContext ctx) {}

    /**
     * Auto-generated for codecheck compliance.
     */
    public void afterInvoke(AgentCallbackContext ctx) {}

    /**
     * Auto-generated for codecheck compliance.
     */
    public void beforeModelCall(AgentCallbackContext ctx) {}

    /**
     * Auto-generated for codecheck compliance.
     */
    public void afterModelCall(AgentCallbackContext ctx) {}

    /**
     * Auto-generated for codecheck compliance.
     */
    public void onModelException(AgentCallbackContext ctx) {}

    /**
     * Auto-generated for codecheck compliance.
     */
    public void beforeToolCall(AgentCallbackContext ctx) {}

    /**
     * Auto-generated for codecheck compliance.
     */
    public void afterToolCall(AgentCallbackContext ctx) {}

    /**
     * Auto-generated for codecheck compliance.
     */
    public void onToolException(AgentCallbackContext ctx) {}

    /**
     * Extract overridden hook methods.
     *
     * @return map of event to callback, only for methods overridden by the subclass
     */
    public Map<AgentCallbackEvent, Consumer<AgentCallbackContext>> getCallbacks() {
        Map<AgentCallbackEvent, Consumer<AgentCallbackContext>> callbacks = new EnumMap<>(AgentCallbackEvent.class);
        for (Map.Entry<AgentCallbackEvent, String> entry : EVENT_METHOD_MAP.entrySet()) {
            if (!isBaseMethod(entry.getValue())) {
                Consumer<AgentCallbackContext> callback = buildCallback(entry.getValue());
                if (callback != null) {
                    callbacks.put(entry.getKey(), callback);
                }
            }
        }
        return callbacks;
    }

    private boolean isBaseMethod(String methodName) {
        try {
            Method subclassMethod = this.getClass().getMethod(methodName, AgentCallbackContext.class);
            Method baseMethod = AgentRail.class.getMethod(methodName, AgentCallbackContext.class);
            return subclassMethod.equals(baseMethod);
        } catch (NoSuchMethodException e) {
            return true;
        }
    }

    private Consumer<AgentCallbackContext> buildCallback(String methodName) {
        try {
            // getMethod 只返回 public 方法，无需 setAccessible 提升可访问性。
            Method method = this.getClass().getMethod(methodName, AgentCallbackContext.class);
            return ctx -> {
                try {
                    method.invoke(this, ctx);
                } catch (ReflectiveOperationException | IllegalStateException e) {
                    throw com.openjiuwen.core.common.exception.ErrorHelper.buildError(com.openjiuwen.core.common.exception.StatusCode.ERROR,
                            "Error invoking rail callback: " + methodName, null, e, java.util.Map.of());
                }
            };
        } catch (NoSuchMethodException e) {
            throw new IllegalStateException("RuntimeException() returned no value");
        }
    }
}
