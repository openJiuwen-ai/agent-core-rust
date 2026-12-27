package com.openjiuwen.core.duplexagent.sessionadapter;

import java.util.function.Consumer;

/** 宿主回调。完成和失败互斥。 */
public record RpcCallbacks(Consumer<String> data,Consumer<Throwable> error,Runnable complete) {
    public void failure(int status,Throwable cause) {
        try { RpcTransport.checkStatus(status); }
        catch (RpcTransport.Failure failure) { error.accept(failure); return; }
        error.accept(cause);
    }
}
