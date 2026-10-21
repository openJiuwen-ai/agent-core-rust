# Rust 原生版本

本节介绍直接使用 `openjiuwen-core` crate 构建大模型应用时的基础能力。

- [接入大模型](接入大模型.md)：配置模型客户端，进行非流式、流式和工具调用。
- [填充提示词模板](填充提示词模板.md)：使用占位符复用和填充提示词。
- [自定义工具](自定义工具.md)：将本地函数、RESTful API 和 MCP 服务封装为统一工具。
- [记忆](记忆.md)：长期记忆、知识图谱记忆和文件型编码记忆的分工、写入与检索。
- [LLMAgent 与 LongTermMemory](LLMAgent.md)：模型规划、工具与工作流、中断恢复以及长期记忆接入。

在本仓库的其他 workspace crate 中使用时，可添加依赖：

```toml
[dependencies]
openjiuwen-core = { path = "../core" }
serde_json = "1"
tokio = { version = "1", features = ["full"] }
futures = "0.3"
```

如果你的 crate 不在 `crates/` 目录下，请根据实际位置调整 `path`。
