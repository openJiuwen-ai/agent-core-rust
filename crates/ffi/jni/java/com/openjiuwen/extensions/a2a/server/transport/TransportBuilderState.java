/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.extensions.a2a.server.transport;

import java.util.EnumMap;
import java.util.HashMap;
import java.util.Map;

/** 保存尚未生成正式配置的 Builder 状态。 */
final class TransportBuilderState {

    private enum ValueSlot {
        HOST,
        PORT,
        PATH,
        SUPPORT_TLS
    }

    private final String transportType;
    private final Map<ValueSlot, Object> values = new EnumMap<>(ValueSlot.class);
    private final Map<String, Object> extra = new HashMap<>();

    TransportBuilderState(String transportType) {
        this.transportType = transportType;
    }

    void host(String value) {
        values.put(ValueSlot.HOST, value);
    }

    void port(Integer value) {
        values.put(ValueSlot.PORT, value);
    }

    void path(String value) {
        values.put(ValueSlot.PATH, value);
    }

    void supportTls(boolean value) {
        values.put(ValueSlot.SUPPORT_TLS, value);
    }

    void extra(String key, Object value) {
        extra.put(key, value);
    }

    void extra(Map<String, Object> additions) {
        extra.putAll(additions);
    }

    TransportProperties materialize() {
        String host = (String) values.get(ValueSlot.HOST);
        Integer port = (Integer) values.get(ValueSlot.PORT);
        String path = (String) values.get(ValueSlot.PATH);
        boolean supportTls = Boolean.TRUE.equals(values.get(ValueSlot.SUPPORT_TLS));
        return new TransportProperties(
                transportType, host, port, path, supportTls, extra);
    }
}
