# 构建 DuplexAgent

Java 应用通过 `DuplexReActAgent` 调用 Rust 会话引擎。文本、工具和语音可以共享一个智能体实例。以下步骤适用于桌面 JNI 和含双工能力的 Android 档位。

## 发送第一条消息

1. 桌面使用 JDK 21 和带本机动态库的 JNI JAR。Android 应用可使用 [cockipt_device](../../API文档/jni/cokpit_device/cokpit_device_api.md) AAR 并引入该包要求的 Java 依赖。
2. 按[完整 Java 示例](<../../API文档/OpenJiuwen Rust API (JNI) 文档.md#47-duplex-agent-使用说明>) 创建 `AgentCard`、`ReActAgentConfig` 和 `ReactRuntimeConfig`。模型地址和认证信息由宿主提供。卡片与运行时使用相同的智能体 ID。
3. 调用 `Runner.runAgent`。多轮对话时复用会话 ID，将 `releaseSession` 放在对话结束处。一个智能体可以服务多个会话，最后再调用 `close`。

## 持续输入和取消

在首次开会话之前用 `configure` 设定窗口，时长以毫秒计。下方片段使用已创建的 `DuplexReActAgent`。

```java
import java.util.Map;

agent.configure(Map.of("mergeWaitMs", 2000L, "mergeWindowExtendMs", 0L,
        "timeoutSettleEnabled", false));
```

宿主通过 `agent.openSession(agent.scope(sessionId), Map.of())` 复用会话，为每次输入调用 `agent.bind`。文本与语音都直接调用 `session.submit(input)`。正式用户轮由 `AsyncReactLoop` 并发调度音频 FC 与可选的 `SessionApi.Matcher`。静默拒识保留旧回答并记录用户输入与 `<silent/>`。按回执中的输入 ID 调用 `session.cancel`。始终在结束时关闭绑定。正文通过 `seal` 交付，上一轮工具执行期间可以继续提交下一句。

## 添加本地工具或语音

通过 `Runner.resourceMgr().addTool(tool, agentId)` 注册工具，并向 `agent.getAbilityManager()` 添加对应卡片。宿主观察者按 `batch.results` 中的真实回执生成答复，或返回 `null` 让文本模型续轮。不要重播历史批次。

Android 共享宿主负责录音、ASR、播报和 DVM。语音绑定提供本次 PCM16 和音频模型配置，仅获胜的工具计划会执行。退出时停止采集和播放，取消仍在进行的请求，再释放会话与智能体。

[本地输入事件与 AgentCommonSDK 会话](../../API文档/jni/duplexagent/session_engine.md) · [Rust 接入](../Rust原生版本/构建duplexAgent.md) · [返回智能体目录](Readme.md)
