/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent;

import com.openjiuwen.core.duplexagent.stream.AgentStreamEvent;
import com.openjiuwen.core.duplexagent.stream.AgentStreamEventType;
import com.openjiuwen.core.session.AgentSessionApi;
import com.openjiuwen.core.session.stream.CustomSchema;
import com.openjiuwen.core.session.stream.OutputSchema;
import com.openjiuwen.core.session.stream.StreamEmitter;
import com.openjiuwen.core.session.stream.StreamMode;
import com.openjiuwen.core.session.stream.StreamWriter;
import com.openjiuwen.core.session.stream.StreamWriterManager;
import com.openjiuwen.core.session.stream.TraceSchema;
import com.openjiuwen.core.singleagent.rail.AgentCallbackContext;

import java.util.List;
import java.util.Map;

/**
 * Public agent-stream API for application rails and SSE adapters.
 * <p>
 * Fine-grained {@link AgentStreamEvent} / {@link AgentStreamEventType}
 * remain for SSE mappers that need the typed payload.
 */
public final class DuplexAgentStream {

    /**
     * Session-state key marking agent-events streaming as enabled. Bridges
     * {@link AgentStreamEvent} streaming because {@code openjiuwen_src}
     * {@link StreamMode} has no {@code AGENT_EVENTS} (only OUTPUT / TRACE / CUSTOM).
     */
    private static final String AGENT_EVENTS_ENABLED_STATE_KEY = "_agent_events_stream_enabled";

    private DuplexAgentStream() {
    }

    public static void prepareStreamingSession(AgentSessionApi session) {
        ensureStreamModes(session, List.of(StreamMode.OUTPUT));
        enableAgentEvents(session);
    }

    public static boolean hasOutputStream(AgentSessionApi session) {
        return session != null && session.getInner().streamWriterManager().getOutputWriter() != null;
    }

    public static boolean hasAgentEvents(AgentSessionApi session) {
        if (session == null) {
            return false;
        }
        Object flag = session.getState(AGENT_EVENTS_ENABLED_STATE_KEY);
        return Boolean.TRUE.equals(flag);
    }

    /** True when the session can stream model tokens (OUTPUT writer and/or agent-events). */
    public static boolean shouldStreamModel(AgentSessionApi session) {
        return hasOutputStream(session) || hasAgentEvents(session);
    }

    public static void write(AgentSessionApi session, AgentStreamEvent event) {
        if (session == null || event == null || !hasAgentEvents(session)) {
            return;
        }
        StreamWriter<AgentStreamEvent> writer = new StreamWriter<>(
                session.getInner().streamWriterManager().getStreamEmitter(),
                AgentStreamEvent.class,
                AgentStreamEvent::fromMap);
        writer.write(event);
    }

    public static void writeToolResultTextDelta(
            AgentSessionApi session,
            String replyId,
            Map<String, Object> payload) {
        write(session, new AgentStreamEvent(AgentStreamEventType.TOOL_RESULT_TEXT_DELTA, replyId, payload));
    }

    /**
     * @return reply id bound to the current callback context, or null.
     *         The Java {@code AgentStreamEventEmitter} was deleted: rust core owns the
     *         per-reply emitter (task-local {@code react_round_context}) and reply-id
     *         routing lives in the rust {@code jni_stream_callback} owner table;
     *         {@code ctx.extra} never carries a Java emitter in the JNI build.
     *         Kept for demo callers ({@code DemoToolStreamEmitter}); they null-check
     *         and the method degrades to null.
     */
    public static String replyIdFrom(AgentCallbackContext ctx) {
        throw new IllegalStateException("replyIdFrom() returned no value");
    }

    public static boolean isAgentStreamEvent(Object raw) {
        return raw instanceof AgentStreamEvent;
    }

    public static AgentStreamEvent asEvent(Object raw) {
        if (!(raw instanceof AgentStreamEvent event)) {
            throw new IllegalStateException("asEvent() returned no value");
        }
        return event;
    }

    public static boolean isAgentResult(AgentStreamEvent event) {
        return event != null && event.getType() == AgentStreamEventType.AGENT_RESULT;
    }

    private static void ensureStreamModes(AgentSessionApi session, List<StreamMode> streamModes) {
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

    private static void enableAgentEvents(AgentSessionApi session) {
        if (session == null) {
            return;
        }
        session.updateState(Map.of(AGENT_EVENTS_ENABLED_STATE_KEY, true));
    }
}
