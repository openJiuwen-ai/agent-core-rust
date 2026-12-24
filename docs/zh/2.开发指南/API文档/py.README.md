# Python 绑定 API（openjiuwen_py）

[返回 API 文档总入口](Readme.md)

源码：`crates/ffi/py`（PyO3 0.22，`extension-module`）。Python 包 `openjiuwen_py`，原生模块 `openjiuwen_py._rust`；Python 包装层在 `crates/ffi/py/python/openjiuwen_py/`，Rust 绑定在 `crates/ffi/py/src/`。

## 构建与测试

```bash
cd crates/ffi/py
maturin develop                 # Python 3.14 需加 PYO3_USE_ABI3_FORWARD_COMPATIBILITY=1
python -m pytest -q             # 测试在 crates/ffi/py/tests/
```

PyO3 开了 `extension-module`，`cargo test -p openjiuwen-py` 会链接失败，必须走 `maturin develop` + pytest。

## 导入路径

| 路径 | 内容 |
| --- | --- |
| `openjiuwen_py.tool` | 权威工具路径：`Tool` / `ToolCard` / `LocalFunction` / `ToolOutput` / `ToolExposure` |
| `openjiuwen_py.model` | `Model` / `BaseModelClient` / 消息与配置类型 / 模型客户端注册函数 |
| `openjiuwen_py.single_agent` | `ReActAgent` / `ReActAgentConfig` / `AbilityManager` / `AgentRail` / `AgentCallbackManager` / `AgentCallbackContext` / `AbortError` / `rail` 装饰器 / `AgentCard` / 事件与载荷类型 |
| `openjiuwen_py.session` | [`Session` / `create_agent_session` / `CheckpointerFactory` / `Checkpointer` / `OutputSchema` / `StreamMode`](py/single_agent.README.md) |
| `openjiuwen_py.common` | `LogManager` / `Logger` / `llm_logger` / `configure_log_config` / `get_log_config_snapshot` / `get_client_registry` / `BaseError` |
| `openjiuwen_py.context` | `ContextEngine` / `ModelContext` / `ContextProcessor` / `ContextWindow` |
| `openjiuwen_py.runner` | 兼容再导出工具类型，并保留 `LegacyTool` / `LegacyToolCard` / `LegacyLocalFunction` |

`openjiuwen_py.single_agent.rail` 是**装饰器函数**，不是子模块（实现位于 `single_agent/callbacks.py`）。

## 异步与线程约定

- 模型调用、流式拉取、`ModelContext.add_messages` 和 `CoreCallbackManager.execute_async` 由 Tokio 执行。每次等待时绑定当前 Python 事件循环，结果经 `call_soon_threadsafe` 返回。
- Rust → Python 协程投递到 caller loop（`asyncio.run_coroutine_threadsafe` + `add_done_callback`），不新建临时 loop；超时 / 取消会取消 Python 侧 future。
- core 内部 `tokio::spawn` 会丢失 caller loop，此时**显式降级**到专用 loop 并发一次 `RuntimeWarning`（不静默降级）。
- 工具流和模型流在专用循环上正常结束或分片处理失败时，桥接层等待 `aclose()` 和循环关闭后再返回终态。超时或任务取消时，清理在后台继续。使用调用方循环时，桥接层只投递清理请求，循环由调用方管理。
- Python 解释器正常退出时，绑定层最多等待 2 秒，让专用循环的后台线程完成清理。超过该时限的清理不保证完成。
- 同步入口保留在 `*_sync` 方法或 `openjiuwen_py._rust.*`。

## 模块索引

| 模块 | 主要能力 | 入口 |
| --- | --- | --- |
| tool | Tool 子类化、ToolCard、LocalFunction、ToolOutput | [tool](py/tool.README.md) |
| model | Model 调用与流式、自定义模型客户端、消息与配置 | [model](py/model.README.md) |
| single_agent | rail 注册与派发、回调上下文、rail 装饰器、AbortError | [single_agent](py/single_agent.README.md) |
| common | 日志（LogManager / Logger / llm_logger）、client registry | [common](py/common.README.md) |
| context | ContextEngine、ModelContext（异步消息读写） | [context](py/context.README.md) |

## 当前边界

- 未实现：DeepAgent / harness（`create_deep_agent`、`SubAgentConfig`、`SkillUseRail` 等高层 harness 封装不在 `openjiuwen_py` 暴露）。
- `ReActAgent`、`ReActAgentConfig`、`AbilityManager`、异步 `Session` / `create_agent_session`、日志配置快照（`configure_log_config` / `get_log_config_snapshot`）、`Model._client`、`Model.invoke(output_parser=...)`、`ToolCard.parallel_safe`、以及 `ModelClientConfig` 的 `use_shared_llm_http_client` / `stream_first_chunk_timeout` / `stream_idle_timeout` 均已接入 core 能力。
- 不新增生产三方依赖；Rust 日志底层 `crates/core/src/common/logging.rs` 保持零改动。

## 兼容性说明

- `openjiuwen_py.tool` 是权威工具路径；`openjiuwen_py.runner` 再导出同一批对象，旧 Rust 类保留为 `Legacy*`。
- `openjiuwen_py.model.Model` 是 Python 门面，旧 Rust 类为 `model.RustModel`（`_rust.Model` 不变）。
- 有状态的 `single_agent.ReActAgent` 使用 `await agent.invoke(...)` 或 `async for frame in agent.stream(...)`，保留实例上的模型、工具和 Rail。同步的 `Runner.run_agent` 与 `Runner.resource_mgr.add_agent` 接收旧版 `runner.ReActAgent` 句柄，不能直接传入有状态实例。
