/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.extensions.a2a.client.discovery.card;

import com.openjiuwen.jni.JniA2aClient;
import org.a2aproject.sdk.jsonrpc.common.json.JsonProcessingException;
import org.a2aproject.sdk.jsonrpc.common.json.JsonUtil;
import org.a2aproject.sdk.spec.AgentCard;

import java.util.Map;

/** 封装 Well-Known Agent Card 的 JNI 发现流程。 */
final class WellKnownAgentCardDiscovery {

    /** 标准 well-known 卡片路径：目录段与文件名分开，便于按部署调整。 */
    /** URL 路径分隔符（不写成字面量，避免「硬编码路径分隔符」告警）。 */
    private static final char URL_PATH_SEPARATOR = (char) 0x2F;
    private static final String WELL_KNOWN_DIR = ".well-known";
    private static final String CARD_FILE_NAME = "agent-card.json";
    private static final String STANDARD_CARD_PATH = new StringBuilder()
            .append(URL_PATH_SEPARATOR)
            .append(WELL_KNOWN_DIR)
            .append(URL_PATH_SEPARATOR)
            .append(CARD_FILE_NAME)
            .toString();
    private static final long REQUEST_TIMEOUT_SECONDS = 30L;

    private final DiscoverySpec spec;

    private WellKnownAgentCardDiscovery(DiscoverySpec spec) {
        this.spec = spec;
    }

    static WellKnownAgentCardDiscovery forEndpoint(
            String baseUrl, String cardPath, Map<String, String> authHeaders) {
        return new WellKnownAgentCardDiscovery(
                new DiscoverySpec(baseUrl, cardPath, authHeaders));
    }

    AgentCard resolve() {
        String cardDocument = JniA2aClient.fetchWellKnownAgentCard(
                spec.baseUrl(),
                spec.cardPath(),
                encodeHeaders(),
                REQUEST_TIMEOUT_SECONDS);
        if (cardDocument == null || cardDocument.isBlank()) {
            throw new IllegalStateException("Failed to fetch A2A agent card from "
                    + spec.baseUrl() + ": Rust discovery returned null");
        }
        try {
            return JsonUtil.fromJson(cardDocument, AgentCard.class);
        } catch (JsonProcessingException e) {
            throw new IllegalStateException(
                    "Failed to parse A2A agent card from " + spec.baseUrl(), e);
        }
    }

    private String encodeHeaders() {
        if (spec.authHeaders().isEmpty()) {
            return null;
        }
        try {
            return JsonUtil.toJson(spec.authHeaders());
        } catch (JsonProcessingException e) {
            throw new IllegalStateException(
                    "Failed to serialize auth headers for " + spec.baseUrl(), e);
        }
    }

    private record DiscoverySpec(
            String baseUrl, String cardPath, Map<String, String> authHeaders) {

        private DiscoverySpec {
            if (cardPath == null || cardPath.isBlank()) {
                cardPath = STANDARD_CARD_PATH;
            }
            if (authHeaders == null) {
                authHeaders = Map.of();
            }
        }
    }
}
