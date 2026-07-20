/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.extensions.a2a.server;

import org.a2aproject.sdk.server.agentexecution.AgentExecutor;
import org.a2aproject.sdk.server.events.InMemoryQueueManager;
import org.a2aproject.sdk.server.events.MainEventBus;
import org.a2aproject.sdk.server.events.MainEventBusProcessor;
import org.a2aproject.sdk.server.events.QueueManager;
import org.a2aproject.sdk.server.requesthandlers.DefaultRequestHandler;
import org.a2aproject.sdk.server.requesthandlers.RequestHandler;
import org.a2aproject.sdk.server.tasks.BasePushNotificationSender;
import org.a2aproject.sdk.server.tasks.InMemoryPushNotificationConfigStore;
import org.a2aproject.sdk.server.tasks.InMemoryTaskStore;
import org.a2aproject.sdk.server.tasks.PushNotificationConfigStore;
import org.a2aproject.sdk.server.tasks.PushNotificationSender;
import org.a2aproject.sdk.server.tasks.TaskStateProvider;
import org.a2aproject.sdk.server.tasks.TaskStore;
import org.a2aproject.sdk.spec.Task;

import java.lang.reflect.Field;
import java.util.concurrent.Executor;
import java.util.concurrent.Executors;

/**
 * Bootstraps SDK {@link DefaultRequestHandler} and {@link MainEventBusProcessor} for Spring/non-CDI use.
 */
public final class OpenJiuwenA2aRequestHandler {

    private final DefaultRequestHandler requestHandler;
    private final MainEventBusProcessor mainEventBusProcessor;

    private OpenJiuwenA2aRequestHandler(
            DefaultRequestHandler requestHandler, MainEventBusProcessor mainEventBusProcessor) {
        this.requestHandler = requestHandler;
        this.mainEventBusProcessor = mainEventBusProcessor;
    }

    public RequestHandler getRequestHandler() {
        return requestHandler;
    }

    public void shutdown() {
        MainEventBusProcessorSupport.stop(mainEventBusProcessor);
    }

    public static Builder builder() {
        return new Builder();
    }

    public static final class Builder {
        private AgentExecutor agentExecutor;
        private TaskStore taskStore;
        private QueueManager queueManager;
        private PushNotificationConfigStore pushConfigStore;
        private PushNotificationSender pushSender;
        private Executor executor = Executors.newCachedThreadPool();

        public Builder agentExecutor(AgentExecutor agentExecutor) {
            this.agentExecutor = agentExecutor;
            return this;
        }

        public Builder taskStore(TaskStore taskStore) {
            this.taskStore = taskStore;
            return this;
        }

        public Builder queueManager(QueueManager queueManager) {
            this.queueManager = queueManager;
            return this;
        }

        public Builder pushConfigStore(PushNotificationConfigStore pushConfigStore) {
            this.pushConfigStore = pushConfigStore;
            return this;
        }

        public Builder pushSender(PushNotificationSender pushSender) {
            this.pushSender = pushSender;
            return this;
        }

        public Builder executor(Executor executor) {
            this.executor = executor;
            return this;
        }

        public OpenJiuwenA2aRequestHandler build() {
            if (agentExecutor == null) {
                throw new IllegalArgumentException("AgentExecutor is required");
            }
            if (taskStore == null) {
                taskStore = new InMemoryTaskStore();
            }
            MainEventBus mainEventBus = new MainEventBus();
            if (queueManager == null) {
                TaskStateProvider taskStateProvider = taskStore instanceof TaskStateProvider provider
                        ? provider
                        : new TaskStoreTaskStateProvider(taskStore);
                queueManager = new InMemoryQueueManager(taskStateProvider, mainEventBus);
            }
            if (pushConfigStore == null) {
                pushConfigStore = new InMemoryPushNotificationConfigStore();
            }
            if (pushSender == null) {
                pushSender = new BasePushNotificationSender(pushConfigStore);
            }
            MainEventBusProcessor mainEventBusProcessor =
                    new MainEventBusProcessor(mainEventBus, taskStore, pushSender, queueManager);
            MainEventBusProcessorSupport.start(mainEventBusProcessor);
            DefaultRequestHandler requestHandler = DefaultRequestHandler.create(
                    agentExecutor,
                    taskStore,
                    queueManager,
                    pushConfigStore,
                    mainEventBusProcessor,
                    executor,
                    executor);
            configureTimeouts(requestHandler);
            return new OpenJiuwenA2aRequestHandler(requestHandler, mainEventBusProcessor);
        }

        private static void configureTimeouts(DefaultRequestHandler requestHandler) {
            try {
                setField(requestHandler, "agentCompletionTimeoutSeconds", 60);
                setField(requestHandler, "consumptionCompletionTimeoutSeconds", 10);
            } catch (Exception ignored) {
                // Keep defaults when SDK internals change.
            }
        }

        private static void setField(DefaultRequestHandler requestHandler, String fieldName, int value)
                throws Exception {
            Field field = DefaultRequestHandler.class.getDeclaredField(fieldName);
            field.setAccessible(true);
            field.set(requestHandler, value);
        }
    }

    private record TaskStoreTaskStateProvider(TaskStore taskStore) implements TaskStateProvider {
        @Override
        public boolean isTaskActive(String taskId) {
            Task task = taskStore.get(taskId);
            return task != null
                    && task.status() != null
                    && task.status().state() != null
                    && !task.status().state().isFinal();
        }

        @Override
        public boolean isTaskFinalized(String taskId) {
            Task task = taskStore.get(taskId);
            return task != null
                    && task.status() != null
                    && task.status().state() != null
                    && task.status().state().isFinal();
        }
    }
}
