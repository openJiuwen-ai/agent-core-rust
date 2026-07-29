/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.foundation.tool.mcp.task;

import com.fasterxml.jackson.core.type.TypeReference;
import com.fasterxml.jackson.databind.ObjectMapper;
import io.modelcontextprotocol.client.McpSyncClient;
import io.modelcontextprotocol.json.TypeRef;
import io.modelcontextprotocol.spec.McpSchema;
import reactor.core.publisher.Mono;

import java.lang.reflect.InvocationTargetException;
import java.lang.reflect.Method;
import java.time.Duration;
import java.util.LinkedHashMap;
import java.util.Map;
import java.util.function.Function;

/**
 * Sends custom MCP JSON-RPC requests through an initialized {@link McpSyncClient}.
 */
final class McpSdkRpcSupport {

    private static final ObjectMapper OBJECT_MAPPER = new ObjectMapper();

    static final TypeRef<Map<String, Object>> MAP_TYPE_REF = new TypeRef<>() {
    };

    private McpSdkRpcSupport() {
    }

    static Map<String, Object> sendRequest(McpSyncClient syncClient, String method, Object params) {
        Object result = invokeWithInitialization(syncClient, method, params, MAP_TYPE_REF);
        if (result == null) {
            return Map.of();
        }
        return OBJECT_MAPPER.convertValue(result, new TypeReference<>() {
        });
    }

    static McpSchema.CallToolResult sendToolResultRequest(McpSyncClient syncClient, String method, Object params) {
        Object result = invokeWithInitialization(syncClient, method, params,
                new TypeRef<McpSchema.CallToolResult>() {
                });
        if (result instanceof McpSchema.CallToolResult toolResult) {
            return toolResult;
        }
        if (result instanceof Map<?, ?> map) {
            return OBJECT_MAPPER.convertValue(map, McpSchema.CallToolResult.class);
        }
        throw new IllegalStateException("Unexpected tasks/result payload type: "
                + (result == null ? "null" : result.getClass().getName()));
    }

    private static <T> T invokeWithInitialization(
            McpSyncClient syncClient,
            String method,
            Object params,
            TypeRef<T> typeRef) {
        try {
            Object asyncClient = readField(syncClient, "delegate");
            Object initializer = readField(asyncClient, "initializer");
            Method withInitialization = initializer.getClass().getMethod(
                    "withInitialization",
                    String.class,
                    Function.class);
            withInitialization.setAccessible(true);

            Function<Object, Mono<T>> handler = initialization -> {
                try {
                    Method mcpSessionMethod = initialization.getClass().getMethod("mcpSession");
                    mcpSessionMethod.setAccessible(true);
                    Object session = mcpSessionMethod.invoke(initialization);
                    Method sendRequest = session.getClass().getMethod(
                            "sendRequest",
                            String.class,
                            Object.class,
                            TypeRef.class);
                    sendRequest.setAccessible(true);
                    @SuppressWarnings("unchecked")
                    Mono<T> mono = (Mono<T>) sendRequest.invoke(session, method, params, typeRef);
                    return mono;
                } catch (ReflectiveOperationException error) {
                    return Mono.error(error);
                }
            };

            @SuppressWarnings("unchecked")
            Mono<T> mono = (Mono<T>) withInitialization.invoke(initializer, method, handler);
            T blocked = mono.block();
            if (blocked == null) {
                throw new IllegalStateException("MCP request returned null result for method=" + method);
            }
            return blocked;
        } catch (RuntimeException error) {
            throw error;
        } catch (InvocationTargetException error) {
            Throwable cause = unwrapCause(error);
            if (cause instanceof RuntimeException runtime) {
                throw runtime;
            }
            throw new IllegalStateException("Failed to send MCP request method=" + method, cause);
        } catch (ReflectiveOperationException error) {
            throw new IllegalStateException("Failed to send MCP request method=" + method, error);
        }
    }

    private static Throwable unwrapCause(Throwable error) {
        Throwable current = error;
        while (current instanceof InvocationTargetException invocationTarget && invocationTarget.getCause() != null) {
            current = invocationTarget.getCause();
        }
        return current;
    }

    private static Object readField(Object target, String fieldName) throws ReflectiveOperationException {
        var field = target.getClass().getDeclaredField(fieldName);
        field.setAccessible(true);
        return field.get(target);
    }

    static Map<String, Object> toPlainMap(Object value) {
        if (value == null) {
            return Map.of();
        }
        if (value instanceof Map<?, ?> map) {
            Map<String, Object> converted = new LinkedHashMap<>();
            for (Map.Entry<?, ?> entry : map.entrySet()) {
                converted.put(String.valueOf(entry.getKey()), entry.getValue());
            }
            return converted;
        }
        return OBJECT_MAPPER.convertValue(value, new TypeReference<>() {
        });
    }
}
