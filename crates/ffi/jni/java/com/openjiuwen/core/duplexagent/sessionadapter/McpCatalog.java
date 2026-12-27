package com.openjiuwen.core.duplexagent.sessionadapter;

import com.google.gson.JsonParser;
import java.net.URI;
import java.util.*;

/** 同一服务的版本检查和分页发现共享一条认证传输。 */
public final class McpCatalog {
    private final McpCallAdapter adapter;
    private final Map<String,Object> params;

    public McpCatalog(McpCallAdapter adapter, URI endpoint, Map<String,String> headers,
                      Map<String,String> filters, String metadataJson) {
        this.adapter = Objects.requireNonNull(adapter);
        params = Map.of("address", endpoint, "headers", Map.copyOf(headers), "filters", new LinkedHashMap<>(filters),
                "metadata", JsonParser.parseString(metadataJson));
    }

    public String probe() throws Exception {
        return adapter.wire().catalog("probe", params, String.class);
    }

    public McpCallAdapter.Discovery list(String version) throws Exception {
        var request = new LinkedHashMap<>(params);
        request.put("version", version);
        return adapter.wire().catalog("list", request, McpCallAdapter.Discovery.class);
    }
}
