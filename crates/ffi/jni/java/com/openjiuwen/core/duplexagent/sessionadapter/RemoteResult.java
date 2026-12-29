package com.openjiuwen.core.duplexagent.sessionadapter;

import com.google.gson.*;
import com.openjiuwen.core.duplexagent.api.session.SessionApi.Report;
import com.openjiuwen.core.duplexagent.api.session.SessionApi.ReportKind;

/** report 保留完整报文、发送证据和是否可回答等信息。text 只提供正文视图。 */
public record RemoteResult(Report report) {
    public ReportKind kind() { return report.kind(); }

    public String text() {
        var value=JsonParser.parseString(report.payloadJson());
        if (!(value instanceof JsonObject message)) return "";
        var result=new StringBuilder();
        appendText(message,result);
        if (result.isEmpty() && message.get("artifacts") instanceof JsonArray artifacts)
            for (var item:artifacts) if (item instanceof JsonObject artifact) appendText(artifact,result);
        if (result.isEmpty() && message.get("metadata") instanceof JsonObject metadata)
            result.append(text(metadata,"result_text"));
        return result.toString();
    }

    private static String text(JsonObject message, String key) {
        var item = message.get(key);
        return item instanceof JsonPrimitive primitive && primitive.isString() ? primitive.getAsString() : "";
    }

    private static void appendText(JsonObject message,StringBuilder result) {
        if (message.get("parts") instanceof JsonArray parts)
            for (var item:parts) if (item instanceof JsonObject part) result.append(text(part,"text"));
    }
}
