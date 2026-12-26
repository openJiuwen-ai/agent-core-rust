# openjiuwen_core::runner

[模块总览](../runner.README.md)

源码门面：`crates/core/src/runner/mod.rs`。Runner 是进程执行入口，负责全局生命周期和资源注册；对外只平铺 `Runner`、`AgentRef`、`ResourceMgr`。

## 公开 API

| API | 说明 |
| --- | --- |
| `Runner` | `start` / `stop`、全局资源访问、Agent 调用和资源释放 |
| `AgentRef` | 以注册 id 或 Agent 实例选择执行对象 |
| `ResourceMgr` | 注册和查询 Agent、Tool、Model、Prompt、系统操作和（启用时）MCP Server |

双工智能体启用 `duplex_core` 后可用 `DuplexReActAgent::agent_factory()` 注册，再用 `AgentRef::Id` 或 `AgentRef::Instance` 调用 `run_agent` 和 `run_agent_streaming`。要复用历史，请传入同一会话 ID 的 Session。`Runner::release` 处理检查点，双工引擎的历史由原实例的 `release_session` 清理。详见[注册、流式输出与语音控制](../duplexagent/duplexagent.md)。

## struct Runner

### start / stop / global / run_agent_streaming / release

```rust
pub fn start();
pub fn stop();
pub fn is_started() -> bool;
pub fn is_stopped() -> bool;
pub fn global() -> Arc<tokio::sync::RwLock<ResourceMgr>>;
pub fn resource_mgr() -> Arc<tokio::sync::RwLock<ResourceMgr>>;
pub async fn run_agent_streaming(agent_ref: AgentRef, inputs: serde_json::Value,
    session: Option<Session>)
    -> Result<Pin<Box<dyn Stream<Item = OutputSchema> + Send>>, BaseError>;
pub async fn release(session_id: &str);
```

**参数**：`agent_ref` 为 `AgentRef::Id(String)` 或拥有 Agent 的 `AgentRef::Instance(Box<dyn BaseAgent>)`；`inputs` 是 JSON 输入。`session` 为 `None` 时创建绑定该 Agent 的会话。按 id 调用前须在 [ResourceMgr](resource_manager/resource_manager.md) 注册工厂。

**返回与错误**：`run_agent` 接收同样的 `agent_ref`、`inputs`、`session`，返回共享结果对象，通过 `get_value()` / `get_error()` 借用成功值或错误；调用方可以使用类型推导。流式入口返回 `Result<Stream, BaseError>`，应在 Tokio runtime 中消费 `OutputSchema`。

**释放行为**：`stop` 更新生命周期标记，资源注册表需另行调用 `ResourceMgr::release` 清理。`Runner::release` 释放默认 Checkpointer 中的会话状态；未知会话为空操作，失败仅记录警告。

**样例（片段，须预先注册 Agent 并在 Tokio runtime 中执行）**：

```rust
use openjiuwen_core::runner::{AgentRef, Runner};

async fn run_registered_agent(id: &str, inputs: serde_json::Value) -> Option<serde_json::Value> {
    let result = Runner::run_agent(AgentRef::Id(id.to_owned()), inputs, None).await;
    if let Some(error) = result.get_error() {
        eprintln!("{}", error.message());
    }
    result.get_value().cloned()
}
```

## 生命周期

应用通常在 Tokio runtime 中执行：

```rust
use openjiuwen_core::runner::Runner;

fn lifecycle() {
    Runner::start();
    let _resources = Runner::global();
    Runner::stop();
}
```

注册资源时应使用同一个 `ResourceMgr` 实例和稳定的 id/tag。`Runner::global()` 返回共享锁，读操作使用读锁，注册/删除使用写锁；Agent 工厂应为每次调用返回新的实例，避免跨会话共享可变状态。异步执行、流式消费和 `release` 的精确签名请以当前 Rustdoc 为准。

`run_workflow*`、`run_agent_group*` 等入口是否可用取决于对应 feature 和实现状态；若当前版本返回配置错误，应按错误处理，不要把它们当成已部署能力。

## 相关接口

- [ResourceMgr](resource_manager/resource_manager.md)：资源注册、查询与释放
