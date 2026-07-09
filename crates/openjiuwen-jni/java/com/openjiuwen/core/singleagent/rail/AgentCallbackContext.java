/*
 * agent-core-rust — API compatible with agent-core-java (0.1.12)
 *
 * Minimal AgentCallbackContext. agent-core-java's version carries typed
 * Session/ModelContext fields and full lifecycle orchestration (fire/
 * lifecycle/steering/retry/force-finish). The slim rust jar only needs the
 * shape that jiuwen_sa_java reads inside its registerCallback lambdas:
 *   - getInputs()  → Object (instanceof ToolCallInputs)
 *   - getException() → Exception
 *
 * Heavy framework-typed fields (session, context) are kept as Object to
 * avoid pulling in core.session.* / core.context.* (not in the slim jar).
 * The fire()/lifecycle() methods are kept as no-ops: in the rust-backed
 * flow, rails are fired from the Rust react_loop_stream at the tool-call
 * boundaries, NOT from Java-side fire(). Java only consumes the context.
 */

package com.openjiuwen.core.singleagent.rail;

import lombok.Builder;
import lombok.Data;

import java.util.HashMap;
import java.util.Map;

/**
 * Unified context object passed to rail/callback hooks (slim).
 */
@Data
@Builder
public class AgentCallbackContext {
    private Object agent;
    private AgentCallbackEvent event;

    /** Current event input data. For tool events this is a ToolCallInputs. */
    @Builder.Default
    private EventInputs inputs = null;

    /** Opaque runtime config (framework type not in slim jar). */
    private Object config;

    /** Opaque Session reference (core.session.Session not in slim jar). */
    private Object session;

    /** Opaque ModelContext reference (core.context.ModelContext not in slim jar). */
    private Object context;

    @Builder.Default
    private Map<String, Object> extra = new HashMap<>();

    /** Exception set on error events (ON_TOOL_EXCEPTION etc.). */
    private Exception exception;

    @Builder.Default
    private int retryAttempt = 0;

    private RetryRequest retryRequest;
    private ForceFinishRequest forceFinishRequest;
    private java.util.Queue<String> steeringQueue;

    /**
     * Trigger all registered callbacks for an event.
     * <p>In the rust-backed flow, rails are fired from the Rust
     * react_loop_stream; this Java-side fire is a no-op stub.
     */
    public void fire(AgentCallbackEvent event) {
        this.event = event;
        if (agent instanceof AgentCallbackFirer firer) {
            firer.fireCallbackEvent(event, this);
        }
    }

    public void requestRetry(double delaySeconds) {
        this.retryRequest = RetryRequest.builder()
                .delaySeconds(delaySeconds < 0 ? 0.0 : delaySeconds)
                .build();
    }

    public RetryRequest consumeRetryRequest() {
        RetryRequest r = this.retryRequest;
        this.retryRequest = null;
        return r;
    }

    public void requestForceFinish(Map<String, Object> result) {
        this.forceFinishRequest = ForceFinishRequest.builder().result(result).build();
    }

    public ForceFinishRequest consumeForceFinish() {
        ForceFinishRequest r = this.forceFinishRequest;
        this.forceFinishRequest = null;
        return r;
    }

    public boolean hasForceFinishRequest() {
        return this.forceFinishRequest != null;
    }

    public void bindSteeringQueue(java.util.Queue<String> queue) {
        this.steeringQueue = queue;
    }

    public void pushSteering(String msg) {
        if (this.steeringQueue != null) {
            this.steeringQueue.offer(msg);
        }
    }

    public java.util.List<String> drainSteering() {
        if (this.steeringQueue == null) return java.util.List.of();
        java.util.List<String> out = new java.util.ArrayList<>();
        String m;
        while ((m = this.steeringQueue.poll()) != null) out.add(m);
        return out;
    }

    public boolean hasPendingSteering() {
        return this.steeringQueue != null && !this.steeringQueue.isEmpty();
    }

    /** Lifecycle wrapper. No-op fire in rust-backed flow. */
    public void lifecycle(AgentCallbackEvent before, AgentCallbackEvent after, Runnable body) {
        EventInputs saved = this.inputs;
        fire(before);
        try {
            body.run();
        } finally {
            this.inputs = saved;
            fire(after);
        }
    }
}
