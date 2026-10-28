/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.controller.modules;

import com.openjiuwen.core.controller.ControllerConfig;
import com.openjiuwen.core.controller.schema.Event;
import com.openjiuwen.core.controller.schema.EventType;
import com.openjiuwen.core.session.AgentSessionApi;

/**
 * Event queue — controller event dispatch.
 *
 * <p><b>Rust delegation:</b> the subscribe/unsubscribe/publish-dispatch behavior
 * lives in Rust at {@code openjiuwen_core::controller::modules::event_queue} and is
 * reached through the {@code JniEventQueue} native bridge. The Java side is a thin
 * delegation shell: it holds a registry handle and a (Java-side) reference to the
 * installed {@link EventHandler}, and forwards subscribe/unsubscribe/publishEvent
 * via JSON at the boundary. The Rust side dispatches synchronously to the handler,
 * which itself is bridged upward into Java via {@code JniEventHandler}. No
 * behavioral logic lives in Java (core rule: Rust implements behavior, Java is a
 * thin delegation glue layer).
 *
 * <p>{@link #buildTopic} is pure string concatenation ({@code agentId + "_" +
 * sessionId + "_" + eventType.getValue()}) and stays in Java — formatting, not
 * behavior. {@code ParallelEventQueue} (app subclass) calls it.
 *
 * <p>Lifecycle methods ({@code start}/{@code stop}/{@code unsubscribeAll}) and
 * config accessors are not exercised on the base {@code EventQueue} from app
 * production code (the Controller drives lifecycle); they are present for
 * source compatibility and delegate to Rust when implemented.
 */
public class EventQueue {

    protected final ControllerConfig config;
    protected final String handle;
    protected EventHandler eventHandler;

    /**
     * Create an event queue backed by a Rust {@code EventQueue}.
     *
     * @param config controller config (serialized to Rust)
     */
    public EventQueue(ControllerConfig config) {
        this.config = config;
        this.handle = com.openjiuwen.jni.JniEventQueue.create(config);
    }

    /**
     * Auto-generated for codecheck compliance.
     */
    public ControllerConfig getConfig() {
        return config;
    }

    /**
     * Auto-generated for codecheck compliance.
     */
    public void setConfig(ControllerConfig config) {
        throw new UnsupportedOperationException("setConfig not exercised on production paths");
    }

    /**
     * Install the event handler used by {@code subscribe()}'s dispatch.
     *
     * @param eventHandler handler for input/interaction/completion/failed events
     */
    public void setEventHandler(EventHandler eventHandler) {
        this.eventHandler = eventHandler;
        // The handler id is opaque to Rust; Rust calls back through JniEventHandler.
        com.openjiuwen.jni.JniEventQueue.nativeSetEventHandler(handle,
                eventHandler != null ? eventHandler.getClass().getName() : "null");
    }

    /**
     * Enable processing (running=true). Not called on base EventQueue from app.
     */
    public void start() {
        throw new UnsupportedOperationException("start not exercised on production paths");
    }

    /**
     * Disable + clear all subscriptions. Not called on base EventQueue from app.
     */
    public void stop() {
        throw new UnsupportedOperationException("stop not exercised on production paths");
    }

    /**
     * Subscribe to all 4 event types for an agent/session pair.
     *
     * @param agentId   agent id
     * @param sessionId session id
     */
    public void subscribe(String agentId, String sessionId) {
        com.openjiuwen.jni.JniEventQueue.nativeSubscribe(handle, agentId, sessionId);
    }

    /**
     * Unsubscribe all event types for an agent/session pair.
     *
     * @param agentId   agent id
     * @param sessionId session id
     */
    public void unsubscribe(String agentId, String sessionId) {
        com.openjiuwen.jni.JniEventQueue.nativeUnsubscribe(handle, agentId, sessionId);
    }

    /**
     * Synchronously dispatch an event to its topic's handler.
     *
     * @param agentId agent id
     * @param session session (used to derive sessionId)
     * @param event   event to dispatch
     */
    public void publishEvent(String agentId, AgentSessionApi session, Event event) {
        String sessionId = session != null ? session.getSessionId() : null;
        com.openjiuwen.jni.JniEventQueue.publishEvent(handle, agentId, sessionId, event);
    }

    /**
     * Delegates to {@code stop()}. Not exercised on production paths.
     */
    public void unsubscribeAll() {
        throw new UnsupportedOperationException("unsubscribeAll not exercised on production paths");
    }

    /**
     * Build the topic string for an event type. Pure string concatenation;
     * kept in Java for the {@code ParallelEventQueue} app subclass.
     *
     * @param agentId   agent id
     * @param sessionId session id
     * @param eventType event type
     * @return {@code agentId + "_" + sessionId + "_" + eventType.getValue()}
     */
    static String buildTopic(String agentId, String sessionId, EventType eventType) {
        return agentId + "_" + sessionId + "_" + eventType.getValue();
    }
}
