# tools

源码门面：`crates/core/src/tools.rs`。原 `foundation::tool` 已合并到此处，公开 API 按 Tool 核心面、本地函数和 MCP 面拆分。

**feature**：核心接口始终存在；本地函数和 MCP 按 feature 提供

**类型 / trait / 子模块**：

| 接口 | 说明 |
| --- | --- |
| [Tool / ToolCard / ToolExecutionContext](tools/tool.md) | 模块核心接口、使用约束和样例 |
| [function](tools/function.README.md) | 本地函数工具 |
| [mcp](tools/mcp.README.md) | MCP 客户端、工具与任务 |

[返回 core 总览](../core.README.md)
