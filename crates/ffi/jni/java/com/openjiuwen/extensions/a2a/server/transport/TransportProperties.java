/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.extensions.a2a.server.transport;

import java.util.HashMap;
import java.util.Map;

/**
 * Properties for exported A2A transports, used when building agent cards and registry entries.
 */
public record TransportProperties(
        String transportType,
        String host,
        Integer port,
        String path,
        boolean supportTls,
        Map<String, Object> extra) {

    public static Builder builder(String transportType) {
        return new Builder(transportType);
    }

    public static final class Builder {

        private final String transportType;
        private final Map<String, Object> extra = new HashMap<>();
        private String host;
        private Integer port;
        private String path;
        private boolean supportTls;

        private Builder(String transportType) {
            this.transportType = transportType;
        }

        public Builder host(String host) {
            this.host = host;
            return this;
        }

        public Builder port(Integer port) {
            this.port = port;
            return this;
        }

        public Builder path(String path) {
            this.path = path;
            return this;
        }

        public Builder supportTls(boolean supportTls) {
            this.supportTls = supportTls;
            return this;
        }

        public Builder extra(String key, Object value) {
            this.extra.put(key, value);
            return this;
        }

        public Builder extra(Map<String, Object> extra) {
            this.extra.putAll(extra);
            return this;
        }

        public TransportProperties build() {
            return new TransportProperties(transportType, host, port, path, supportTls, extra);
        }
    }
}
