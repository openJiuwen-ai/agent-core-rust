# single_agent

[返回 Python 绑定总览](../py.README.md)

源码：`crates/ffi/py/python/openjiuwen_py/single_agent/`（`react_agent.py`、`callbacks.py`、`types.py`、`__init__.py`），core 驱动桥 `crates/ffi/py/src/agent.rs`、`crates/ffi/py/src/rail_bridge.rs`。

**类型 / 函数**：

| 接口 | 说明 |
| --- | --- |
| `ReActAgent` / `ReActAgentConfig` / `AbilityManager` | 有状态 ReActAgent 门面（`configure` / `register_rail` / `unregister_rail` / `add_prompt_builder_section(name, content_or_none, priority=50)`（传 `None` 移除 section）/ `invoke` / `stream` / `ability_manager` / `prompt_builder` / `agent_callback_manager`） |
| [AgentRail](single_agent/agent_rail.md) | rail 基类与钩子 |
| [AgentCallbackManager](single_agent/agent_callback_manager.md) | 注册与派发 |
| [AgentCallbackContext](single_agent/agent_callback_context.md) | 回调上下文 |
| [rail 装饰器](single_agent/rail_decorator.md) | `rail(before=, after=, on_exception=)` |
| [AbortError](single_agent/abort_error.md) | 中止回调链的信号异常 |

**错误语义（与 openjiuwen 一致）**：钩子抛 `AbortError` → 中止回调链并重抛 `cause`（无 cause 时重抛自身）；其他异常记录日志后吞掉，后续钩子与 body 继续执行。

**core 驱动路径**：`openjiuwen_py._rust.CoreCallbackManager` 把 Python rail 注册进 core `AgentCallbackManager`（`register_rail` / `execute` / `clear` / `has_hooks` / `unregister_rail`），`execute(..., py_ctx=ctx)` 会把活的 Python ctx 放进 `AgentCallbackContext.invocation` 扩展槽，桥接层把同一个对象交给钩子，并在返回后同步 `extra`（合并）/ `inputs`（替换）/ `force_finish` / `retry`。

**规则**：async 钩子里只能调 async 入口（`await ...`）；同步 `*_sync` / `execute` / `RustModel.invoke` 会阻塞 caller loop，嵌套调用还会死锁（见 [AgentCallbackManager](single_agent/agent_callback_manager.md)）。

异步调用请用 `await CoreCallbackManager.execute_async(...)`：它在 Tokio 中派发并把当前 loop 绑定到本次调用，钩子协程因此回到**调用方**事件循环（`asyncio.Lock` / `httpx.AsyncClient` / `create_task` 才能用）；同步 `execute` 只在没有运行中事件循环时使用，否则钩子会落在临时循环上并发出 `RuntimeWarning`。

## 工具注册与清理

- `ReActAgentConfig` 接受 `model_client_config` 和 `model_config_obj` 字典，沿用 [Model 的配置规则](model/configs.md)。Python 的 `parallel_tool_calls` 默认值为 `True`，[Rust 端](../core/agents/agent.md#reactconfig)默认为 `false`。
- 可一次调用 `configure_model_client(provider, api_key, api_base, model_name)`，也可以按任意顺序调用 `configure_model_provider(provider, api_key, api_base)` 和 `configure_model(model_name)`。两种写法均更新 Core 使用的嵌套配置。分步方法保留超时、TLS 和请求参数。
- 修改配置后调用 `agent.configure(config)`。即使服务商、地址和密钥不变，更新嵌套的请求头、超时或采样参数也会让自动创建的模型在下一次调用时重建。`set_llm` 注入的模型遵循 [Core 的配置规则](../core/agents/agent.md#reactconfig)。
- 使用自定义客户端时，在构造 Agent 前注册 provider。自动创建模型时使用与 `Model` 相同的 Python 注册表。`agent.set_llm(model)` 优先使用显式配置的 Agent 模型名，未配置时沿用注入模型的 `model_name`。调用 `agent.set_llm(None)` 可恢复按配置创建模型。
- 切换服务或密钥会移除已有的常见认证头，如 `Authorization`、`Cookie` 和 `X-API-Key`。请为新服务重新设置这些请求头。使用自定义认证字段时，应核对实际转发的字段。配置的 `repr` 会隐藏密钥和常见敏感请求头，`model_dump()` 和 `to_wire()` 含有原始值。
- `AbilityManager(owner_id=None)` 管理实例内的工具。`add_ability(card, resource)` 返回 `AddAbilityResult(name, added, reason)`，布尔值等于 `added`。两张卡片不一致会抛出 `ValueError`。指定所有者时，注册将有状态工具的 ID 设为 `名称_所有者ID`，无状态工具保留原 ID。`qualify_tool_id(card, owner_id)` 只计算 ID。
- 首次注册返回 `added_tool`，同名同 ID 重新注册返回 `refreshed_tool`，同名不同 ID 返回 `duplicate_tool` 并保留已有工具。`await manager.list_tool_info(names=["lookup"])` 返回 [ToolInfo](tool/tool_card.md) 列表，也支持同步读取。
- `configure_parallel_tool_calls(parallel_tool_calls=False)` 关闭并行，兼容旧的 `parallel=`。`configure_custom_headers(custom_headers=...)` 替换请求头，不带参数时清除，也支持 `headers=`。`configure_context_processors(processors)` 接受处理器名称和配置的二元组列表。
- `llm_return_token_ids=True` 请求返回 token ID。`llm_logprobs=True` 启用对数概率并传入 `llm_top_logprobs`（0 到 20，默认 1）。具体输出取决于模型支持。
- `before_tool_call` 可将 `ctx.inputs.tool_args` 改写为参数字典。直接执行、`invoke` 和 `stream` 均使用改写后的参数。
- `register_rail` 初始化中途失败时会尝试调用 `uninit`。`await agent.close()` 停止接受新调用和 Rail 注册，清理工具并报告清理异常。再次调用可重试未完成的清理。
- `Session(session_id, envs, card, *, agent_id=..., parent_session_id=...)` 支持原有位置参数。`create_agent_session(session_id=None, envs=None, card=None, *, agent_id=None, parent_session_id=None)` 返回 `Session`。`get_agent_id()` 优先返回显式传入的 ID，其次取卡片 ID 或名称，未提供时返回 `None`。
- 旧写法 `create_agent_session("sid", "agent")` 仍将第二个字符串作为 Agent ID，并发出 `DeprecationWarning`。请改用 `create_agent_session("sid", agent_id="agent")`。需要字符串会话 ID 时可调用 `session.get_session_id()` 或使用原生的 `_rust.create_agent_session`。

## ReActAgent 运行期间的约束

- `invoke` 和 `stream` 共用 `agent_callback_manager` 的注册表。直接注册、注销或清空钩子会影响后续派发。管理 rail 附带的工具和生命周期时，请使用 Agent 的 `register_rail` 和 `unregister_rail`。
- 钩子可读取提示词快照。运行期间同步修改 Agent 配置或提示词、从回调递归调用同一 Agent 会抛出 `RuntimeError`。回调控制字段写回失败会向调用方报告。
- 并行执行时，访问同一资源的工具串行执行。显式 `resource_key` 优先，文件工具也可按归一化路径调度，详见 [ToolCard](tool/tool_card.md)。每次工具调用有独立的顶层 `extra` 字典，修改按模型给出的调用顺序合并。嵌套对象仍可共享。
- 提前退出流式迭代时请调用 `await stream.aclose()`。会话的提交时机见下文。
- `await agent.ability_manager.execute(ctx, calls)` 按调用顺序返回 `(原始结果, ToolMessage)` 列表。`before_tool_call` 请求 `force_finish` 时，返回值保留结束结果和调用 ID，后续分组不再执行。`after_tool_call` 可分别改写 `tool_result` 和 `tool_msg`。
- 可选的同步回调 `execute(..., on_tool_result=callback)` 在每次尝试开始时收到 `(tool_call, None)`，工具返回或抛错后收到不含原始内容的说明，回调链完成后收到最终的 `ToolMessage`。并发执行时用调用 ID 区分，取消时可能只收到前两项。
- `await agent.unregister_rail(rail)` 返回当前 Agent，支持链式调用。普通回答的 `invoke` 结果和流式终帧均包含 `termination_reason="text_termination"`。保留已有的结束原因及自定义业务载荷。
- `parallel_tool_calls` 和 `retain_tool_facts_on_abort` 接受布尔值及常见布尔字符串，`"false"` 会关闭对应选项。
- `max_iterations_hard_limit` 可设置正整数上限。`on_max_iterations` 默认 `"error"`，选择 `"return_observations"` 时错误结果带有已处理的工具观察，选择 `"final_answer"` 时模型可额外进行一次无工具请求。普通答案和迭代耗尽结果都以 `type="answer"` 结束流，检查 `payload.result_type` 及 `payload.termination_reason` 区分结果。
- 工具被拒绝或执行失败时，`on_tool_exception` 对 `tool_msg` 的改写会传给 `after_tool_call`。最终消息保留原始调用 ID。
- 在 `invoke` 和 `stream` 中，`on_tool_exception` 写入的 Python `tool_result` 对象可由 `after_tool_call` 直接读取。绑定逐项跳过无法转换为 JSON 的 `tool_msg.metadata` 字段。若回调移除已有消息或 `tool_msg.content` 无法转换，调用抛出 `ValueError`，原始异常不会作为工具消息发给模型。
- 执行异常的最终 `tool_result` 帧使用收尾后的消息。对 `payload.tool_result` 调用 `json.loads` 后，可从 `error` 读取该内容。重试的中间失败帧使用固定说明。请单独处理工具参数和正常返回值中的敏感信息，详见 [Core 流式结果规则](../core/agents/agent.md#reactconfig)。
- `execute`、`invoke` 和 `stream` 只在异常钩子明确调用 `ctx.request_retry()` 且请求仍有效时重试工具，最多重试 100 次。后续钩子可调用 `ctx.consume_retry_request()` 撤销请求。取消、主动拒绝、派发状态未知（`dispatch_unknown`）、结果转换失败和 Runner 完成事件失败均不重放工具。对可能产生副作用的操作，请先确认可以安全重试。
- 工具已经返回、结果转换失败时，`after_tool_call` 仍可读取原始结果和 `ctx.extra["openjiuwen.tool_stage"] == "result_conversion"`。调用方会收到转换异常，此时跳过 `on_tool_exception` 和自动重试。

模型收到的工具消息默认使用 `str(result)`。失败结果优先使用 `error`，带 `data.content` 的结果优先使用该内容。工具异常带有 `Tool execution error` 前缀，非法 JSON 的诊断包含原始参数。工具查找始终限制在当前 Agent 的注册表中。

## 会话、输出与恢复

- `Session` 和 `create_agent_session` 支持关键字参数 `stream_writer_manager`、`close_stream_on_post_run`、`source_metadata`、`parent_session_id`、`kv_cache_runtime` 和 `checkpointer`。默认关闭独立会话流。由宿主管理共享流时，传入 `close_stream_on_post_run=False`，并在消费完成后显式关闭。来源字段可通过 `get_source_metadata()` 获取副本。
- `session.checkpointer()` 返回会话绑定的后端。`await session.commit_interrupt()` 单独保存中断状态。未指定后端时，Python 会话、工厂和 `in_memory` 提供者共享绑定层的默认内存实例。显式传入的会话后端优先。Python 工厂的默认值设置只影响后续 Python 会话，Rust 宿主的默认配置保持不变。自定义 Python 后端的异步钩子接收绑定的原生会话句柄，需提供 `pre_agent_execute` 和 `post_agent_execute`，中断保存还需 `interrupt_agent_execute`。按步恢复接口转发到提供对应方法的后端，默认内存后端不记录持久化步骤。
- `bind_parent_session_id` 允许重复绑定同一父会话，改绑会抛出 `ValueError`。`get_cache_identity()` 返回缓存 ID 与父缓存 ID。传入缓存运行时后可等待 `prepare_kvc()`、`suspend_kvc()` 和 `release_kvc()`。这三个操作失败时返回 `False`，同一运行时只释放一次。

- `session.get_session_id()` 是检查点键。`ctx.inputs.conversation_id` 和系统模板 `{{conversation_id}}` 使用业务输入。每轮按字符串输入和 `memory_variables` 渲染身份提示词，其他提示段保持原文。`agent.system_prompt_builder` 和 `agent.prompt_builder` 指向同一对象。
- 当工厂的默认后端是自定义 Python 检查点时，具名自动会话在 `invoke` 和 `stream` 前执行恢复钩子，成功完成后提交一次。失败或取消时跳过提交。匿名会话不调用该后端。
- 未传 `Session` 时，非空白的 `conversation_id` 原样作为存储键，包括首尾空格。省略 ID 或只传空白字符会创建单轮匿名会话，使用独立的内存检查点。调用结束时释放 Agent 中的匿名上下文。需要多轮历史时请传入稳定的 ID 或显式会话。
- 两轮之间用 `agent.context_engine.get_context(session_id=sid)` 读取当前 Agent 的默认上下文，未加载时返回 `None`。编辑后执行 `await agent.context_engine.save_contexts(session)`。运行期间请使用回调的 `ctx.context`，直接访问 Agent 的上下文会抛出 `RuntimeError`。
- `await agent.context_engine.clear_context(session_id=sid)` 只清理进程内上下文。清理后旧句柄失效，复用相同 ID 也无法读写新会话。更改上下文配置导致引擎重建时，所有旧句柄失效。清理持久化历史需另行调用 `await CheckpointerFactory.get_checkpointer().release(sid)`。可用 `await store.session_exists(sid)` 查询检查点。独立的 `Checkpointer()` 拥有自己的内存存储。
- `await session.commit()` 提交状态并保持流可写，`await session.close_stream()` 只结束流。`await session.post_run()` 关闭独立会话流并提交，重复调用幂等。连续多轮可共享 ID 并每轮创建新会话，也可按顺序向 `agent.stream` 传入同一显式 `Session`。每轮成功后都会提交状态并关闭该轮流。
- 同一显式会话可顺序从 `stream` 切换到 `invoke`。上一轮关闭后，调用 `await session.pre_run(inputs)` 开始新一轮并恢复最近一次提交。请等待上一轮完成或关闭后再切换。
- 显式传入会话时，宿主在 `invoke` 前调用 `pre_run`，成功后调用 `post_run`，失败时可用 `close_stream` 避免提交暂存状态。自动创建会话的 `invoke` 及所有 `stream` 调用在成功时提交，失败时只关闭流。`before_invoke` 拒绝或取消时，跳过 `after_invoke`，输入不会自动写入检查点。获准执行后模型或工具中断时，Core 单独保存清理过的对话历史。
- `agent.stream(inputs, session=None, stream_modes=None)` 默认返回全部业务帧，可传入 `StreamMode`（别名 `BaseStreamMode`）或字符串列表筛选 `output`、`trace`、`custom`。帧为 `OutputSchema`，支持 `frame.payload` 和 `frame["payload"]`。独立消费 `session.stream_iterator()` 与 Agent 执行互斥。
- 请等待 `session.write_stream(data)`、`session.write_custom_stream(data)`、`CheckpointerFactory.create(config)` 以及检查点读写和生命周期方法。内置 `in_memory` 无需注册，其他提供者可显式注册或由 Runner 注册。同步调用可使用 `write_stream_sync`、`write_custom_stream_sync`、`RustSession`、`RustCheckpointer` 和 `RustCheckpointerFactory`。
- 工具重定向后，调度器重新检查目标工具的 `parallel_safe` 和 `resource_key`。独立资源的工具可在其他前置回调等待时执行。已启动的调用不会被重排，返回结果和历史按模型调用位置合并。
- 取消时 `after_invoke` 只派发一次。取消信号到达后，Core 最多等待 1 秒让该回调完成，尚未派发的 `on_invoke_completed` 会被跳过。设备操作仍由宿主管理。
- Python 模型抛出 `asyncio.CancelledError` 时，原异常会传回调用方，跳过 `on_model_exception`、重试和兜底。成功时 `on_invoke_completed` 收到 `InvokeInputs`，包含 `query` 与最终 `result`。若 `after_invoke` 请求停止，流式调用只发送修改后的最终业务帧，已交付的模型增量仍然可见。
- 并行组取消或主动停止后，排队工具不再派发。未使用的独占工具不会阻塞独立调用。中断清理按本轮边界处理消息，允许前置回调替换用户消息。
- Runner 启动或完成通知抛错、等待通知超时时，`on_tool_exception` 均可读取 `ctx.extra["openjiuwen.tool_stage"]` 与 `ctx.extra["openjiuwen.tool_dispatched"]`。启动通知对应 `runner_started` 和 `False`，完成通知对应 `runner_finished` 和 `True`。工具完成后，`execute`、`invoke` 和 `stream` 均拒绝因通知失败而重试该动作。
- `ReActAgentConfig.configure_kv_cache_affinity(enable_kv_cache_affinity=True)` 仅对声明支持亲和协议的 Python 客户端启用请求参数构造，默认关闭。通过 `session.config().get_env(key)` 读取会话环境。会话可用 `parent_session_id` 或 `KV_CACHE_AFFINITY_PARENT_SESSION_ID_ENV` 设置父标识，用 `KV_CACHE_AFFINITY_SESSION_ID_ENV` 覆盖缓存标识。缓存窗口释放未实现，单独启用 `enable_kv_cache_release` 会抛出 `NotImplementedError`。
- `Runner.resource_mgr` 与 `Runner.callback_framework` 可作为属性访问，也兼容原来的无参调用。通过 `await Runner.callback_framework.trigger(event, *args, **kwargs)` 派发 JSON 数据，已注册的同步回调接收包含 `_args` 的字典。受管 Python 工具通过 `_framework:tool_call_started`、`_framework:tool_call_finished` 和 `_framework:tool_call_error` 报告工具名称与 ID。受管工具协程被取消时（包括超时导致的取消），错误事件附带 `cancelled=True`，取消继续向上传播。工具实例保持 Agent 级隔离。
