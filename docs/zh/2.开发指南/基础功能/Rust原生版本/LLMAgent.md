# LLMAgent 与 LongTermMemory

Rust 的 `agents::LLMAgent` 和 `agents::LLMController` 对应 Python 的
`application/llm_agent/llm_agent.py`、`llm_controller.py`，使用独立的
`LLMAgentConfig`，保留原有 Rust `ReActAgent` 接口。

默认 `full` 已启用。按需构建使用 `llm_agent` feature；SQLite 初始化另需
`store-sqlite`，HTTP embedding 服务另需 `store-net`。

## 调用链

`LLMAgent → LLMController → 模型规划 → 顺序执行工具/工作流 → 重规划 → 最终回答`。
控制器在每次模型调用中使用流式客户端，`invoke` 汇总为
`{"output":"…","result_type":"answer"}`；`stream` 输出 `llm_reasoning`、
`llm_output`、`answer` 等帧。流式接口按现有 `BaseAgent` 约定消耗 `Box<LLMAgent>`。

工具通过 `register_tool(Arc<dyn Tool>)` / `add_tools` 注册。
工作流通过 `register_workflow` 注入 `LLMAgentWorkflow`，或在启用 `workflow` 时
使用 `register_native_workflow` 接入原生 `Workflow`。中断后使用同一会话状态或
checkpointer 恢复，`InteractiveInput` 可直接定位待恢复的组件。
`create_llm_agent(config, workflows, tools)` 可一次完成资源注册；其中
`workflows` 是 `(LLMWorkflowSchema, Arc<dyn LLMAgentWorkflow>)` 列表。
`remove_tool(name)` / `remove_workflow(name)` 同时移除资源和后续模型看到的 schema。

`constrain.reserved_max_chat_rounds` 默认 10，`constrain.max_iteration` 默认 5，
均要求大于零。同一模型响应中的多个工具调用顺序执行，算作一次迭代；
工具执行失败写入历史后继续规划，达到上限返回 `Maximum iteration reached`。

## 接入长期记忆

`LLMAgent::new(config)` 默认不启用记忆，也不会隐式创建 `LongTermMemory`、
存储或 embedding 客户端。即使配置了 `memory_scope_id` 和记忆开关，
仍需显式装配记忆引擎。初始化 `LongTermMemory` 后，可以用
`agent.set_memory(Arc::new(memory))` 注入，或注册持有该引擎的
`LLMAgentMemoryRail`；两种方式启用相同的召回和写入生命周期。
Agent 和 Controller 共享这一实例；Rust 使用显式 `Arc`，Python 使用单例。
三种方式按需选择：

```rust,ignore
use openjiuwen_core::agents::{BaseAgent, LLMAgent, LLMAgentMemoryRail};

// 1. 不装配 Memory：正常对话和工具调用，不召回、不写入长期记忆。
let mut agent = LLMAgent::new(config)?;

// 2. 直接注入开发者构建的 Arc<LongTermMemory>。
agent.set_memory(memory.clone());

// 3. 通过专用 Rail 启用；与直接注入二选一。
agent.register_rail(Box::new(LLMAgentMemoryRail::new(memory.clone()))).await?;

// 随时卸载；引擎和存储中的记忆仍保留。
agent.clear_memory();
```

`LongTermMemory::with_sqlite_store(path, extraction_model, embedding).await?`
提供可直接使用的存储初始化入口。对话模型与记忆抽取模型可以分别配置。
`BaseAgent` 是调用 `invoke` / `stream` 所需的 trait：

```rust,ignore
use std::sync::Arc;
use openjiuwen_core::agents::{BaseAgent, LLMAgent, LLMAgentConfig};
use openjiuwen_core::memory::long_term::LongTermMemory;
use serde_json::json;

// config 中设置模型、memory_scope_id 和带记忆变量的 prompt_template；
// embedding 是调用方提供的 Arc<dyn Embedding>。
let memory = LongTermMemory::with_sqlite_store(
    "memory.sqlite", config.build_model()?, embedding,
).await?;
let mut agent = LLMAgent::new(config)?;
agent.set_memory(Arc::new(memory));
let result = agent.invoke(json!({
    "query": "请记住我喜欢不加糖的咖啡",
    "user_id": "user-1", "conversation_id": "conversation-1"
}), None).await?;
agent.wait_for_memory().await?;
```

显式装配记忆后，记忆开关和 Python 保持一致：`memory_scope_id` 非空，且
`agent_memory_config.enable_long_term_mem` 为真或 `mem_variables` 非空。
每次输入提供 `user_id`；`conversation_id` 默认 `default_session`，
显式传入 Session 时使用 Session 的实际 ID。不同用户和 scope 分开检索、写入。

在 `BeforeInvoke` 时，`LLMAgentMemoryRail` 召回配置的变量，控制器将其渲染为 `sys_memory_variables` JSON 字符串；
长期记忆渲染为 `sys_long_term_memory`，最多检索 10 条画像/语义/情节记忆、
5 条历史摘要。模板可使用 `{{sys_long_term_memory}}`。
同一次 `invoke` 的初始规划和工具重规划共享本次召回与模板字段快照；下一次 `invoke` 按当前用户和输入重新召回。
检索失败返回空记忆；变量读取错误按 Python 的行为向上传递。

Controller 在所有最终回调执行并处理结果覆盖后，才提交后台写入任务，
写入用户问题与实际返回给调用方的最终回答；每次调用最多提交一次。
回调通过 force-finish 提前返回或替换结果时，也遵守这一约定。调用
`agent.wait_for_memory().await?` 可以等待写入完成并检查错误，适合退出程序前
或下一轮必须立即读到新记忆的场景。`stream` 会等记忆写入结束再结束迭代。
记忆写入失败记录日志，不覆盖正常回答。

## 专用 LLMAgentMemoryRail

`LLMAgent` 的记忆生命周期由 `LLMAgentMemoryRail` 承接。原来的
`agent.set_memory(engine)` 会自动安装该 Rail；也可以显式构造并注册：

```rust,ignore
use openjiuwen_core::agents::{BaseAgent, LLMAgentMemoryRail};

// engine 是已初始化的 Arc<LongTermMemory>，直接复用其存储和模型。
let rail = LLMAgentMemoryRail::new(engine.clone());
agent.register_rail(Box::new(rail.clone())).await?;
// 同步的专用入口也可使用：agent.set_memory_rail(rail.clone());

let result = agent.invoke(json!({
    "query": "我家在上海陆家嘴",
    "user_id": "user-1", "conversation_id": "conversation-1"
}), None).await?;
agent.wait_for_memory().await?;
```

生命周期为 `BeforeInvoke → 召回模板字段 → 模型/工具循环 → AfterInvoke → 最终结果覆盖处理 → 提交后台写入`。
同一轮工具重规划不再检索；下一次调用重新按当前 `user_id`、
配置的 `memory_scope_id` 和记忆开关召回。每次调用独立保存召回快照，
Rail 实例不缓存当前用户或全局记忆文本。消息写入使用实际 Session ID。

`LLMAgentMemoryRail` 同时从 `agents::LLMAgentMemoryRail` 和
`agents::rail::LLMAgentMemoryRail` 导出，只要求 `llm_agent` feature。
它与基于外部 `MemoryProvider` 的 `MemoryRail` 使用不同接口，
保留 LLMAgent 的变量/长期记忆模板字段、错误策略和后台写入约定。

一个 Controller 同时只激活一个专用记忆 Rail。再次注册或调用
`set_memory` / `set_memory_rail` 会替换当前 Rail，避免重复召回和写入。
`agent.memory()` 返回 `Option<&Arc<LongTermMemory>>`，未装配记忆或调用
`clear_memory()` 后为 `None`；装配后为 `Some`，指向该 Rail 的引擎。
Controller 的 `memory()` 也返回 `Option`，其中的 `LLMAgentMemory` 共享同一引擎。
调用 `agent.clear_memory()` 可停止后续自动召回和写入，不会删除存储内容；旧 Rail 的
待写任务和错误仍由 `agent.wait_for_memory()` 等待、报告。
`rail.clone()` 共享引擎和任务追踪器，调用方也能用
`rail.wait_for_memory().await?` 等待任务；错误在 barrier 报告后消费。

`LLMController` 同样默认不装配记忆；其 `set_memory()` 同时接受
`Arc<LongTermMemory>` 和已有的 `Arc<LLMAgentMemory>`，也支持
`set_memory_rail()` / `register_rail()`。使用 `clear_memory()` 卸载专用 Rail，
通过 `wait_for_memory()` 等待先前的后台写入；重新装配可恢复自动记忆。
Rail 的 clone 共享记忆和任务追踪器；卸载专用 Rail 应使用 `clear_memory()`，
不要把 clone 传给按对象地址识别的通用 `unregister_rail()`。

两处行为采用 Rust 的明确约定：流式记忆只写最终回答；Python 当前代码会拼接
带 `result_type=answer` 的推理和中间输出。工作流恢复为剩余任务生成新的
tool-call ID，并补齐中断批次的响应，保证后续 OpenAI/DeepSeek 请求中的调用与
结果一一对应。这些行为不与 Python 的输出逐字一致。

SQLite 保存消息和记忆内容；便捷构造器使用的向量后端虽然是进程内存，
但新 Agent 打开同一个 SQLite 文件时会从持久化载荷重建索引。跨会话和跨进程
都可以验证语义召回，前提是使用相同的 user、scope 和 embedding 配置。

## DeepSeek 示例和自验证

完整示例见 `crates/core/examples/llm_agent_memory.rs`。设置
`DEEPSEEK_API_KEY`（可选 `DEEPSEEK_API_BASE`、`DEEPSEEK_MODEL`），以及
`EMBEDDING_API_BASE`、`EMBEDDING_MODEL`、`EMBEDDING_DIMENSION`、
可选 `EMBEDDING_API_KEY`，运行：

```powershell
cargo run -p openjiuwen-core --example llm_agent_memory
```

DeepSeek 在示例中负责对话和记忆抽取，向量检索使用单独配置的 embedding 服务。
不要把 key 写入源码。

离线回归使用可控模型客户端，但经过真实 Agent、Controller、Session、工具、
SQLite 与 LongTermMemory 路径：

```powershell
cargo test -p openjiuwen-core --test llm_agent_parity
cargo test -p openjiuwen-core --lib llm_agent_memory
cargo test -p openjiuwen-core --lib llm_controller
```

仅启用本次 Agent/Memory 回归相关功能时，可运行同一套集成测试：

```powershell
cargo test -p openjiuwen-core --no-default-features --features llm_agent,tools-local,store-sqlite,workflow --test llm_agent_parity -j 1
```

测试覆盖默认无记忆运行、直接注入、通用 Rail 注册、Controller 的两种注入参数、
跨会话/SQLite 重开召回、用户隔离、工具循环快照、卸载/替换以及后台写入等待和错误。

真实 DeepSeek 测试默认忽略；设置环境变量后显式运行：

```powershell
cargo test -p openjiuwen-core --test llm_agent_parity deepseek -- --ignored --nocapture
```
