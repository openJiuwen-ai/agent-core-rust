/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.extensions.a2a.common;

import com.openjiuwen.jni.JniA2aClient;

import java.util.Map;

/**
 * A2A transformer — converts between openjiuwen and A2A formats.
 *
 * <p><b>Sink status (Chunk H-2, 2026-08-02):</b> thin shell — every public
 * method now delegates to Rust {@code openjiuwen_core::extension::a2a::
 * transformer} via {@link JniA2aClient} native methods:
 * <ul>
 *   <li>{@link #toA2aRequest} → {@code build_send_message_request_map}
 *     (native {@code nativeBuildSendMessageRequest})</li>
 *   <li>{@link #fromA2aMessage} → {@code from_a2a_message}
 *     (native {@code nativeFromA2aMessage})</li>
 *   <li>{@link #fromA2aResponse} → {@code from_a2a_response}
 *     (native {@code nativeFromA2aResponse}, Chunk H)</li>
 *   <li>{@link #hasTextParts} / {@link #extractTextFromParts} → Rust helpers
 *     behind native {@code nativeExtractTextFromParts}</li>
 * </ul>
 * The Java side only serializes raw wire-maps to JSON; Rust returns the merged
 * wire-map form. All private build/normalize helpers ({@code buildAgentResult},
 * {@code messageToResult}, {@code taskToResult}, {@code normalizeArtifact},
 * {@code normalizeParts}, {@code extractState}, {@code toOjwStatus},
 * {@code collectMessageMetadata}, {@code isReservedInputKey}) have been removed
 * — their logic now lives in Rust. Jiuwen-BBP retains its own full copy for
 * the SDK-based variant.
 */
public final class A2ATransformer {

    private A2ATransformer() {
    }

    /** Convert openjiuwen inputs to A2A request format. */
    public static Map<String, Object> toA2aRequest(Object request) {
        @SuppressWarnings("unchecked")
        Map<String, Object> inputs = (Map<String, Object>) request;
        return JniA2aClient.buildSendMessageRequest(inputs);
    }

    /** Convert openjiuwen inputs to A2A request format. */
    public static Map<String, Object> toA2aRequest(Map<String, Object> inputs) {
        return JniA2aClient.buildSendMessageRequest(inputs);
    }

    /** Convert an inbound A2A message to openjiuwen agent inputs. */
    public static Map<String, Object> fromA2aMessage(Map<String, Object> a2aMessage) {
        return JniA2aClient.fromA2aMessage(a2aMessage);
    }

    /** Convert A2A response to openjiuwen result format. */
    public static Map<String, Object> fromA2aResponse(Object response) {
        return JniA2aClient.fromA2aResponse(response);
    }

    /** Convert A2A response to openjiuwen result format. */
    public static Map<String, Object> fromA2aResponse(Map<String, Object> response) {
        return JniA2aClient.fromA2aResponse(response);
    }

    public static boolean hasTextParts(Object rawParts) {
        return JniA2aClient.hasTextParts(rawParts);
    }

    public static String extractTextFromParts(Object rawParts) {
        return JniA2aClient.extractTextFromParts(rawParts);
    }
}
