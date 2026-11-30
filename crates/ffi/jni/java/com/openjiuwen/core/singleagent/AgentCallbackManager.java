/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.singleagent;

import com.openjiuwen.core.singleagent.rail.AgentCallbackContext;
import com.openjiuwen.core.singleagent.rail.AgentCallbackEvent;
import com.openjiuwen.core.singleagent.rail.AgentRail;

import java.util.ArrayList;
import java.util.Collections;
import java.util.List;
import java.util.Map;
import java.util.concurrent.ConcurrentHashMap;
import java.util.function.Consumer;

/**
 * Manager for agent callback/rail registration and execution.
 *
 * <p>Data-view mirror of {@code openjiuwen_src}'s
 * {@code com.openjiuwen.core.singleagent.AgentCallbackManager}. In the
 * rust-sink architecture production rail dispatch fires from the Rust react
 * loop, so the {@code Runner.callbackFramework()} registration leg of the
 * vendored original is intentionally absent here; the local registry and
 * {@link #execute(AgentCallbackEvent, AgentCallbackContext)} dispatch are
 * kept so Java-side callers (e.g. a test {@code AgentCallbackFirer} wired to
 * {@code manager.execute}) and rail registration bookkeeping behave the same.
 *
 * <p>Supports both function-style and rail-style callbacks with priority ordering
 * (lower = runs first at registration, dispatched descending — same as the
 * vendored original).
 */
public class AgentCallbackManager {

    private final String agentId;
    private final Map<String, List<RegisteredCallback>> localCallbacks = new ConcurrentHashMap<>();
    private final Map<AgentRail, List<RailRegistration>> railRegistrations = new ConcurrentHashMap<>();

    /**
     * Auto-generated for codecheck compliance.
     */
    public AgentCallbackManager(String agentId) {
        this.agentId = agentId;
    }

    /**
     * Register an agent callback for an event.
     *
     * @param event    the agent callback event
     * @param callback the callback consumer
     * @param priority execution priority (lower = runs first)
     */
    public void registerCallback(AgentCallbackEvent event, Consumer<AgentCallbackContext> callback, int priority) {
        String agentEvent = getAgentEvent(event);
        localCallbacks
                .computeIfAbsent(agentEvent, key -> Collections.synchronizedList(new ArrayList<RegisteredCallback>()))
                .add(new RegisteredCallback(callback, priority));
        localCallbacks.get(agentEvent).sort((left, right) -> Integer.compare(right.priority(), left.priority()));
    }

    /**
     * Register an agent callback with default priority.
     */
    public void registerCallback(AgentCallbackEvent event, Consumer<AgentCallbackContext> callback) {
        registerCallback(event, callback, 100);
    }

    /**
     * Register a rail instance.
     *
     * @param rail  the AgentRail to register
     * @param agent the BaseAgent instance (for tool registration)
     */
    public void registerRail(AgentRail rail, Object agent) {
        rail.init(agent);
        List<RailRegistration> registrations = new ArrayList<>();
        for (Map.Entry<AgentCallbackEvent, Consumer<AgentCallbackContext>> entry : rail.getCallbacks().entrySet()) {
            registerCallback(entry.getKey(), entry.getValue(), rail.getPriority());
            registrations.add(new RailRegistration(entry.getKey(), entry.getValue()));
        }
        railRegistrations.put(rail, registrations);

        if (rail.getTools() != null && !rail.getTools().isEmpty()) {
            if (agent instanceof BaseAgent baseAgent) {
                for (Object toolCard : rail.getTools()) {
                    baseAgent.getAbilityManager().add(toolCard);
                }
            }
        }
    }

    /**
     * Unregister a rail instance.
     *
     * @param rail  the AgentRail to unregister
     * @param agent the BaseAgent instance (for tool removal)
     */
    public void unregisterRail(AgentRail rail, Object agent) {
        List<RailRegistration> registrations = railRegistrations.remove(rail);
        if (registrations != null) {
            for (RailRegistration registration : registrations) {
                unregister(registration.event(), registration.callback());
            }
        }

        removeRailTools(rail, agent);

        rail.uninit(agent);
    }

    /** 移除该 rail 注册的工具；用卫语句把嵌套压到 2 层以内。 */
    private void removeRailTools(AgentRail rail, Object agent) {
        if (!(agent instanceof BaseAgent baseAgent) || rail.getTools() == null || rail.getTools().isEmpty()) {
            return;
        }
        for (var toolCard : rail.getTools()) {
            if (toolCard.getName() != null) {
                baseAgent.getAbilityManager().remove(toolCard.getName());
            }
        }
    }

    /**
     * Unregister a callback from an event.
     *
     * @param event    the event
     * @param callback the original callback consumer
     */
    public void unregister(AgentCallbackEvent event, Consumer<AgentCallbackContext> callback) {
        String agentEvent = getAgentEvent(event);
        List<RegisteredCallback> callbacksForEvent = localCallbacks.get(agentEvent);
        if (callbacksForEvent == null) {
            return;
        }
        callbacksForEvent.removeIf(registeredCallback -> registeredCallback.callback().equals(callback));
        if (callbacksForEvent.isEmpty()) {
            localCallbacks.remove(agentEvent);
        }
    }

    /**
     * Clear hooks for a specific event or all events.
     *
     * @param event specific event to clear, or null to clear all
     */
    public void clear(AgentCallbackEvent event) {
        if (event != null) {
            String agentEvent = getAgentEvent(event);
            localCallbacks.remove(agentEvent);
            railRegistrations.values().forEach(registrations ->
                    registrations.removeIf(registration -> registration.event() == event));
        } else {
            localCallbacks.clear();
            railRegistrations.clear();
        }
    }

    /**
     * Check if any hooks are registered for an event.
     *
     * @param event the event to check
     * @return true if hooks are registered
     */
    public boolean hasHooks(AgentCallbackEvent event) {
        String agentEvent = getAgentEvent(event);
        List<RegisteredCallback> callbacksForEvent = localCallbacks.get(agentEvent);
        return callbacksForEvent != null && !callbacksForEvent.isEmpty();
    }

    /**
     * Execute all hooks for an event.
     *
     * @param event the event
     * @param ctx   the callback context
     */
    public void execute(AgentCallbackEvent event, AgentCallbackContext ctx) {
        String agentEvent = getAgentEvent(event);
        List<RegisteredCallback> callbacksForEvent = localCallbacks.get(agentEvent);
        if (callbacksForEvent == null) {
            return;
        }
        List<RegisteredCallback> snapshot = new ArrayList<RegisteredCallback>(callbacksForEvent);
        snapshot.sort((left, right) -> Integer.compare(right.priority(), left.priority()));
        for (RegisteredCallback registeredCallback : snapshot) {
            registeredCallback.callback().accept(ctx);
        }
    }

    /**
     * Generate event name with agent_id prefix.
     */
    private String getAgentEvent(AgentCallbackEvent event) {
        return agentId + "_" + event.getValue();
    }

    private record RailRegistration(AgentCallbackEvent event, Consumer<AgentCallbackContext> callback) {
    }

    private record RegisteredCallback(Consumer<AgentCallbackContext> callback, int priority) {
    }
}
