# 构建 DuplexAgent

Java 应用通过 `DuplexReActAgent` 调用 Rust 会话引擎。文本、工具和语音可以共享一个智能体实例。以下步骤适用于桌面 JNI 和含双工能力的 Android 档位。

## 发送第一条消息

1. 桌面使用 JDK 21 和带本机动态库的 JNI JAR。Android 应用可使用 [cockipt_device](../../API文档/jni/cokpit_device/cokpit_device_api.md) AAR 并引入该包要求的 Java 依赖。
2. 按[完整 Java 示例](<../../API文档/OpenJiuwen Rust API (JNI) 文档.md#47-duplex-agent-使用说明>) 创建 `AgentCard`、`ReActAgentConfig` 和 `ReactRuntimeConfig`。模型地址和认证信息由宿主提供。卡片与运行时使用相同的智能体 ID。
3. 调用 `Runner.runAgent`。多轮对话时复用会话 ID，将 `releaseSession` 放在对话结束处。一个智能体可以服务多个会话，最后再调用 `close`。

## 接管与取消

以下方法接收已创建的智能体。在后台线程调用该方法，客户端负责保留智能体并在退出时关闭。示例等待一次终态，超时时请求取消。正式应用应为所有文本轮次统一安装监听器并按会话和轮次 ID 分发，避免覆盖其他调用者。

```java
import com.fasterxml.jackson.databind.ObjectMapper;
import com.openjiuwen.core.duplexagent.DuplexAgentTurnRuntime;
import com.openjiuwen.core.duplexagent.DuplexReActAgent;
import java.util.Set;
import java.util.UUID;
import java.util.concurrent.CompletableFuture;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.TimeoutException;

final class TextTurn {
    static String run(DuplexReActAgent agent, String sessionId) throws Exception {
        var mapper = new ObjectMapper();
        String turnId = UUID.randomUUID().toString();
        var terminal = new CompletableFuture<String>();
        var end = Set.of("TURN_COMPLETED", "TURN_SUPERSEDED", "TURN_CANCELLED", "TURN_FAILED");
        try (var turns = DuplexAgentTurnRuntime.attach(agent)) {
            turns.setListener(json -> {
                try {
                    var event = mapper.readTree(json);
                    if (turnId.equals(event.path("turnId").asText())
                            && end.contains(event.path("type").asText())) {
                        terminal.complete(json);
                    }
                } catch (Exception failure) {
                    terminal.completeExceptionally(failure);
                }
            });
            var handle = turns.startTurn(sessionId, "{\"query\":\"你好\"}", turnId);
            try {
                return terminal.get(60, TimeUnit.SECONDS);
            } catch (TimeoutException timeout) {
                turns.cancelTurn(handle.turnId());
                throw timeout;
            }
        }
    }
}
```

终态描述轮次状态。读取回答时另行处理 `TURN_MERGED` 的 `payload.output`。若要接收迟到工具结果，保留运行时和监听器直到处理结束。应用不要在主线程同步等待推理。

## 添加本地工具或语音

通过 `Runner.resourceMgr().addTool(tool, agentId)` 注册工具，并向 `agent.getAbilityManager()` 添加对应卡片。语音应用需提供音频、ASR、工具和播报回调。先启动 `DuplexVoiceRuntime`，再推送 PCM16 音频和 ASR 结果。离开页面前停止采集和播报，关闭语音句柄，然后释放会话与智能体。

[语音配置与事件](<../../API文档/OpenJiuwen Rust API (JNI) 文档.md#34-duplexvoiceruntime>) · [AgentCommonSDK 会话](../../API文档/jni/duplexagent/session_engine.md) · [Rust 接入](../Rust原生版本/构建duplexAgent.md) · [返回智能体目录](Readme.md)
