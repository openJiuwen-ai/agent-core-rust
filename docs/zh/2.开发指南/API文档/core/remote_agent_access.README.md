# remote_agent_access

源码：`crates/core/src/remote_agent_access/`。该模块把远程 Agent 包装成可被本地编排层调用的客户端抽象，包含 A2A 和 MQ 两条传输面。

**feature**：`runner` 或 `a2a_remote`

**类型 / trait / 子模块**：

| 接口 | 说明 |
| --- | --- |
| [RemoteClient / RemoteClientConfig](remote_agent_access/remote_agent_access.md) | 模块核心接口、使用约束和样例 |

[返回 core 总览](../core.README.md)
