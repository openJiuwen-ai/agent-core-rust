package com.openjiuwen.core.duplexagent.sessionadapter;

import java.util.Map;

/** 协议层校验状态码和响应头之前的原始 HTTP 响应。 */
public record RpcHttpResponse(int status,Map<String,String> headers,String body) {}
