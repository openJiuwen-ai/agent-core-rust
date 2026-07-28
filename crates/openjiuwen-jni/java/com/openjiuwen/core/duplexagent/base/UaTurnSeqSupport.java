/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.duplexagent.base;

import com.openjiuwen.core.controller.schema.Event;
import com.openjiuwen.core.controller.schema.Task;

import java.util.HashMap;
import java.util.Map;

/**
 * UA turn-sequence metadata helpers shared by scheduler / react without depending on root assembly.
 */
public final class UaTurnSeqSupport {

    public static final String UA_TURN_SEQ_METADATA_KEY = "ua_turn_seq";

    private UaTurnSeqSupport() {
    }

    public static int resolveUaTurnSeq(Event event) {
        return resolveUaTurnSeqFromMetadata(event != null ? event.getMetadata() : null);
    }

    public static int resolveUaTurnSeq(Task task) {
        return resolveUaTurnSeqFromMetadata(task != null ? task.getMetadata() : null);
    }

    public static void stampUaTurnSeq(Event event, int uaTurnSeq) {
        if (event != null && uaTurnSeq >= 0) {
            if (event.getMetadata() == null) {
                event.setMetadata(new HashMap<>());
            }
            event.getMetadata().put(UA_TURN_SEQ_METADATA_KEY, uaTurnSeq);
        }
    }

    public static void stampUaTurnSeq(Task task, int uaTurnSeq) {
        if (task != null && uaTurnSeq >= 0) {
            if (task.getMetadata() == null) {
                task.setMetadata(new HashMap<>());
            }
            task.getMetadata().put(UA_TURN_SEQ_METADATA_KEY, uaTurnSeq);
        }
    }

    private static int resolveUaTurnSeqFromMetadata(Map<String, Object> metadata) {
        if (metadata == null) {
            return -1;
        }
        Object value = metadata.get(UA_TURN_SEQ_METADATA_KEY);
        if (value instanceof Number number) {
            return number.intValue();
        }
        return -1;
    }
}
