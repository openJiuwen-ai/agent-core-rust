/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.extensions.a2a.server.transport;

import java.util.Map;

/**
 * A2A 服务导出传输的配置。
 *
 * <p>该配置用于生成 Agent Card 和注册表条目。{@code extra} 保留传输协议
 * 所需的扩展字段。
 */
public record TransportProperties(
        String transportType,
        String host,
        Integer port,
        String path,
        boolean supportTls,
        Map<String, Object> extra) {

    /**
     * 创建指定传输类型的 Builder。
     *
     * @param transportType 传输协议类型
     * @return 新的 Builder
     */
    public static Builder builder(String transportType) {
        return new Builder(transportType);
    }

    /** 逐步配置传输属性。 */
    public static final class Builder {

        private final TransportBuilderState state;

        private Builder(String transportType) {
            this.state = new TransportBuilderState(transportType);
        }

        /** 设置传输主机名。 */
        public Builder host(String host) {
            state.host(host);
            return this;
        }

        /** 设置传输端口。 */
        public Builder port(Integer port) {
            state.port(port);
            return this;
        }

        /** 设置传输路径。 */
        public Builder path(String path) {
            state.path(path);
            return this;
        }

        /** 设置是否支持 TLS。 */
        public Builder supportTls(boolean supportTls) {
            state.supportTls(supportTls);
            return this;
        }

        /** 添加一个扩展属性。 */
        public Builder extra(String key, Object value) {
            state.extra(key, value);
            return this;
        }

        /** 批量添加扩展属性。 */
        public Builder extra(Map<String, Object> extra) {
            state.extra(extra);
            return this;
        }

        /**
         * 生成传输配置。
         *
         * @return 当前 Builder 对应的传输配置
         */
        public TransportProperties build() {
            return state.materialize();
        }
    }
}
