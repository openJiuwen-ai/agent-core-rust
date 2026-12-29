package com.openjiuwen.core.duplexagent.sessionadapter;

import com.openjiuwen.core.duplexagent.api.session.SessionApi.Scope;
import java.time.Duration;
import java.util.Objects;
import java.util.UUID;

/** 单次委派的身份和预算。重试保留 operationKey，不同委派使用不同的 key。 */
public record RemoteCall(Scope scope,String name,String callId,String operationKey,Duration remaining) {
    public RemoteCall {
        Objects.requireNonNull(scope);
        if (name.isBlank() || callId.isBlank() || operationKey.isBlank())
            throw new IllegalArgumentException("missing remote call identity");
        Objects.requireNonNull(remaining);
    }

    public RemoteCall(Scope scope,String name,String callId,Duration remaining) {
        this(scope,name,callId,UUID.randomUUID().toString(),remaining);
    }
}
