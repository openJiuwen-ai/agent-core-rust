package com.openjiuwen.core.duplexagent.sessionloop;

import java.util.Map;

/** Rust 邮箱已经按接收顺序确定的诊断事件。 */
final class Effect {
    private Effect() {}

    record Trace(Values.Identity identity, long received, long at, String action, long epoch, String origin,
                 long cutSeq, String commit, String group, String call, String delivery, long readySeq,
                 long cursor, String detail, Map<String, Object> facts) {
        Trace { facts = Map.copyOf(facts); }
    }
}
