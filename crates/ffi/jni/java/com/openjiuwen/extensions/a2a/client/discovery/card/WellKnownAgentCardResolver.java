/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.extensions.a2a.client.discovery.card;

import org.a2aproject.sdk.spec.AgentCard;

import java.util.Map;

/**
 * 通过标准 A2A 发现端点解析 Agent Card。
 *
 * <p>该类型是 Java API 门面；网络访问和文档转换由包内发现组件完成。
 */
public final class WellKnownAgentCardResolver implements AgentCardResolver {

    private final WellKnownAgentCardDiscovery discovery;

    private WellKnownAgentCardResolver(WellKnownAgentCardDiscovery discovery) {
        this.discovery = discovery;
    }

    /**
     * 创建 Agent Card Resolver Builder。
     *
     * @return 使用默认发现路径的新 Builder
     */
    public static Builder builder() {
        return new Builder();
    }

    @Override
    public AgentCard getAgentCard(String agentName) {
        return discovery.resolve();
    }

    public static final class Builder {

        private String baseUrl;
        private String cardPath;
        private Map<String, String> authHeaders;

        /** 设置 Agent 服务根地址。 */
        public Builder baseUrl(String baseUrl) {
            this.baseUrl = baseUrl;
            return this;
        }

        /** 设置相对于根地址的 Agent Card 路径。 */
        public Builder relativeCardPath(String relativeCardPath) {
            this.cardPath = relativeCardPath;
            return this;
        }

        /** 设置发现请求使用的认证头。 */
        public Builder authHeaders(Map<String, String> authHeaders) {
            this.authHeaders = authHeaders;
            return this;
        }

        /**
         * 构造 Resolver。
         *
         * @return 绑定当前发现配置的 Resolver
         * @throws IllegalArgumentException 根地址为空时抛出
         */
        public WellKnownAgentCardResolver build() {
            if (baseUrl == null || baseUrl.isBlank()) {
                throw new IllegalArgumentException("baseUrl is required");
            }
            return new WellKnownAgentCardResolver(
                    WellKnownAgentCardDiscovery.forEndpoint(baseUrl, cardPath, authHeaders));
        }
    }
}
