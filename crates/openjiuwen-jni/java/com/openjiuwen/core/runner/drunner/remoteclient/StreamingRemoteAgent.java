/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.runner.drunner.remoteclient;

import com.openjiuwen.extensions.a2a.client.A2ARemoteClient;
import com.openjiuwen.extensions.a2a.client.JiuwenA2aRemoteClientFactory;
import com.openjiuwen.core.common.exception.BaseError;
import com.openjiuwen.core.common.exception.ErrorHelper;
import com.openjiuwen.core.common.exception.StatusCode;
import com.openjiuwen.core.runner.drunner.DistributedRunner;
import com.openjiuwen.core.singleagent.schema.AgentCard;

import java.util.Iterator;
import java.util.LinkedHashMap;
import java.util.Map;
import java.util.NoSuchElementException;
import java.util.concurrent.CancellationException;
import java.util.concurrent.TimeoutException;
import java.util.function.Consumer;

/**
 * SDK-backed A2A remote agent with streaming and task cancellation.
 *
 * <p>Use this instead of {@link RemoteAgent} when A2A streaming or {@code input_required} resume
 * is required.</p>
 */
public final class StreamingRemoteAgent implements A2aCapableRemoteAgent {

    private final String agentId;
    private final RemoteClient client;
    private final boolean streamingEnabled;

    public StreamingRemoteAgent(String agentId, String version, String description, String topic,
                                ProtocolEnum protocol, Map<String, Object> config) {
        this.agentId = agentId;
        Map<String, Object> rawConfig = config != null ? new LinkedHashMap<>(config) : new LinkedHashMap<>();
        Map<String, Object> kwargs = rawConfig.get("kwargs") instanceof Map<?, ?> nestedKwargs
                ? stringifyKeys(nestedKwargs)
                : rawConfig;
        String url = rawConfig.get("url") != null ? String.valueOf(rawConfig.get("url")) : null;
        RemoteClientConfig clientConfig = RemoteClientConfig.builder()
                .id(agentId)
                .version(version != null ? version : "")
                .description(description)
                .topic(topic != null ? topic : DistributedRunner.agentTopic(agentId, version != null ? version : ""))
                .protocol(protocol != null ? protocol : ProtocolEnum.A2A)
                .url(url)
                .kwargs(kwargs)
                .build();
        Object card = kwargs.get("card");
        this.client = JiuwenA2aRemoteClientFactory.createA2a(
                clientConfig,
                card instanceof AgentCard agentCard
                        ? agentCard
                        : AgentCard.builder().id(agentId).name(agentId).description(description).build());
        Object streaming = kwargs.get("streaming");
        this.streamingEnabled = streaming == null || Boolean.parseBoolean(String.valueOf(streaming));
    }

    @Override
    public String getAgentId() {
        return agentId;
    }

    @Override
    public boolean isStreamingEnabled() {
        return streamingEnabled;
    }

    @Override
    public Object invoke(Map<String, Object> inputs, Double timeoutSeconds) throws Exception {
        try {
            client.start();
            return client.invoke(inputs, timeoutSeconds);
        } catch (BaseError e) {
            throw e;
        } catch (TimeoutException e) {
            throw timeoutError(timeoutSeconds, e);
        } catch (CancellationException e) {
            throw cancelledError(e);
        }
    }

    @Override
    public Map<String, Object> invokeStreaming(
            Map<String, Object> inputs, Consumer<Map<String, Object>> onEvent) throws Exception {
        try {
            client.start();
            if (client instanceof A2ARemoteClient a2aClient) {
                return a2aClient.invokeStreaming(inputs, onEvent);
            }
            Object result = client.invoke(inputs, null);
            if (onEvent != null && result instanceof Map<?, ?> map) {
                onEvent.accept(stringifyKeys(map));
            }
            return result instanceof Map<?, ?> map ? stringifyKeys(map) : Map.of("output", String.valueOf(result));
        } catch (BaseError e) {
            throw e;
        } catch (RuntimeException e) {
            throw translateRuntime(e, null);
        }
    }

    @Override
    public boolean cancelRemoteTask(String taskId) {
        try {
            client.start();
            if (client instanceof A2ARemoteClient a2aClient) {
                return a2aClient.cancelTask(taskId);
            }
            return false;
        } catch (RuntimeException e) {
            throw translateRuntime(e, null);
        }
    }

    public Iterator<Object> stream(Map<String, Object> inputs, Double timeoutSeconds) throws Exception {
        try {
            client.start();
            return wrapStream(client.stream(inputs, timeoutSeconds), timeoutSeconds);
        } catch (BaseError e) {
            throw e;
        } catch (TimeoutException e) {
            throw timeoutError(timeoutSeconds, e);
        } catch (CancellationException e) {
            throw cancelledError(e);
        }
    }

    @Override
    public void stop() {
        client.stop();
    }

    private Iterator<Object> wrapStream(Iterator<Object> delegate, Double timeoutSeconds) {
        return new Iterator<>() {
            @Override
            public boolean hasNext() {
                try {
                    return delegate.hasNext();
                } catch (RuntimeException e) {
                    throw translateRuntime(e, timeoutSeconds);
                }
            }

            @Override
            public Object next() {
                try {
                    return delegate.next();
                } catch (NoSuchElementException e) {
                    throw e;
                } catch (RuntimeException e) {
                    throw translateRuntime(e, timeoutSeconds);
                }
            }
        };
    }

    private RuntimeException translateRuntime(RuntimeException error, Double timeoutSeconds) {
        if (error instanceof BaseError baseError) {
            return baseError;
        }
        Throwable cause = error.getCause();
        if (cause instanceof BaseError baseError) {
            return baseError;
        }
        if (cause instanceof TimeoutException timeoutException) {
            return timeoutError(timeoutSeconds, timeoutException);
        }
        if (error instanceof CancellationException) {
            return cancelledError(error);
        }
        if (cause instanceof CancellationException cancellationException) {
            return cancelledError(cancellationException);
        }
        return error;
    }

    private BaseError timeoutError(Double timeoutSeconds, Throwable cause) {
        return ErrorHelper.buildError(
                StatusCode.REMOTE_AGENT_EXECUTION_TIMEOUT,
                null,
                null,
                cause,
                Map.of("agent_id", agentId, "timeout", String.valueOf(timeoutSeconds)));
    }

    private BaseError cancelledError(Throwable cause) {
        return ErrorHelper.buildError(
                StatusCode.REMOTE_AGENT_EXECUTION_ERROR,
                null,
                null,
                cause,
                Map.of("agent_id", agentId, "reason", "cancelled"));
    }

    private static Map<String, Object> stringifyKeys(Map<?, ?> map) {
        Map<String, Object> result = new LinkedHashMap<>();
        map.forEach((key, value) -> result.put(String.valueOf(key), value));
        return result;
    }
}
