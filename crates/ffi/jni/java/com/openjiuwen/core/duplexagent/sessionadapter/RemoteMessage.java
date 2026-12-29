package com.openjiuwen.core.duplexagent.sessionadapter;

import com.google.gson.JsonObject;
import com.google.gson.JsonParser;
import java.net.URI;
import java.util.*;
import java.util.function.Consumer;

/** address 和 instances 是 RPC 端点。remote 是逻辑远端名，同一 DA 可以有多个实例。 */
public record RemoteMessage(String remote,URI address,Map<String,String> headers,String sessionJson,String query,
                      String metadataJson,Optional<Consumer<String>> observer,List<URI> instances,long minRevision) {
    public RemoteMessage {
        if (remote.isBlank() || minRevision<0) throw new IllegalArgumentException("invalid A2A destination");
        Objects.requireNonNull(address);
        Objects.requireNonNull(sessionJson);
        Objects.requireNonNull(query);
        Objects.requireNonNull(observer);
        headers=Map.copyOf(headers);
        instances=List.copyOf(instances);
        validateMetadata(metadataJson);
    }

    static void validateMetadata(String metadataJson) {
        var parsed=JsonParser.parseString(metadataJson);
        if (!(parsed instanceof JsonObject fields) || !Collections.disjoint(fields.keySet(),
                Set.of("session","callId","remainingMs","minRevision")))
            throw new IllegalArgumentException("reserved or invalid A2A metadata");
    }

    /** 传入服务根地址或完整的 /jsonrpc 地址。 */
    public RemoteMessage(String remote,URI service,String query) {
        this(remote,A2aCallAdapter.rpc(service.toString()),Map.of(),"{}",query,"{}",Optional.empty(),List.of(),0);
    }
}
