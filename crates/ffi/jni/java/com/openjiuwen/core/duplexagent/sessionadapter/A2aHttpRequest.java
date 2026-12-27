package com.openjiuwen.core.duplexagent.sessionadapter;

import java.time.Duration;
import java.util.Map;

public record A2aHttpRequest(String url,Map<String,String> headers,String body,Duration timeout,String group) {}
