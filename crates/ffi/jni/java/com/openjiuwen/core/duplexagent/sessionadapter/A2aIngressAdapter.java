package com.openjiuwen.core.duplexagent.sessionadapter;

import com.openjiuwen.core.duplexagent.api.session.SessionApi.*;
import com.openjiuwen.core.duplexagent.sessionloop.SessionEngine;
import com.openjiuwen.jni.JniSession;

import java.util.Map;
import java.util.Objects;
import java.util.concurrent.CompletionStage;
import java.util.function.Consumer;

/** 在 Rust 中绑定任务、会话代际和连接键，防止跨连接取消或重复终态。 */
public final class A2aIngressAdapter extends JniSession.Resource implements Replies {
    public A2aIngressAdapter() { super(JniSession.create("ingress", null, null)); }

    long key() { return id(); }

    public RequestReceipt submit(Session session, Input input, Consumer<Reply> receiver) {
        return submit(session, input, "", receiver);
    }

    public RequestReceipt submit(Session session, Input input, String link, Consumer<Reply> receiver) {
        try {
            return SessionEngine.submitIngress(session, input, id(), link, Objects.requireNonNull(receiver));
        } finally {
            java.lang.ref.Reference.reachabilityFence(this);
        }
    }

    public CompletionStage<Receipt> cancel(String target, String reason) {
        return cancel(target, reason, "");
    }

    public CompletionStage<Receipt> cancel(String target, String reason, String link) {
        return request("ingressCancel", Map.of("id", target, "reason", reason, "link", link), Receipt.class);
    }

    @Override public CompletionStage<Receipt> reply(Reply reply) {
        return request("ingressReply", reply, Receipt.class);
    }
}
