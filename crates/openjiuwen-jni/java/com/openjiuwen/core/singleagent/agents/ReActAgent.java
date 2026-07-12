/*
 * agent-core-rust — API compatible with agent-core-java (0.1.12)
 */

package com.openjiuwen.core.singleagent.agents;

import com.openjiuwen.core.session.Session;
import com.openjiuwen.core.session.stream.StreamMode;
import com.openjiuwen.core.singleagent.AbilityManager;
import com.openjiuwen.core.singleagent.schema.AgentCard;

import java.util.Iterator;
import java.util.List;

/**
 * Base ReActAgent class in the agents sub-package.
 * <p>
 * The top-level {@code com.openjiuwen.core.singleagent.ReActAgent}
 * extends this class, mirroring agent-core-java's structure.
 * </p>
 */
public class ReActAgent extends com.openjiuwen.core.singleagent.BaseAgent {

    public ReActAgent(AgentCard card) {
        super(card);
    }

    @Override
    public com.openjiuwen.core.singleagent.BaseAgent configure(Object config) {
        // Actual implementation is in the top-level ReActAgent subclass
        throw new UnsupportedOperationException("configure() must be called on the top-level ReActAgent subclass");
    }

    @Override
    public Object getConfig() {
        throw new UnsupportedOperationException("getConfig() must be called on the top-level ReActAgent subclass");
    }

    @Override
    public Object invoke(Object inputs, Session session) {
        throw new UnsupportedOperationException("invoke() must be called on the top-level ReActAgent subclass");
    }

    @Override
    public Iterator<Object> stream(Object inputs, Session session, List<StreamMode> streamModes) {
        throw new UnsupportedOperationException("stream() must be called on the top-level ReActAgent subclass");
    }
}
