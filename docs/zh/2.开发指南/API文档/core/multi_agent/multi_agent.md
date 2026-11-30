# openjiuwen_core::multi_agent

[模块总览](../multi_agent.README.md)

源码：`crates/core/src/multi_agent/`。模块由 `multi_agent` feature 门控，用于把多个 Agent 组织为 Team，并提供团队会话和生命周期辅助函数。

## 公开 API

| API | 说明 |
| --- | --- |
| `TeamConfig` | 团队运行和成员配置 |
| `TeamCard`、`EventDrivenTeamCard` | 团队元数据和事件驱动声明 |
| `AgentRef` | Team 内 Agent 的引用形式 |
| `BaseTeam`、`TeamCore`、`TeamFactory` | Team 实现、状态和构造契约 |
| `TeamSession`、`create_agent_team_session` | 团队会话及创建入口（从 `session` 门面转出） |
| `make_team_session` | 创建 standalone Team session 的辅助函数 |
| `with_standalone_invoke_context` | 在独立 invoke 上下文中执行闭包 |
| `with_standalone_stream_context` | 在独立 stream 上下文中执行闭包 |

`execution`、`team_runtime`、`teams` 是公开分组；`config`、`schema`、`team` 的深层实现保持 crate 内可见，外部应优先使用根门面。

```rust
fn team_card(card: openjiuwen_core::multi_agent::TeamCard) {
    println!("team={:?}", card);
}
```

Team 与 `duplexagent`、`runner` 的关系由 feature 闭包和架构约束决定。创建团队会话前，应先注册成员 Agent，并确保每个成员的 `AgentCard`、资源标签和 Session scope 可解析；团队任务的失败、取消和状态恢复由 `TeamSession` 与 Controller 协同完成。
