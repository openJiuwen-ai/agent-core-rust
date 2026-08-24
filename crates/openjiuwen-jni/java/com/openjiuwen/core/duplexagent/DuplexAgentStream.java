/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent;

import com.openjiuwen.core.duplexagent.stream.AgentStreamEvent;
import com.openjiuwen.core.duplexagent.stream.AgentStreamEventEmitter;
import com.openjiuwen.core.duplexagent.stream.AgentStreamEventType;
import com.openjiuwen.core.duplexagent.stream.AgentStreamSessionSupport;
import com.openjiuwen.core.session.AgentSessionApi;
import com.openjiuwen.core.singleagent.rail.AgentCallbackContext;

import java.util.Map;

/**
 * Public agent-stream API for application rails and SSE adapters.
 * <p>
 * Prefer this over {@link AgentStreamSessionSupport} / {@link AgentStreamEventEmitter}
 * construction helpers. Fine-grained {@link AgentStreamEvent} / {@link AgentStreamEventType}
 * remain for SSE mappers that need the typed payload.
 */
public final class DuplexAgentStream {

    public static final String EMITTER_CONTEXT_KEY = AgentStreamEventEmitter.CONTEXT_KEY;

    private DuplexAgentStream() {
    }

    public static void prepareStreamingSession(AgentSessionApi session) {
        AgentStreamSessionSupport.prepareStreamingSession(session);
    }

    public static boolean hasOutputStream(AgentSessionApi session) {
        return AgentStreamSessionSupport.hasOutputStream(session);
    }

    public static boolean hasAgentEvents(AgentSessionApi session) {
        return AgentStreamSessionSupport.hasAgentEvents(session);
    }

    public static boolean shouldStreamModel(AgentSessionApi session) {
        return AgentStreamSessionSupport.shouldStreamModel(session);
    }

    public static void write(AgentSessionApi session, AgentStreamEvent event) {
        AgentStreamSessionSupport.writeAgentStreamEvent(session, event);
    }

    public static void writeToolResultTextDelta(
            AgentSessionApi session,
            String replyId,
            Map<String, Object> payload) {
        write(session, new AgentStreamEvent(AgentStreamEventType.TOOL_RESULT_TEXT_DELTA, replyId, payload));
    }

    /**
     * @return reply id from the bound stream emitter in {@code ctx.extra}, or null
     */
    public static String replyIdFrom(AgentCallbackContext ctx) {
        AgentStreamEventEmitter emitter = emitterFrom(ctx);
        return emitter != null ? emitter.replyId() : null;
    }

    public static AgentStreamEventEmitter emitterFrom(AgentCallbackContext ctx) {
        if (ctx == null || ctx.getExtra() == null) {
            return null;
        }
        Object emitter = ctx.getExtra().get(EMITTER_CONTEXT_KEY);
        return emitter instanceof AgentStreamEventEmitter eventEmitter ? eventEmitter : null;
    }

    public static boolean isAgentStreamEvent(Object raw) {
        return raw instanceof AgentStreamEvent;
    }

    public static AgentStreamEvent asEvent(Object raw) {
        return raw instanceof AgentStreamEvent event ? event : null;
    }

    public static boolean isAgentResult(AgentStreamEvent event) {
        return event != null && event.getType() == AgentStreamEventType.AGENT_RESULT;
    }
}
