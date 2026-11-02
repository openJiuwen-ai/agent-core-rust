# openjiuwen_core::remote_agent_access

[模块总览](../remote_agent_access.README.md)

源码：`crates/core/src/remote_agent_access/`。该模块把远程 Agent 包装成可被本地编排层调用的客户端抽象，包含 A2A 和 MQ 两条传输面。

## 公开类型

| API | 作用 | 条件 |
| --- | --- | --- |
| `RemoteClient` | 远程调用、流式调用和销毁契约 | `runner` 或 `a2a_remote` |
| `RemoteClientConfig` | endpoint、协议和认证等配置 | `runner` 或 `a2a_remote` |
| `RemoteClientFactory` / `RemoteClientProvider` | 注册和构造远程客户端 | `runner` 或 `a2a_remote` |
| `RemoteStreamFrame` | 远程流事件的统一帧 | `runner` 或 `a2a_remote` |
| `A2aRemoteClient`、`A2aCapableRemoteAgent`、`StreamingRemoteAgent` | A2A 远程 Agent 包装 | `a2a_remote` |
| `ResolvedTransport`、`A2aTransportProvider` | 选择和扩展 A2A transport | `a2a_remote` |
| `get_remote_agent`、`register_remote_agent`、`unregister_remote_agent` | 远程 Agent 注册表 | `a2a_remote` |
| `attach_remote_a2a_agent`、`detach_remote_a2a_agent` | 挂载和解除挂载远程 A2A Agent | `a2a_remote` |
| `RemoteA2aAttachConfig`、`attached_remote_agent_ids`、`attached_agent_id_by_device`、`attached_remote_card` | 挂载配置与查询 | `a2a_remote` |
| `remote_card_to_agent_card`、`remote_tool_name` | Card 和远程工具名适配 | `a2a_remote` |
| `RemoteAbilityLifecycle`、`set_remote_ability_lifecycle_hook`、`set_final_output_flush_hook` | 远程能力生命周期与输出刷新回调 | `a2a_remote` |

MQ 的 `dmq` 和 `mq_remote_client` 是 `runner` 内部适配面，不作为公开深路径；`runner/server_adapter` 同样是 crate 内桥接实现。

## 选择传输

启用 `a2a_remote` 时，A2A 半边依赖 `a2a::client`；启用 `runner` 时，MQ 半边随 Runner 一起编译。`duplex_agent` 会自动启用 `a2a_remote`；独立 ReAct 可组合 `react_agent,a2a_remote`。共享抽象只有在至少一个传输面存在时才导出，因此使用方应与自己的 feature 组合保持一致。

以下为接口片段，需要 `runner` 或 `a2a_remote` feature。

```rust
fn client_config(config: openjiuwen_core::remote_agent_access::RemoteClientConfig) {
    let _ = config;
}
```

远程流帧的 payload 可能来自 A2A JSON 或 MQ 消息，业务层应根据 transport 和事件类型验证字段；网络超时、取消和远端失败必须映射为 `BaseError`，不能把断流当成成功完成。
