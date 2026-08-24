/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent.schema;

/**
 * Which session buffer receives gated-cancel synthetic T*A* (SA host vs DA child).
 *
 * @deprecated use {@link GatedToolBargeCancelSupport.Side}
 */
@Deprecated
public enum GatedCancelSide {
    /** System-agent / host shared history (e.g. {@code navi-agent} tool_call). */
    HOST,
    /** Delegate child history (e.g. parked {@code poi_search}). */
    DELEGATE
}
