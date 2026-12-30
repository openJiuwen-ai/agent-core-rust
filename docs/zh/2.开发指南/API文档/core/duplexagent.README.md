# duplexagent

通过 `duplex_core` 使用本地双工会话和语音端口。`duplex_local` 追加 MCP，`duplex_agent` 再包含远程 A2A 能力。

| 接口 | 用途 |
| --- | --- |
| [DuplexReActAgent / DuplexStream / InputObserver](duplexagent/duplexagent.md) | BaseAgent、Runner 和 A2A Server 接入，端侧文本调用、流式输出和轮次取消 |
| [SessionEngine / Bindings / Session](duplexagent/duplexagent.md) | 会话契约及可运行的本地示例 |
| [McpCallAdapter / A2aCallAdapter](duplexagent/duplexagent.md) | 工具调用、任务和远程委托 |
| [AudioFcPort / VoiceAgentTurnExecutor](duplexagent/duplexagent.md) | 音频判定、拒识和工具续轮 |

[返回 core 总览](../core.README.md)
