/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent.stream;

import com.openjiuwen.core.session.AgentSessionApi;
import com.openjiuwen.core.session.stream.CustomSchema;
import com.openjiuwen.core.session.stream.OutputSchema;
import com.openjiuwen.core.session.stream.StreamEmitter;
import com.openjiuwen.core.session.stream.StreamMode;
import com.openjiuwen.core.session.stream.StreamWriter;
import com.openjiuwen.core.session.stream.StreamWriterManager;
import com.openjiuwen.core.session.stream.TraceSchema;

import java.util.List;
import java.util.Map;

/**
 * Bridges {@link AgentStreamEvent} streaming because {@code openjiuwen_src}
 * {@link StreamMode} has no {@code AGENT_EVENTS} (only OUTPUT / TRACE / CUSTOM).
 */
public final class AgentStreamSessionSupport {

    public static final String AGENT_EVENTS_ENABLED_STATE_KEY = "_agent_events_stream_enabled";

    private AgentStreamSessionSupport() {
    }

    public static void ensureStreamModes(AgentSessionApi session, List<StreamMode> streamModes) {
        if (session == null || streamModes == null || streamModes.isEmpty()) {
            return;
        }
        StreamWriterManager manager = session.getInner().streamWriterManager();
        for (StreamMode mode : streamModes) {
            if (manager.getWriter(mode) != null) {
                continue;
            }
            StreamEmitter emitter = manager.getStreamEmitter();
            switch (mode) {
                case OUTPUT -> manager.addWriter(
                        mode, new StreamWriter<>(emitter, OutputSchema.class, OutputSchema::fromMap));
                case TRACE -> manager.addWriter(
                        mode, new StreamWriter<>(emitter, TraceSchema.class, TraceSchema::fromMap));
                case CUSTOM -> manager.addWriter(
                        mode, new StreamWriter<>(emitter, CustomSchema.class, CustomSchema::fromMap));
                default -> {
                    // openjiuwen_src StreamMode has no AGENT_EVENTS; use enableAgentEvents() instead.
                }
            }
        }
    }

    public static void enableAgentEvents(AgentSessionApi session) {
        if (session == null) {
            return;
        }
        session.updateState(Map.of(AGENT_EVENTS_ENABLED_STATE_KEY, true));
    }

    public static void prepareStreamingSession(AgentSessionApi session) {
        ensureStreamModes(session, List.of(StreamMode.OUTPUT));
        enableAgentEvents(session);
    }

    public static boolean hasAgentEvents(AgentSessionApi session) {
        if (session == null) {
            return false;
        }
        Object flag = session.getState(AGENT_EVENTS_ENABLED_STATE_KEY);
        return Boolean.TRUE.equals(flag);
    }

    public static boolean hasOutputStream(AgentSessionApi session) {
        return session != null && session.getInner().streamWriterManager().getOutputWriter() != null;
    }

    /** True when the session can stream model tokens (OUTPUT writer and/or agent-events). */
    public static boolean shouldStreamModel(AgentSessionApi session) {
        return hasOutputStream(session) || hasAgentEvents(session);
    }

    public static void writeAgentStreamEvent(AgentSessionApi session, AgentStreamEvent event) {
        if (session == null || event == null || !hasAgentEvents(session)) {
            return;
        }
        StreamWriter<AgentStreamEvent> writer = new StreamWriter<>(
                session.getInner().streamWriterManager().getStreamEmitter(),
                AgentStreamEvent.class,
                AgentStreamEvent::fromMap);
        writer.write(event);
    }
}
