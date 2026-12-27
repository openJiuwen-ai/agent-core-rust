package com.openjiuwen.core.duplexagent.sessionadapter;

public record A2aRpcSend(String contextId,String messageId,String link,String metadataJson,String query,
                   long minimum,long deadline,boolean stream) {}
