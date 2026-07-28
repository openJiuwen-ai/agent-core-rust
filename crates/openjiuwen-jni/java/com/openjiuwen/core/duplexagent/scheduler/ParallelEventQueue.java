/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent.scheduler;

import com.openjiuwen.core.common.exception.ErrorHelper;
import com.openjiuwen.core.common.exception.StatusCode;
import com.openjiuwen.core.common.logging.Loggers;
import com.openjiuwen.core.controller.ControllerConfig;
import com.openjiuwen.core.controller.schema.Event;
import com.openjiuwen.core.controller.schema.EventType;
import com.openjiuwen.core.session.AgentSessionApi;

import java.util.Map;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.atomic.AtomicBoolean;
import java.util.concurrent.atomic.AtomicInteger;
import java.util.function.Consumer;
import com.openjiuwen.core.controller.modules.EventQueue;
import com.openjiuwen.core.controller.modules.EventHandler;
import com.openjiuwen.core.controller.modules.EventHandlerInput;

/**
 * Parallel-safe {@link EventQueue} with per-topic subscription ref counting so
 * multiple concurrent streams on the same session share handlers without tearing
 * down topics until the last stream unsubscribes.
 */
public class ParallelEventQueue extends EventQueue {

    private ControllerConfig config;
    private EventHandler eventHandler;

    private final Map<String, TopicRegistration> subscriptions = new ConcurrentHashMap<>();
    private final AtomicBoolean running = new AtomicBoolean(false);

    public ParallelEventQueue(ControllerConfig config) {
        super(config);
        this.config = config;
    }

    @Override
    public ControllerConfig getConfig() {
        return config;
    }

    @Override
    public void setConfig(ControllerConfig config) {
        this.config = config;
        super.setConfig(config);
    }

    @Override
    public void setEventHandler(EventHandler eventHandler) {
        this.eventHandler = eventHandler;
        super.setEventHandler(eventHandler);
    }

    @Override
    public void start() {
        running.set(true);
    }

    @Override
    public void stop() {
        running.set(false);
        for (TopicRegistration registration : subscriptions.values()) {
            registration.subscription.stop();
        }
        subscriptions.clear();
    }

    @Override
    public void subscribe(String agentId, String sessionId) {
        try {
            subscribeEvent(topicKey(agentId, sessionId, EventType.INPUT),
                    input -> eventHandler.handleInput(input));
            subscribeEvent(topicKey(agentId, sessionId, EventType.TASK_INTERACTION),
                    input -> eventHandler.handleTaskInteraction(input));
            subscribeEvent(topicKey(agentId, sessionId, EventType.TASK_COMPLETION),
                    input -> eventHandler.handleTaskCompletion(input));
            subscribeEvent(topicKey(agentId, sessionId, EventType.TASK_FAILED),
                    input -> eventHandler.handleTaskFailed(input));
        } catch (Exception e) {
            Loggers.CONTROLLER.error("Event queue subscription failed: {}", e.getMessage());
            throw ErrorHelper.buildError(StatusCode.AGENT_CONTROLLER_EVENT_QUEUE_ERROR,
                    "error_msg", e.getMessage());
        }
    }

    /**
     * Ensures topics exist after a chat stream has unsubscribed (late async MCP notify).
     */
    public void ensureSubscribed(String agentId, String sessionId) {
        String inputTopic = topicKey(agentId, sessionId, EventType.INPUT);
        if (subscriptions.containsKey(inputTopic)) {
            return;
        }
        subscribe(agentId, sessionId);
    }

    @Override
    public void unsubscribe(String agentId, String sessionId) {
        unsubscribeEvent(topicKey(agentId, sessionId, EventType.INPUT));
        unsubscribeEvent(topicKey(agentId, sessionId, EventType.TASK_INTERACTION));
        unsubscribeEvent(topicKey(agentId, sessionId, EventType.TASK_COMPLETION));
        unsubscribeEvent(topicKey(agentId, sessionId, EventType.TASK_FAILED));
    }

    @Override
    public void publishEvent(String agentId, AgentSessionApi session, Event event) {
        String sessionId = session.getSessionId();
        String topic = topicKey(agentId, sessionId, event.getEventType());

        TopicRegistration registration = subscriptions.get(topic);
        if (registration == null) {
            Loggers.CONTROLLER.warning("No subscription for topic {}, event dropped", topic);
            return;
        }

        EventHandlerInput handlerInput = new EventHandlerInput(event, session);
        try {
            registration.subscription.dispatch(handlerInput);
        } catch (RuntimeException e) {
            throw e;
        } catch (Exception e) {
            Loggers.CONTROLLER.error("Event handler failed for {}: {}", event.getEventType(), e.getMessage());
            throw ErrorHelper.buildError(StatusCode.AGENT_CONTROLLER_EVENT_HANDLER_ERROR,
                    "error_msg", e.getMessage());
        }
    }

    @Override
    public void unsubscribeAll() {
        stop();
    }

    int getTopicRefCount(String topic) {
        TopicRegistration registration = subscriptions.get(topic);
        return registration != null ? registration.refs.get() : 0;
    }

    private void subscribeEvent(String topic, Consumer<EventHandlerInput> handler) {
        subscriptions.compute(topic, (key, existing) -> {
            if (existing != null) {
                existing.refs.incrementAndGet();
                return existing;
            }
            TopicSubscription subscription = new TopicSubscription(topic, handler);
            return new TopicRegistration(subscription);
        });
    }

    private void unsubscribeEvent(String topic) {
        subscriptions.computeIfPresent(topic, (key, registration) -> {
            if (registration.refs.decrementAndGet() > 0) {
                return registration;
            }
            registration.subscription.stop();
            return null;
        });
    }

    /**
     * Same topic format as {@code EventQueue.buildTopic} (package-private in src).
     * Named differently so we do not collide with src visibility.
     */
    static String topicKey(String agentId, String sessionId, EventType eventType) {
        return agentId + "_" + sessionId + "_" + eventType.getValue();
    }

    private static final class TopicRegistration {
        private final TopicSubscription subscription;
        private final AtomicInteger refs = new AtomicInteger(1);

        private TopicRegistration(TopicSubscription subscription) {
            this.subscription = subscription;
        }
    }

    private static class TopicSubscription {
        private final Consumer<EventHandlerInput> handler;
        private volatile boolean active = true;

        TopicSubscription(String topic, Consumer<EventHandlerInput> handler) {
            this.handler = handler;
        }

        void dispatch(EventHandlerInput input) {
            if (!active) {
                return;
            }
            handler.accept(input);
        }

        void stop() {
            active = false;
        }
    }
}

