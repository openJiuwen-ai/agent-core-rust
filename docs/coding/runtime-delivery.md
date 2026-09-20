# A 独立实现：恢复运行时与接入说明

当前设计与缺口：[一期基线](../../../jiuwenswarm-rust-phase1-baseline-20260918.md)。本文保留运行/API说明，不作为全量等价签收；旧设计与阶段证据已归档。
这里记录可交付的 A 侧代码及适配边界，不代替 B/C 签收。

## 1. 入口和 ownership

- `openjiuwen_core::single_agent::runtime::react::ReactRuntime` 实现 `AgentRuntime`。一个 handle 绑定一个完整 `RunIdentity` / `WorkspaceBinding` / 权限集合。
- `ReactAgentFactory::create` 创建原生 `ReActAgent`，复用其模型 client、BeforeInvoke/BeforeModelCall/AfterModelCall、请求/响应回写和流式聚合。provider 配置留在 factory 内，不写 snapshot。
- durable 路径的工具执行由 `DurableToolExecutor` / `ToolGate` 管理。普通 ReAct 的旧工具循环和 durable gate 不能同时执行同一个调用；host 将 durable 工具控制配置到 gate。
- `HarnessBuilder` 用 `ToolCatalog`、`CapabilityProvider` 和 run-local rails 构造 `ReactHarnessFactory`；父子通过同一个 `HarnessRuntimeFactory` 接口绑定，且不会扩大 context allowlist。
- `profiles::coding::CodingProfile` 组合标准 coding 工具；memory tools 由 profile 注册，`MemoryRecallRailFactory` 为每次运行安装新的召回 callback。产品状态通过 `state_provider` 注入。
- `testing::ScriptedModel` 与 `FaultInjectingStore` 仅在 `test-support` feature 下提供，不模拟真实服务验收。

可运行消费者：`cargo run --locked -p openjiuwen-harness --features test-support --example durable_react`。
示例走模型→工具暂停→审批→工具结果→下一轮模型→Completed。

## 2. 持久化与恢复

`ExecutionSnapshot.react: Option<ReactPosition>` 是 additive v1 字段：旧 prepared-batch snapshot 没有该字段。
新字段记录模型轮次/重试次数、model-in-flight、batch-pending、输入去重/队列/消费位置、callback 状态和最终输出。
`messages` 保存当前有效历史；`product_state` 保存状态 provider 的结果；`compression` 记录最近一次预算压缩移除数。

每个推进操作 acquire 一次会话 lease，整个模型/工具循环保持 heartbeat，所有提交带 fencing。
同一 handle 的并发 start/resume/continue 返回 Conflict；另一 worker 不能越过存活 lease。
`input(identity, request_id, text)` 在当前 handle 上可以与模型或工具调用并发：独立持久化、同键同值幂等、同键异值 Conflict，最多保留 1024 个本轮输入。
输入在下一模型边界注入；若最后一次模型调用期间收到输入，本轮先转为 Queued 并继续，不提前发布 Completed。
运行中的命令必须路由到当前 owner handle，另一 worker 的 input 会因 lease 冲突被拒绝。

- `start`：接受字符串或 `{ "query": "..." }`，推进至暂停、恢复核验或终态；不会后台遗留未登记任务。
- `resume`：校验身份/工作区/权限/interrupt/request，审批先保存，再执行原调用。已完成的批次前缀不重放。
- `continue_run`：用于显式恢复安全位置。中断的模型请求可以重新请求；不确定工具必须进入 RecoveryRequired。
- `resolve_recovery`：只保存宿主已核验的决策，不执行工具；随后显式 `continue_run`。
- `snapshot`：只读；`stream(identity, after_sequence)` 返回 durable event 页，返回空数组表示当前没有新事件。它是 outbox 页而非 SSE；streaming 模式包含 model_delta / model_text_reset，文本在 RuntimeEvent.payload.text。旧事件缺 payload 可按 Null 读取。`config.streaming` 选择底层 provider 流式调用，并使用同一持久化路径。

模型响应及工具调用先保存，再保存工具 intent，最后执行并保存结果。任何提交失败都不发布可靠完成事件。
重复工具响应不会因模型重试而重跑；只对带结构化 retriable 的模型失败进行有界重试（默认最多 2 次，100ms 间隔），每次仍经过模型回调和预算。
OpenAI-compatible HTTP 408/429/5xx、连接/超时错误提供结构化分类；未知错误保守地不自动重试。HTTP 错误正文不进入错误快照。

同会话在 Completed 后可用新的 run ID 继续，保留消息和产品状态，重建当前 system prompt，移除旧召回附件。Failed/Cancelled 后新 run 使用新历史；需要恢复的副作用不会被新 start 跳过。
更换 workspace/agent/parent 需用独立 session。终结旧 run 的 snapshot/outbox 在新 run 提交时一起原子写入 `coding_run_history`，`SessionStore::load_run` 可读取；禁止复用历史 run identity。
当前 store 保留历史和 outbox；保留期限/清理由 C 的产品策略决定。

## 3. 取消和资源适配

模型请求由取消/deadline 的 select 直接停止；不会继续下一工具或模型调用。取消接口等待本地推进 future 退出。
`ContextualTool::cancel_and_wait(context, call_id)` / foundation Tool 的 `cancel_with_context` 是 B 的幂等 stop/join 接口，默认明确 Unsupported。`CoreToolAdapter` 负责转接。
工具取消最多等待 5 秒确认；已确认退出写 `tool_stopped`。仍保留 RecoveryRequired，因为“进程停止”不说明写操作是否已发生。
如果退出未确认，`ReactRuntime.cancel` 返回 RecoveryRequired 错误，子任务 scheduler 保留恢复状态，不虚报资源已释放。
lease 过期只限制存储写入，不能证明旧进程退出；宿主仍须核验旧 worker 和外部副作用。

`SubagentScheduler` 现可在运行期间接收 input；wait/list 不调用模型。运行中的重复 resume 返回 Conflict。
child 的最终 `ReactPosition.output` 在后代清理和资源释放成功后进入 registry，而不是丢失模型最终答案。旧 batch runtime 继续使用 completed tool results。
`finish_parent/shutdown` 是显式父结束/取消的生命周期入口，会关闭子树。正常服务重启可以先 `suspend_pending`：只分离无 in-flight intent 的 WaitingInput worker，join 后保留 checkpoint/interrupt/lease，活跃 worker 仍关闭并等待；宿主停资源、保存并校验 detach 证据后，通过 WorkspaceResources::restore_detached 与 reattach 恢复。未知/崩溃 worker 不能按此路径假定已停。C 已接线批准/input/close/父取消。

## 4. 完整请求预算与压缩

`RequestBudget` 使用现有 `context_engine::token::TokenCounter` 契约；计量点在所有 BeforeModelCall 回调之后，包含 system/rules、历史、工具调用及结果、召回附件、完整 tool schema、输出 reserve。
默认 `ByteTokenCounter` 按序列化 UTF-8 字节保守估算；**不是模型精确 tokenizer 或实际 usage**。`ReactRuntimeConfig::for_model("gpt-4", 8192, 1024)` / `BpeTokenCounter::for_model` 已提供真实 tiktoken BPE；未知模型明确 Unsupported，计量模型与配置不一致时拒绝发出超限请求，也可注入其他 provider 的 TokenCounter。BPE 精确计量编码后的文本 token，完整 wire messages/schema 另加显式 framing 余量；provider 隐藏模板和实际计费 usage 仍以响应为准。实际 provider usage 单独保存在 assistant metadata。
`tiktoken-rs` 固定为 0.6.0（MSRV 1.61，与当前 workspace 声明兼容）；API 来源：[tiktoken-rs](https://github.com/zurawiki/tiktoken-rs)。
输出 reserve 同时约束 per-call `max_tokens`，保留原始请求配置其他字段。

durable 路径只有这一处预算压缩：按完整旧工具交换/旧消息移除历史，保持最新用户输入、最新 assistant/tool 交换、所有 system/状态规则及召回 provenance。
不会将一个工具 call 与 result 拆开；不会把工具 schema 截断。保护内容自身超限时，在调用 provider 前明确 Failed。
它不使用额外的摘要模型，不在同一历史上再叠加 ordinary context processor。旧 ordinary ReAct/FullCompact 的独立入口和现有状态回归仍保留。
B 的大结果 offload、C 的实时 plan/todo/provider 数据通过既有端口接入；不能由字符上限或模型调用次数推断真实 token usage。

## 5. 记忆源目录协调

每次成功 journal revision 写入后，发布不可覆盖的 `<id>-<version>.revision.json`（metadata + content hash，不含正文），包括 tombstone。
`reconcile_directory(scope, max_entries, cancel)` 扫描专用源目录、验证路径/版本/hash/scope、按最新 revision 重建 SQLite 和向量缓存：

- 可在 SQLite 完全丢失后，仅用 Markdown + receipts 恢复当前版本和删除记录。
- 最新 Markdown 缺失但 receipt 存在时保留 pending，禁止退回旧 Markdown。删除记录无正文也能阻止旧版本复活。
- 外部内容/hash/metadata 冲突不覆盖源文件，调用者仍需显式 `import_markdown`；取消/embedding 失败保留可重建状态。
- 限制目录条目、单文件大小、单文档/检索 chunk 数；拒绝符号链接和来源路径伪装。
- MemoryRecallCallback 在每次运行召回前调用 `MemoryService::synchronize`；CodingMemory 实现目录协调，其他没有源目录的服务明确返回 Unsupported 后按其自身存储召回。

文件系统与 SQLite 仍不是一个事务。只有 SQLite 的备份不等于源目录备份；恢复时必须保留所有当前 sources/receipts/tombstone。若源文件及其删除/revision 记录都被外部同时删除，没有信息可推断曾经存在的最新版本。
旧目录没有 receipt 时可从存在的 Markdown 引导；不能证明已经丢失的最新旧版文件。

## 6. 验证与剩余外部条件

`bash scripts/check-coding.sh` 覆盖 harness/all-targets、bindings 编译、single-agent、context、checkpointer、LLM 和完整消费者例子；`.github/workflows/coding-runtime.yml` 提供 Linux CI 配置。新增代码的 rustfmt 由 check-coding-format.sh 按本轮文件列表执行，避免把整个仓库既有格式差异纳入此次修改。

`bash scripts/check-coding-live.sh` 先检查必需变量名，缺失退出 2，不输出凭据；配置齐全后执行 live model 和 embedding smoke。
`JIUWEN_MODEL_URL` 为 OpenAI-compatible base URL；`JIUWEN_MODEL_NAME` 为模型名；embedding URL 为完整 embeddings endpoint。详细结果见 implementation-status.md。

尚不能由 A 单独签收：G0 接口/限额及 provider 冻结、B 真实进程/worktree/LSP adapters、C profiles/产品状态/交互路由/事件保留、双仓库精确 SHA/PR/干净部署/Golden path，以及未配置的真实服务环境。本文不宣称这些联合项通过。

## 联合补遗：事件与 Rail 隔离

ReactRuntime 同一模型边界最多持久化 1 MiB 文本 / 4096 交付事件；超限、持久化失败不发布成功，实际 assistant 历史仍由最终响应写入。delta 不改变 invoke/stream 消息历史语义。所有 durable 操作以完整 RunIdentity 绑定 task scope，工具回写键为 scope+call_id；取消时 Drop 清理未消费 slots。历史验证见[联合记录归档](../../../archive/phase1-migration-pre-baseline-20260918/jiuwenswarm-rust/docs/coding/abc-remediation-status.md)，当前验收缺口见一期基线。
