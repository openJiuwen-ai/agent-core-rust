/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent.schema;

import com.openjiuwen.jni.JniGatedBargeCancel;

/**
 * SPI for synthetic T*A* when a barge cancels a stale gated / sticky park.
 * <p>
 * Register on {@link com.openjiuwen.core.duplexagent.react.ReactRuntimeConfig}.
 *
 * @deprecated use {@link GatedToolBargeCancelSupport.CancelTaFormatter} via
 *     {@link GatedToolBargeCancelSupport.Handler}
 */
@Deprecated
@FunctionalInterface
public interface GatedToolCancelTaFormatter {

    /**
     * Default copy for host and delegate closes (behaviour in the Rust core).
     */
    GatedToolCancelTaFormatter DEFAULT = (toolName, parkedUserQuery, side) -> {
        String json = JniGatedBargeCancel.nativeGatedDefaultCancelText(
                toolName, parkedUserQuery, side == GatedCancelSide.DELEGATE);
        return parseTa(json);
    };

    /**
     * @param toolName         tool or remote-agent name (may be null)
     * @param parkedUserQuery  original parked user query (may be null)
     * @param side             HOST (SA) vs DELEGATE (DA) buffer
     */
    SyntheticTaContent format(String toolName, String parkedUserQuery, GatedCancelSide side);

    private static SyntheticTaContent parseTa(String json) {
        if (json == null || json.isBlank()) {
            return new SyntheticTaContent("", "");
        }
        try {
            var node = com.fasterxml.jackson.databind.json.JsonMapper.builder().build().readTree(json);
            return new SyntheticTaContent(node.path("t").asText(""), node.path("a").asText(""));
        } catch (Exception e) {
            return new SyntheticTaContent("", "");
        }
    }
}
