/*
 * agent-core-rust — API compatible with agent-core-java (0.1.12)
 */

package com.openjiuwen.core.singleagent;

import com.openjiuwen.core.foundation.tool.ToolCard;
import com.openjiuwen.core.foundation.tool.schema.ToolInfo;
import com.openjiuwen.core.singleagent.schema.AgentCard;

import java.util.ArrayList;
import java.util.List;
import java.util.concurrent.ConcurrentHashMap;

/**
 * Agent Ability Manager.
 * <p>
 * Mirrors agent-core-java's {@code AbilityManager}.
 * Stores available ability Cards for Agent (metadata only, no instances).
 */
public class AbilityManager {

    private final ConcurrentHashMap<String, ToolCard> tools = new ConcurrentHashMap<>();
    private final ConcurrentHashMap<String, AgentCard> agents = new ConcurrentHashMap<>();

    /**
     * Add an ability card.
     *
     * @param ability the ability card to add (ToolCard or AgentCard)
     * @return whether a new ability name was added
     */
    public AddAbilityResult add(Object ability) {
        boolean added = addSingle(ability);
        return new AddAbilityResult(added);
    }

    private boolean addSingle(Object ability) {
        if (ability instanceof ToolCard toolCard) {
            boolean added = !tools.containsKey(toolCard.getName());
            tools.put(toolCard.getName(), toolCard);
            return added;
        } else if (ability instanceof AgentCard agentCard) {
            boolean added = !agents.containsKey(agentCard.getName());
            agents.put(agentCard.getName(), agentCard);
            return added;
        }
        return false;
    }

    /**
     * Remove an ability by name.
     *
     * @param name ability name
     * @return removed ability, or null if not found
     */
    public Object remove(String name) {
        Object removed = tools.remove(name);
        if (removed == null) removed = agents.remove(name);
        return removed;
    }

    /**
     * Get an ability Card by name.
     *
     * @param name ability name
     * @return ability card, or null
     */
    public Object get(String name) {
        Object result = tools.get(name);
        if (result != null) return result;
        return agents.get(name);
    }

    /**
     * List all ability Cards.
     */
    public List<Object> list() {
        List<Object> abilities = new ArrayList<>();
        abilities.addAll(tools.values());
        abilities.addAll(agents.values());
        return abilities;
    }

    /**
     * Get ToolInfo list (for LLM usage).
     */
    public List<ToolInfo> listToolInfo() {
        List<ToolInfo> toolInfos = new ArrayList<>();
        for (ToolCard toolCard : tools.values()) {
            appendToolInfo(toolInfos, toolCard.toolInfo());
        }
        for (AgentCard agentCard : agents.values()) {
            // AgentCard.toolInfo() is declared to return Object (inherits BaseCard.toolInfo():Object)
            // — match agent-core-java's defensive instanceof check rather than a direct cast.
            appendToolInfo(toolInfos, agentCard.toolInfo());
        }
        return toolInfos;
    }

    /** Add a toolInfo object to the list only if it is actually a {@link ToolInfo}. */
    private static void appendToolInfo(List<ToolInfo> toolInfos, Object toolInfoObj) {
        if (toolInfoObj instanceof ToolInfo toolInfo) {
            toolInfos.add(toolInfo);
        }
    }

    /** Result returned by {@link #add(Object)}. */
    public record AddAbilityResult(boolean added) {}
}
