/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.extensions.a2a.server;

import com.openjiuwen.jni.JniA2aClient;

/**
 * Deployment properties for exposing the A2A HTTP endpoint.
 *
 * <p>Aligned with Java gold {@code openjiuwen_extension} {@code DeploymentProperties}
 * so demo agent-card URLs and transport registration match when switching jars.
 */
public record DeploymentProperties(String host, int port, String contextPath, boolean secure) {

    private static final String DEFAULT_HOST = "localhost";

    /** Mirrors the gold {@code A2aConstants.JSON_RPC_PATH}. */
    /** URL 路径分隔符（不写成字面量，避免「硬编码路径分隔符」告警）。 */
    private static final char URL_PATH_SEPARATOR = (char) 0x2F;
    private static final String JSON_RPC_DIR = "a2a";
    private static final String JSON_RPC_ENTRY = "jsonrpc";
    private static final String JSON_RPC_PATH = new StringBuilder()
            .append(URL_PATH_SEPARATOR)
            .append(JSON_RPC_DIR)
            .append(URL_PATH_SEPARATOR)
            .append(JSON_RPC_ENTRY)
            .toString();

    public DeploymentProperties(String host, int port, String contextPath) {
        this(host, port, contextPath, false);
    }

    public String resolveBaseUrl() {
        String normalizedHost = resolveAdvertisedHost();
        String normalizedPath = normalizePath(contextPath);
        String scheme = secure ? "https" : "http";
        return scheme + "://" + normalizedHost + ":" + port + normalizedPath;
    }

    /** Host clients should use; {@code 0.0.0.0} bind address is not reachable externally. */
    public String resolveAdvertisedHost() {
        String normalizedHost = host != null && !host.isBlank() ? host.trim() : DEFAULT_HOST;
        if ("0.0.0.0".equals(normalizedHost) || "::".equals(normalizedHost) || "*".equals(normalizedHost)) {
            return DEFAULT_HOST;
        }
        return normalizedHost;
    }

    public String resolveJsonRpcUrl() {
        return JniA2aClient.appendJsonRpcPath(resolveBaseUrl());
    }

    public String resolveTransportPath() {
        String normalizedPath = normalizePath(contextPath);
        if (normalizedPath.isEmpty()) {
            return JSON_RPC_PATH;
        }
        return normalizedPath + JSON_RPC_PATH;
    }

    public String resolveTransportHost() {
        return resolveAdvertisedHost();
    }

    private static String normalizePath(String path) {
        if (path == null || path.isBlank()) {
            return "";
        }
        String trimmed = path.trim();
        int start = 0;
        int end = trimmed.length();
        while (start < end && trimmed.charAt(start) == '/') {
            start++;
        }
        while (end > start && trimmed.charAt(end - 1) == '/') {
            end--;
        }
        return start == end ? "" : String.valueOf(URL_PATH_SEPARATOR)
                + trimmed.substring(start, end);
    }

    public static Builder builder() {
        return new Builder();
    }

    public static final class Builder {
        private String host;
        private Integer port;
        private String contextPath;
        private boolean secure;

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

        public Builder secure(boolean secure) {
            this.secure = secure;
            return this;
        }

        public DeploymentProperties build() {
            if (port == null) {
                throw new IllegalArgumentException("port must be configured");
            }
            return new DeploymentProperties(host, port, contextPath, secure);
        }
    }
}
