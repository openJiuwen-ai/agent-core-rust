package com.openjiuwen.core.duplexagent.sessionloop;

import com.google.gson.JsonObject;
import com.openjiuwen.jni.JniSession;

import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.ConcurrentMap;
import java.util.function.Consumer;

/** 保持与宿主现有会话日志和诊断监听器的事件结构、顺序及代际一致。 */
final class AgentRuntime {
    private final ConcurrentMap<Long, SessionMailbox> mailboxes = new ConcurrentHashMap<>();
    private final Consumer<Effect.Trace> trace = diagnostics();

    private static Consumer<Effect.Trace> diagnostics() {
        return event -> System.getLogger(AgentRuntime.class.getName())
                .log(System.Logger.Level.INFO, "[SESSION] " + JniSession.encode(event));
    }

    void observe(JsonObject data) {
        String status = data.get("status").getAsString();
        long generation = data.get("generation").getAsLong();
        if ("TRACE".equals(status)) {
            trace.accept(JniSession.read(data, "event", Effect.Trace.class));
        } else {
            var mailbox = mailboxes.computeIfAbsent(generation, key -> new SessionMailbox());
            mailbox.transition(status);
            if (mailbox.status() == SessionMailbox.Status.CLOSED) {
                mailboxes.remove(generation, mailbox);
            }
        }
    }
}
