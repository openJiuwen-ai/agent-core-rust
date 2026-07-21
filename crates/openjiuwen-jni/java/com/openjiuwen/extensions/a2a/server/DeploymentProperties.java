/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.extensions.a2a.server;

import com.openjiuwen.extensions.a2a.common.A2aUrlUtils;

/**
 * Deployment properties for exposing the A2A HTTP endpoint.
 */
public record DeploymentProperties(String host, int port, String contextPath) {

    private static final String DEFAULT_HOST = "localhost";

    public String resolveBaseUrl() {
        String normalizedHost = normalizeExportHost(host);
        String normalizedPath = normalizePath(contextPath);
        return "http://" + normalizedHost + ":" + port + normalizedPath;
    }

    public String resolveJsonRpcUrl() {
        return A2aUrlUtils.appendJsonRpcPath(resolveBaseUrl());
    }

    public String resolveTransportPath() {
        String normalizedPath = normalizePath(contextPath);
        if (normalizedPath.isEmpty()) {
            return A2aServerConstants.JSON_RPC_PATH;
        }
        return normalizedPath + A2aServerConstants.JSON_RPC_PATH;
    }

    public String resolveTransportHost() {
        return normalizeExportHost(host);
    }

    /**
     * Normalizes the export host for any URL that gets serialized into the agent
     * card or handed to an A2A client. A wildcard bind address ({@code 0.0.0.0} /
     * {@code ::} / {@code *}) is fine for listening but never reachable as a client
     * target, so map it to {@link #DEFAULT_HOST} (mirrors
     * {@code A2aServerWarmupRunner.resolveLocalBaseUrl}).
     */
    private static String normalizeExportHost(String host) {
        if (host == null || host.isBlank()) {
            return DEFAULT_HOST;
        }
        String trimmed = host.trim();
        if ("0.0.0.0".equalsIgnoreCase(trimmed) || "::".equalsIgnoreCase(trimmed) || "*".equals(trimmed)) {
            return DEFAULT_HOST;
        }
        return trimmed;
    }

    private static String normalizePath(String path) {
        if (path == null || path.isBlank() || "/".equals(path)) {
            return "";
        }
        return path.startsWith("/") ? path : "/" + path;
    }

    public static Builder builder() {
        return new Builder();
    }

    public static final class Builder {
        private String host;
        private Integer port;
        private String contextPath;

        public Builder host(String host) {
            this.host = host;
            return this;
        }

        public Builder port(Integer port) {
            this.port = port;
            return this;
        }

        public Builder contextPath(String contextPath) {
            this.contextPath = contextPath;
            return this;
        }

        public DeploymentProperties build() {
            if (port == null) {
                throw new IllegalArgumentException("port must be configured");
            }
            return new DeploymentProperties(host, port, contextPath);
        }
    }
}
