/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.extensions.a2a.client;

import com.openjiuwen.jni.JniA2aClient;

import java.util.Map;

/**
 * Converts between openJiuwen map-based A2A payloads and {@code a2a-java-sdk}
 * 1.0 spec types.
 *
 * <p><b>Sink status (Chunk H-2, 2026-08-02):</b> thin shell — the live helpers
 * ({@link #hasResolvableUrl}, {@link #normalizeJsonRpcUrl},
 * {@link #resolveServiceBaseUrl}, {@link #fromAgentCard}) now delegate to Rust
 * via {@link JniA2aClient} (native {@code nativeResolveServiceBaseUrl} /
 * {@code nativeNormalizeJsonRpcUrl} / {@code nativeFromAgentCard}). The
 * SDK-typed builders ({@code toAgentCard} / {@code toMessage}, returning SDK
 * {@code AgentCard} / {@code Message} records) were dead in the agent-core-rust
 * tree (no internal callers; the live {@link A2ARemoteClient} uses the Rust
 * client path) and have been removed — the SDK record hydration for the Rust
 * transport happens in {@code A2aResponseAssembler}. Jiuwen-BBP retains its own
 * full copy for the SDK-based {@code A2ARemoteClient} variant.
 */
public final class A2aClientSpecMapper {

    private A2aClientSpecMapper() {
    }

    /**
     * Does the card carry a resolvable JSON-RPC endpoint?
     */
    public static boolean hasResolvableUrl(Map<String, Object> card) {
        if (card == null || card.isEmpty()) {
            return false;
        }
        return JniA2aClient.resolveServiceBaseUrl(toJson(card)) != null;
    }

    /**
     * Service base URL (scheme + host + port) derived from the resolved
     * JSON-RPC endpoint in the card.
     */
    public static String resolveServiceBaseUrl(Map<String, Object> card) {
        return JniA2aClient.resolveServiceBaseUrl(toJson(card));
    }

    /**
     * Normalize a raw JSON-RPC endpoint URL.
     */
    public static String normalizeJsonRpcUrl(String url) {
        return JniA2aClient.normalizeJsonRpcUrl(url);
    }

    /**
     * Convert a parsed agent card into the openjiuwen wire-map form.
     */
    public static Map<String, Object> fromAgentCard(
            org.a2aproject.sdk.spec.AgentCard card) {
        if (card == null) {
            return Map.of();
        }
        return JniA2aClient.fromAgentCard(toJson(card));
    }

    private static String toJson(Object value) {
        try {
            return new com.fasterxml.jackson.databind.ObjectMapper().writeValueAsString(value);
        } catch (com.fasterxml.jackson.core.JsonProcessingException e) {
            throw new IllegalStateException("Failed to serialize A2A payload: " + e.getMessage(), e);
        }
    }
}
