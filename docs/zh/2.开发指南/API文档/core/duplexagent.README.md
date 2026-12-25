# duplexagent

通过 `duplex_core` 使用本地双工会话和语音端口。`duplex_local` 追加 MCP，`duplex_agent` 再包含远程 A2A 能力。

| 接口 | 用途 |
| --- | --- |
| [DuplexReActAgent / DuplexControllerConfig](duplexagent/duplexagent.md) | 控制器、匹配器和事件流 |
| [SessionEngine / Bindings / Session](duplexagent/duplexagent.md) | 会话契约及可运行的本地示例 |
| [McpCallAdapter / A2aCallAdapter](duplexagent/duplexagent.md) | 工具调用、任务和远程委托 |
| [VoiceTurnRuntime / VoiceAgentTurnExecutor](duplexagent/duplexagent.md) | 语音轮次、拒识与停止 |

[返回 core 总览](../core.README.md)
