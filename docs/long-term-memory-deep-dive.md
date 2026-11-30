# openJiuwen 长期记忆引擎：场景、触发时机与代码走读

> 读代码最怕的是「知道每个函数干什么，却不知道**谁在什么时候会走到这里**」。
> 本文反过来组织：先给场景和触发时机，再顺藤摸瓜进引擎内部——每一站都给出**入口调用链的代码位置**（`file:line`，基于 main@bdbda10，路径相对 `crates/core/src/`）。
> 情境故事里的人物（张三 / u_123 / app_x）贯穿全文，前后的记忆能对上。

---

## 第 0 章 触发地图：什么场景、什么时机、从哪进

| # | 场景 | 触发时机 | 入口调用链（→ = 调用） |
|---|---|---|---|
| 一 | 装配引擎 + 注册 rail | 应用启动，仅一次 | 应用代码 → `with_sqlite_store` → `agent.register_rail` |
| 二 | 聊完一轮，后台生成记忆 | **答案已返回用户之后**（InvokeCompleted） | ReAct 循环 → `commit_result` → `schedule_write` → `add_messages_full` |
| 三 | 说了句"谢谢" | 同上，但提取链中途短路 | 同上 → `has_key_information=false` 短路 |
| 四 | 重复说 / 改口 | 写入裁决阶段 | `add_messages_full` → `WriteManager` → `MemUpdateChecker` |
| 五 | 明说"把那条记忆改掉" | 提取链的显式指令分支 | `add_messages_full` → `Generator` → `semantic_validation` |
| 六 | 新一轮对话开场召回 | 用户发新消息、**模型调用之前** | ReAct 循环 BeforeInvoke → `recall`；BeforeModelCall → `inject_prompt` |
| 七 | workflow 图读写记忆 | 工作流引擎跑到 memory 节点 | `memory_write_comp` / `memory_retrieval_comp` 的 `invoke` |
| 八 | 运营翻账 / 租户删除 | 管理后台、合规操作 | 直接调引擎公开 API |
| 九 | 多实例 / 崩溃恢复 | 任何时候（保险机制） | 分布式锁 + 向量回灌，无显式入口 |

### 0.5 底图：一次 invoke 的完整流程（12 步）

后面每个场景都是这张底图的不同切面——**读和写不是两条路，是同一轮里的两段**。对着代码读时先在这里定位自己站在哪一步（以"带一轮工具调用"的通用形态列出）：

| 步 | 时机 | 发生什么 | 重点展开于 |
|---|---|---|---|
| 1 | invoke 开场 | `recover_context` 恢复会话历史 ＋ user 消息入 Context（`react_agent.rs:1131`） | 各场景顺带 |
| 2 | BeforeInvoke | **★① recall**：查记忆库（三路），结果拼成便签缓存（`react_agent_memory_rail.rs:195`）——库空则空手而归 | **场景六（读）** |
| 3 | 每轮模型调用前 | **★② inject_prompt**：删旧插新贴便签（`:229`）——无货则不贴 | **场景六（读）** |
| 4 | 模型调用 | LLM 看到系统提示＋便签＋Context；返回答案或 tool_calls | 场景二情境带过 |
| 5 | 工具轮 | 工具结果入 Context；📌 每轮 `save_contexts` 落 checkpointer（`:1391`） | 场景二顺带 |
| 6 | 终态 | 最终答案入 Context；📌 最后一次 `save_contexts`（`:1249`）；循环退出 | 场景二顺带 |
| 7 | InvokeCompleted | **★③ commit_result**：提取答案、防重 → spawn 后台（`:265` → `:163`），用户已拿到答案 | **场景二（写）** |
| 8 | 后台·锁内 | 分布式锁 → 原料 2 条落消息表（先取 history 再写本轮） | **场景二（写）** |
| 9 | 后台·提取 | LLM① Analyzer（变量/摘要/`has_key_information` 短路判定）→ LLM② Extractor（三类片段）→ 显式指令消歧 | 场景二 / 三 / 五 |
| 10 | 后台·裁决 | 相似检索（阈值 0.75）→ 快路径直写 或 `MemUpdateChecker` 三态 | **场景四** |
| 11 | 后台·落库 | AES 加密 → KV / 向量 / ids 清单 → 释放锁 | **场景二（写）** |
| 12 | drain（可选） | 等待后台全部收尾（`wait_for_memory`），默认不等待 | 场景二顺带 |

两个"不重点讲但真实存在"的点，每个场景开头的「本轮实际时序」都会列全：**写场景的那轮开头也读了**（库空所以没感觉）；**读场景的那轮结尾也启动了后台写入**（无新信息所以短路）。

---

## 场景一：应用启动——装配一个会记忆的 Agent

**情境**：开发者写 main。他要做两件事：把引擎装配起来（存储、模型、加密钥匙），再把引擎作为 rail 挂到 agent 上。这一步**只发生一次**，之后引擎常驻。

### 1.1 装配引擎（入口：`memory/long_term/mod.rs:511`）

最省事的路径是 `with_sqlite_store`——一个 SQLite 文件装下 KV + DB + 索引：

```rust
// mod.rs:545-563（节选）
let kv  = Arc::new(SqliteKVStore::new(path)?);            // KV：记忆 payload、变量、锁
let db  = Arc::new(SqliteDbStore::open(path)?);           // SQL：消息表、映射表
let index = Arc::new(SimpleMemoryIndex::new(
    kv.clone(), Arc::new(InMemoryVectorStore::new())));   // 索引 = KV + 进程内向量库
let mut memory = Self::new();
memory.set_memory_index(index.clone());                   // 索引是"注入"的（divergence 2）
memory.register_store(kv, Some(db), embedding.clone(), None).await?;
if let Some(embedding) = embedding {
    index.set_embedding_model(embedding);
    index.rehydrate_from_kv().await?;                     // ★ 向量库重启即失忆 → 从 KV 重建
}
memory.set_base_llm(llm);
```

`register_store`（`:605`）内部紧接着调 `set_config`（`:688`），一口气建出 8 个 manager。值得记住的三段：

```rust
// mod.rs:707-710 —— crypto_key 进 AES codec（空 key = 明文模式）
let codec: Arc<dyn StorageCodec> = Arc::new(AesStorageCodec::new(config.crypto_key.clone()));
memory_index.set_storage_codec(Arc::clone(&codec));

// mod.rs:765-771 —— fragment manager 一个，注册在三个类型键下
for name in [MemoryType::UserProfile.as_str(),
             MemoryType::EpisodicMemory.as_str(),
             MemoryType::SemanticMemory.as_str()] {
    managers.insert(name.to_string(), Arc::clone(&fragment_manager));
}

// mod.rs:791-801 —— 写 / 搜 / 提取 三件套
self.write_manager  = Some(Arc::new(WriteManager::new(managers.clone(), memory_index.clone())));
let search_manager = Arc::new(SearchManager::new(managers, memory_index));
self.generator     = Some(Arc::new(Generator::new(data_id_generator, Some(search_manager), ...)));
```

### 1.2 把记忆挂到 agent 上（入口：`react_agent.rs:2242`）

```rust
// 应用侧两行：
let rail = ReActAgentMemoryRail::new(Arc::new(engine))
    .with_config("app_x", AgentMemoryConfig::default());   // scope_id + 开关
agent.register_rail(Box::new(rail)).await?;
```

`register_rail` 的实现（`single_agent/react_agent.rs:2242-2256`）：

```rust
async fn register_rail(&mut self, mut rail: Box<dyn AgentRail>) -> Result<(), BaseError> {
    rail.init(self as &dyn AgentRef);                    // 生命周期钩子
    let tool_cards = rail.tools();                        // rail 可携带工具/提示段
    let tool_instances = rail.tool_instances();
    let prompt_sections = rail.prompt_sections();
    self.register_rail_resources(key, tool_cards, tool_instances, prompt_sections);
    self.callback_manager.register_rail(rail);           // ★ 进事件分发表
    Ok(())
}
```

rail 的工具会注册进 `ability_manager`（`register_rail_resources :1843-1882` 里 `ability_manager.add_tool(...)`）——这是场景六里 `ltm_search` 之类工具能被模型调到的原因。

**注册完成后，引擎处于"待命"状态**：没有任何后台线程（dreaming 那种调度器是另一个模块），一切动作都由下面场景中的事件驱动。

### 1.3 事件是怎么找到 rail 的：`fire_checked` 全链路（9 跳）

循环里的每一次 `ctx.fire_checked(...)` 都是敲一次钟。从「invoke 开始」到「查记忆库」的完整代码证据链——每跳都是 VSCode 里 Ctrl+点击 可达的位置：

```text
① react_agent.rs:1171        ctx.fire_checked(AgentCallbackEvent::BeforeInvoke, ...)
│                             ↑ 敲钟：循环开始处；事件枚举定义在 rail/mod.rs:73-88
② rail/mod.rs:402            fire_checked → :407 调 self.fire(event, firer)
③ rail/mod.rs:390-398        fire：ctx.event 盖章 → f.fire_callback_event(event, self)
│                             （firer = agent 持有的 callback_manager）
④ agent_callback_manager.rs:450-460  impl AgentCallbackFirer：
│                             fire_callback_event → Box::pin(self.execute(event, ctx))
⑤ agent_callback_manager.rs:318      execute：
│    ├ :332  ctx.set_event(event)      盖章（JNI rail 靠它对事件守卫）
│    ├ :354-370  收集条目：rails ＋ shared_rails ＋ 单事件 callbacks
│    ├ :375  按 priority 降序排序（同分按注册序，稳定排序）
│    └ :383  ★ rail.fire_mut(event, ctx).await    ← 真正叫到 rail 的那一行
⑥ react_agent_memory_rail.rs:309-321  记忆 rail 自己的 fire_mut：
│         match event {
│             BeforeInvoke    => self.recall(ctx).await?,       ← 它在这里接活
│             BeforeModelCall => self.inject_prompt(ctx),
│             InvokeCompleted => self.commit_result(ctx),
│             _ => {}
│         }
⑦ react_agent_memory_rail.rs:195      recall(ctx)——幂等检查（invocation 已有则 return）
⑧ react_agent_memory_rail.rs:366      自由函数 recall()：
│         :377 get_variables → :419 search_user_mem(num=10, threshold=0.3)
│         → :437 search_user_history_summary(num=5)    ← "查记忆库"就是这三行
⑨ memory/long_term/mod.rs:1367        LongTermMemory::search_user_mem：
          向量近邻 → KV 回读 → AES 解密 → 排序阈值截断（再往下 4 层，
          最终到 store/index/simple.rs:786 的 SimpleMemoryIndex::search）
```

**一个容易卡住的点**：对着代码找「记忆 rail 覆写了 `before_invoke`」会找不到——它覆写的是 **`fire_mut` 本身**（第⑥跳自己做 match，三个事件集中接活），而不是走 trait 默认路由（默认路由是 `fire_mut → fire_rail_event（rail/mod.rs:572 的 match）→ before_invoke 等 8 个钩子方法`）。两种写法等价：`MemoryRail` 走的是覆写 `before_model_call` / `after_invoke` 钩子的常规路线（`memory_rail.rs:255/:265`），`ReActAgentMemoryRail` 选择了集中覆写 `fire_mut`。另外 `fire` 与 `fire_checked` 的区别只在收尾（`rail/mod.rs:402-409`）：前者敲完钟把错误留在 `ctx.callback_error` 信箱里；后者取出来以 `Err` 上抛——所以循环里全用 `_checked` 配 `?`，一个 rail 失败立刻打断循环。

### 1.4 钩子总表：每个事件什么时机、记忆 rail 在哪接活

事件枚举全表（`rail/mod.rs:73-88` 的 `AgentCallbackEvent`，10 个变体）：

| 事件 | 时机 | 一般用途 | 记忆相关 rail 在哪接 |
|---|---|---|---|
| `BeforeInvoke` | invoke 开始，**每次 invoke 一次**（`:1171`） | 拦截/预取 | **★① recall**（`react_agent_memory_rail.rs:195`，查库拼便签）；MemoryRail 的 `ensure_initialized`（`memory_rail.rs:251`）；harness 的对账+召回（`memory_recall.rs:147`） |
| `BeforeModelCall` | **每次模型调用前**，含失败重试的每个 attempt（`:480`） | 改写发给模型的消息 | **★② inject_prompt**（`:229` 删旧插新）；MemoryRail 的 `prefetch_into_model_inputs`（`:89`，每次重新预取）；harness 的版本校验注入（`memory_recall.rs:289`） |
| `AfterModelCall` | 每次模型调用后（`:543`，成功失败都发） | 改写模型响应（`effective_model_response`） | —（记忆 rail 不用） |
| `OnModelException` | 模型调用抛错时（`:548`） | `request_retry` 决定是否重试 | — |
| `BeforeToolCall` | 每个工具调用前（`:1280`） | 改写工具参数（`effective_tool_call`） | —（记忆不干预工具） |
| `AfterToolCall` / `OnToolException` | 工具成功/失败后（`:1341-1347`） | 改写工具结果（`tool_msg_after_rails`） | — |
| `AfterInvoke` | invoke 结束，**finally 语义**，成功失败都发（`:1412`） | 改写最终结果（force-finish） | MemoryRail 的 `sync_after_invoke`（`:136`，回写+熔断） |
| `InvokeCompleted` | **终态已持久化之后**（会话版 `:1429`；durable 版先 `save("completed")` 再发，`runtime/react.rs:681-707`） | 收尾副作用 | **★③ commit_result**（`:265`，spawn 后台写记忆） |
| `BeforeTaskIteration` / `AfterTaskIteration` | runner/task-scheduler 循环的附加事件 | **`AgentRail` 无对应钩子**（分发到 no-op，`rail/mod.rs:587`） | — |

trait 侧的非事件成员（`rail/mod.rs:503-563`）：`priority()`（默认 50，高先跑——MemoryRail 用 75 抢跑）、`tools()` / `tool_instances()` / `prompt_sections()`（注册时贡献资源，MemoryRail 用它把 provider 工具挂进 agent）、`init` / `uninit`（装卸生命周期）、**`drain()`**（等后台收尾——`ReActAgentMemoryRail` 覆写为 `wait_for_memory`（`:114`），等后台写任务全部完成）。

### 1.5 怎么对着代码「看每个时刻发生了什么」

1. **沿链跳**：从 `react_agent.rs:1171` 开始 Ctrl+点击 `fire_checked` → `fire` → `execute` → `fire_mut`，两分钟走完 §1.3 的 9 跳（需要 rust-analyzer 索引完成）。
2. **跑示例看输出**：
   ```bash
   cargo run -p openjiuwen-core --example memory_react
   ```
   官方示例（`crates/core/examples/memory_react.rs`）用脚本模型完整演示「写入 → 下轮召回」，带断言和 `PASS:` 输出；加 `RUST_LOG=debug` 能看到引擎里满地的 `[memory] ...` 日志逐条打出。
3. **读测试当文档**：`rail/mod.rs:1132` 的 `fire_rail_event_dispatches_overridden_hooks_only`（只有覆写的钩子会执行）、`crates/core/tests/react_agent_memory_parity.rs`（记忆 rail 端到端契约）、`react_rail_durable.rs`（便签不落盘契约）——测试就是「每个时刻该发生什么」的可执行规格。

---

## 场景二：聊完一轮——记忆在后台"生成"（主场景）

**情境**：周三 15:03，用户 u_123 在 App X（scope_id=app_x）对 agent 说：**「我叫张三，是个后端工程师。帮我记住：我偏好深色主题的 IDE。」** Agent 调了一次工具，然后答：「好的张三，已记录。」——用户拿到答案了。**接下来发生的，用户完全看不见。**

### 2.0 本轮实际时序（对照底图 §0.5，全 12 步）

对着底图，张三这轮**实际发生**的是——注意读的两个环节（步 2、3）也真实跑了，只是没感觉：

| 步 | 本情境实际发生了什么 |
|---|---|
| 1 开场 | 新会话：恢复历史 = 空；user 消息入 Context |
| 2 ★① recall | **跑了**（`react_agent_memory_rail.rs:195`），但记忆库是空的 → 三路查询空手而归，`memory_prompt` 返回 `None` |
| 3 ★② 注入 | 每轮模型调用前都触发，但 prompt=None → **一张便签都没贴**（`:241` 空手 return） |
| 4-5 模型+工具 | LLM 返回 tool_call → 工具执行 → 结果入 Context；📌 每轮 `save_contexts` |
| 6 终态 | 最终答案入 Context，最后一次落盘 |
| 7 ★③ | InvokeCompleted → `commit_result` 提取答案 → spawn 后台 ← **用户此刻拿到答案** |
| 8-11 后台 | 锁 → 原料 2 条 → LLM① → LLM② → 快路径 → 落库 ← **本场景重点**（见 2.1-2.2） |
| 12 drain | 默认不等待（未被调用） |

**本场景重点展开 7-11（写路径）；步 2-3 的完整展开在场景六。** 故事刻意设在"第一天"——这里写入的「偏好深色主题」，正是场景六召回命中的那条，一写一读首尾呼应。

### 2.1 入口调用链：从循环终点到引擎（四跳，每跳都有代码）

**第 1 跳——ReAct 循环发出 `InvokeCompleted`。** 会话版循环在 finally 段触发（`react_agent.rs:1429`）：

```rust
// react_agent.rs:1412-1433（会话版 invoke 尾部）
ctx.fire_checked(AgentCallbackEvent::AfterInvoke, ...).await?;   // 先 AfterInvoke
let result = ...;
ctx.inputs["result"] = result.clone();
ctx.fire_checked(AgentCallbackEvent::InvokeCompleted, ...).await?;  // ★ 这里
Ok(result)
```

durable 版多一层讲究——**先持久化终态，再发完成事件**（`runtime/react.rs:685-707`）：

```rust
// react.rs:681-707（节选）—— save("completed") 是「接受边界」
s.state = RunState::Completed;
self.save(store.as_ref(), &mut s, "completed")?;      // 先落盘！
...
agent.durable_invoke_completed(&mut s, &accepted_output).await?;  // 再发 InvokeCompleted
self.save(store.as_ref(), &mut s, "completion_hook_completed")?;
```

注释明说：rail 可能在这个钩子里检查结果并要求继续，所以必须先提交终态。**这就是「什么时候触发」的精确答案：结果已被接受并持久化之后。**

**第 2 跳——rail 的 `commit_result`**（`single_agent/rail/react_agent_memory_rail.rs:265`）：

```rust
// react_agent_memory_rail.rs:265-290（节选）
fn commit_result(&self, ctx: &AgentCallbackContext<'_>) {
    let Some(invocation) = ctx.invocation.get::<ReActMemoryInvocation>(&self.state_key) else { return };
    let Some(result) = ctx.inputs.get("result") else { return };
    if !enabled(&invocation.scope_id, &invocation.config) { return; }        // scope 空 → 不写
    let Some(answer) = answer_text(result).filter(|text| !text.is_empty()) else { return };
    let mut started = invocation.write_started.lock().expect("...");
    if *started { return; }                                                    // 防重
    *started = true;
    invocation.rail.schedule_write(&invocation, Some(answer.to_owned()));     // → 第 3 跳
}
```

`answer_text`（`:349`）兼容三种结果形态（裸字符串 / `{result_type:"answer",output}` / `{type:"answer",payload:{output}}`）。

**第 3 跳——`schedule_write`：转后台，立刻返回**（`:163`）：

```rust
// react_agent_memory_rail.rs:171-187（节选）
let mut writes = self.inner.writes.lock().expect("memory writes lock");
writes.tasks.push(tokio::spawn(async move {          // ★ spawn！用户此刻已经拿到答案
    let result = write_messages(&engine, query.as_deref(), answer.as_deref(),
        &user_id, &scope_id, &session_id, &config).await;
    if let Err(error) = &result { log::error!("Add memory failed: {error}"); }
    result
}));
```

**第 4 跳——`write_messages` 挑出两条消息，进引擎**（`:459`）：

```rust
// react_agent_memory_rail.rs:471-489（节选）
let mut messages = Vec::with_capacity(2);
if let Some(query) = query.filter(|text| !text.is_empty()) {
    messages.push(memory_message("user", query));          // 用户问题
}
if let Some(response) = response.filter(|text| !text.is_empty()) {
    messages.push(memory_message("assistant", response));   // 最终答案
}
engine.add_messages_full(AddMessagesRequest {
    messages: &messages,
    gen_mem: true, gen_mem_with_history_msg_num: 2,         // 历史窗口 = 上一轮的 2 条
    ../* user_id / scope_id / session_id / config / timestamp */ ..
}).await.map(|_| ())
```

**注意：工具往返（assistant 的 tool_call、工具结果）在这一步就被丢掉了**——只挑 user query 和最终答案两条。工具执行细节对记忆不可见。

### 2.2 引擎内部：`add_messages_full`（`mod.rs:970`）逐站走读

```mermaid
sequenceDiagram
    autonumber
    participant Rail as rail 后台任务
    participant E as LongTermMemory
    participant Lock as DistributedLock
    participant DB as 消息表(SQLite)
    participant G as Generator
    participant LLM as LLM
    participant W as WriteManager

    Rail->>E: add_messages_full(2条消息)
    E->>E: T0 emit(MEMORY_ADDED)
    E->>E: T1 选模型(三级回退)+换嵌入
    E->>Lock: T2 上锁 user/u_123
    Lock->>DB: T3a 取历史(上一轮2条,不含本轮)
    Lock->>DB: T3b 本轮2条落库(+1ms/条)
    alt gen_mem=false
        E-->>Rail: T4 只存了消息,返回
    end
    Lock->>E: T5 check_messages(须含user)
    Lock->>G: T6 ①MemoryAnalyzer(LLM)
    G->>W: T7 变量直通+摘要(零LLM)
    alt has_key_information=false
        E-->>Rail: T8 短路返回(场景三)
    end
    Lock->>G: T9a ②Extractor(LLM)
    G->>W: T9b 广播给各manager
    W-->>Rail: AddMemResult(五组)
```

**T0——先发事件，再干活**（`mod.rs:974`）：

```rust
self.emit(MemoryEvent::Added, add_event_payload(&request)).await;
```

事件 sink 是注入的（`set_event_sink :574`），emit 不可失败——观察者不能打断写入。

**T1——选模型、换嵌入**（`:997-999`）：`get_scope_llm`（`:1718`）三级回退——**scope 配置的模型 → 引擎默认 → base_llm**；`apply_scope_embedding`（`:1661`）把该 scope 的嵌入模型装进索引（没有则用引擎的，再没有则保持原状）。

**T2——上锁**（`:1001`）。锁的实现（`common/distributed_lock.rs`）：

```rust
// distributed_lock.rs:38-43 + 74-93（节选）
const LOCK_TTL_SECS: u64 = 10;               // 崩溃时的死锁兜底：key 自动过期
const RETRY_DELAY: Duration = Duration::from_millis(10);
const LOCK_KEY_PREFIX: &str = "_lock/";

pub async fn acquire(&mut self) -> Result<(), BaseError> {
    let value = uuid::Uuid::new_v4().to_string();     // 我的身份
    loop {
        let acquired = self.store.exclusive_set(      // KV 的 CAS
            &self.lock_key, &RedisValue::String(value.clone()), Some(LOCK_TTL_SECS))?;
        if acquired { self.lock_value = Some(value); return Ok(()); }
        tokio::time::sleep(RETRY_DELAY).await;        // 抢不到：10ms 后再试
    }
}
```

锁粒度是 **`user/{user_id}`**：同一个用户全局串行（多实例部署也不怕并发提取互踩），不同用户互不阻塞。释放时只删自己写的值（`:107-115`）——TTL 过期后锁可能已易主，比对 UUID 防误删。

**T3——先取历史、再写本轮**（顺序是刻意的，`:1019-1051`）：

```rust
// :1019-1026 先取历史——此刻消息表里还没有本轮的
let history_messages = self.get_history_messages(
    request.user_id, request.scope_id,
    request.session_id, request.gen_mem_with_history_msg_num,   // rail 传 2
).await?;

// :1038-1050 再逐条写本轮，时间戳每条 +1ms（保证同批消息可排序）
for (index, message) in request.messages.iter().enumerate() {
    let msg_timestamp = timestamp + chrono::Duration::milliseconds(index as i64);
    msg_id = message_manager.add(&MessageAddRequest {
        content: Some(message.content_str()), role: Some(message.role.clone()),
        session_id: Some(request.session_id.to_string()), ../* user/scope/timestamp */
    }).await?;
}
```

时间线效果：第 N 轮 invoke 时，**history 恰好是第 N-1 轮的两条**。消息表按 session 隔离（提取上下文），记忆本体按 user×scope 跨 session 共享（召回）——一内一外。

**T4/T5——两个门卫**：`gen_mem=false` 只存消息不提取（`:1054`，调用方可控）；`check_messages`（`:1060`）要求批次**必须含 user 消息**，其余消息截断到 `input_msg_max_len`（默认 8192）。

**T6——第一次 LLM：MemoryAnalyzer**（`process/extract/memory_analyzer.rs:114`）。一次调用同时产出「变量 + 摘要 + 值不值得继续」：

```rust
// memory_analyzer.rs:169-189（节选）——prompt 变量表
let prompt_content = prompt_applier.apply("memory_analysis_prompt", &json!({
    "history": history,                          // "role: content\n" 逐条
    "conversation": conversation,
    "variables_define_template": variables_description_json,   // 调用方想要的变量表
    "forbidden_variables": forbidden_variables,   // 禁提名单（空则渲染 "None"）
    "user_profile_definition": …,                 // scope 定义的分类口径
    "semantic_memory_definition": …, "episodic_memory_definition": …,
}))?;

// 应答三件套（memory_analyzer.rs:76-89）
pub struct MemoryAnalyzerResult {
    pub has_key_information: bool,        // 值不值得跑第二次 LLM
    pub variables: Vec<VariableResult>,  // [{variable_key, variable_value}]
    pub summary: String,
}
```

张三这轮的应答大致是：`{has_key_information: true, variables: [name=张三, job=后端工程师], summary: "用户自我介绍并要求记录IDE主题偏好"}`。失败重试 3 次，耗尽返回全默认（不报错）。

**T7——变量与摘要，零额外 LLM**（`generation.rs:262-282`）：变量经 `process_extracted_data` 滤掉空值直通入桶（`enable_long_term_mem=false` 时这是唯一产物）；摘要生成 `SummaryUnit`。两者的落库在 T9b 由各自 manager 完成。

**T9a——第二次 LLM：Extractor**（`long_term_memory_extractor.rs:71`），只跑画像/语义/情景三类：

```rust
// long_term_memory_extractor.rs:109-123（节选）
let current_week = Self::build_time_context(timestamp);   // 周一~周日时间窗（情景 vs 语义的判据）
let prompt_content = prompt_applier.apply("fragment_memory_prompt", &json!({
    "conversation_time": timestamp,
    "input_messages": input_msg_str,          // 本轮 user 消息
    "reference_messages": reference_str,     // 历史+本轮全部
    "user_profile_definition": scope_config.user_profile_definition,
    "current_week": current_week, ..
}))?;
```

张三这轮的应答：`{"user_profile": ["用户偏好深色主题的IDE"], "has_explict_instruct": false}`。类别字符串经 `category_to_class`（`generation.rs:110`）映射到 `MemoryType`——模型编造的类别得 `None`，直接丢弃。

**T9b——WriteManager 广播**（`manage/index/write_manager.rs:66`）：

```rust
// write_manager.rs:75-91（节选）——注意它不分类，整包传给"每个不同的 manager"
for manager in self.unique_managers() {          // Arc::ptr_eq 去重，fragment 只跑一次
    let units = manager.add_memories(AddMemoriesRequest {
        memories: request.memories,             // 整个 map 原样传递，各 manager 自取自己的桶
        llm: request.llm,                        // 只有 fragment 裁决消费它
        ../* user_id, scope_id */
    }).await?;                                    // 第一个失败即中止
    result.extend(units);
}
```

Fragment manager 收到张三这一条，走**快路径**（单条新记忆 + 无相似旧记忆 → 直接写，`fragment_memory_manager.rs:420`）。什么时候不走快路径？——见场景四。

**全程计费**：这一轮共 **2 次 LLM**（分析 + 提取），外加 0~N 次裁决调用（场景四）和 0~M 次确认调用（场景五）。

---

## 场景三：用户说了句"谢谢"——什么都不会被记住

**情境**：一小时后张三回来说「谢谢！」。Agent 答完，后台照常进入 `add_messages_full`，但这次在 T6 之后：

```rust
// generation.rs:284-287 —— has_key_information 短路
if !memory_analyze_res.has_key_information {
    return Ok(all_memory_results);        // 变量、摘要已在桶里，但片段提取整个跳过
}
```

MemoryAnalyzer 对寒暄的应答是 `has_key_information=false`——**第二次 LLM 根本不会发起**，省一次调用。变量若也是空，则桶里只有一条摘要（若开了摘要开关），其余什么都不写。

另一个门卫在更前面：`enable_long_term_mem=false`（`generation.rs:269`）把记忆退化为纯变量存取。**「什么时候会触发什么」在提取链上是两级熔断：开关级 → 语义级。**

---

## 场景四：第二天又说了一遍 / 改口了——冗余与冲突的裁决

**情境 A（冗余）**：周四张三又说「我喜欢深色主题的 IDE」。提取链照常产出一条新片段「用户偏好深色主题的IDE」，进入 Fragment 四步裁决（`fragment_memory_manager.rs:371`）：

**Step 2——先搜相似的旧记忆**（`:261`）：

```rust
// fragment_memory_manager.rs:81 + 290-295（节选）
pub const UPDATE_CHECK_OLD_MEMORY_RELEVANCE_THRESHOLD: f64 = 0.75;

for result in search_results {                     // 用新记忆自身当查询，搜 top5
    if result_score > UPDATE_CHECK_OLD_MEMORY_RELEVANCE_THRESHOLD     // 严格 > 0.75
        && !old_memories.contains_key(result_id) {
        old_memories.insert(result_id.to_string(), result_content.to_string());
    }
}
```

昨天那条「用户偏好深色主题的IDE」相似度必然 >0.75，命中。**Step 3——交给 LLM 裁决**（`manage/update/mem_update_checker.rs:174`）：

```rust
// mem_update_checker.rs:186-197（节选）
let Some(model) = base_chat_model else {
    return Ok(all_add(new_memories));      // 兜底①：没模型 → 全部加（宁多勿丢）
};
let user_prompt = self.prompt_applier.apply("memory_update_check", &json!({
    "new_information": new_info_str,
    "old_information": old_info_str,
}))?;
```

模板三态（`prompts/memory_update_check.md:6-14`）：**冗余**（同一实体同一事实）→ 丢弃新的；**冲突**（同一实体、单一取值属性给了不同值）→ 加新删旧；**共存**（不同实体或不同属性）→ 都留。张三的情境 A 命中"冗余"：

```rust
// mem_update_checker.rs:301-331（节选）
match check_item.result {
    CheckResult::Redundant => continue,                 // 新记忆直接丢弃
    CheckResult::Conflicting => {
        action_items.push(MemoryActionItem { status: MemoryStatus::Add, .. });     // 加新的
        for (old_id, old_content) in &check_item.related_infos {
            if old_memories.contains_key(old_id) {      // 兜底③：只删真实存储的 id（防幻觉）
                action_items.push(MemoryActionItem {
                    id: old_id.clone(), status: MemoryStatus::Delete });           // 删旧的
            }
        }
    }
    CheckResult::None => /* 仅加新的 */,
}
```

**情境 B（冲突）**：周五张三说「我现在改用浅色主题了」。新片段与昨天的画像相似度 >0.75，LLM 判 `conflicting`（"主题偏好"是单一取值属性）→ **加新的「用户偏好浅色主题的IDE」，删旧的深色那条**。三条安全兜底：无 LLM 全 Add、解析失败重试 3 次后全 Add、只删确实存着的 id。

**快路径的分界**（`:420`）：**只有 1 条新记忆且搜不到任何相似旧记忆时**，直接写、零裁决 LLM——张三周三第一次说偏好时走的就是这条路。新用户的前几条记忆几乎不产生额外 LLM 开销。

---

## 场景五：用户明说"把之前那条改掉"——显式指令消歧

**情境**：张三说「**把之前那条深色主题的记录更新一下，改成浅色**」。这次 Extractor 的应答里多了显式指令块，提取链在 T9a 后拐进专门分支（`generation.rs:364`）：

```rust
// generation.rs:364-381 —— 上游拼写 has_explict_instruct 原样保留
if memory_dict.get("has_explicit_instruct").and_then(Value::as_bool).unwrap_or(false) {
    let instruct_memories = memory_dict.get("instruct_memories");
    memory_units.extend(
        self.handle_memory_with_instruct(&memory_operation_params, instruct_memories).await?,
    );
}
```

`process_memory_operations`（`:586`）的流程：**指令里说"哪条"（old_mem="之前那条深色主题"）→ 引擎自己搜库找候选 → LLM 逐条确认 → 确认后才生成 Update/Delete 单元**：

```rust
// generation.rs:609-648（节选）
let mut params = SearchParams::new(user_id, scope_id, old_mem);   // 用指令描述当查询
params.top_k = 1;                                                 // 只要最像的 1 条
let mut search_data = search_manager.search(&params).await?.unwrap_or_default();
sort_by_score_desc(&mut search_data);
let obtained_mem: Vec<&Value> = search_data.first().into_iter().collect();

let mem_ids = self.semantic_validation(&obtained_mem, old_mem,
    memory_operation_params.base_chat_model).await?;             // → LLM 确认
```

`semantic_validation`（`:679`）的判定非常朴素：

```rust
// generation.rs:721-728
let response = base_chat_model.invoke_default(&model_input, None).await?;
let answer = response.content_str().to_uppercase();
if answer.contains("CORRECT") && !answer.contains("WRONG") {
    ret_ids.push((mem_id.to_string(), mem.to_string()));   // 模型承认"指令说的就是这条"
}
```

确认后的单元带 `OperationType::Update`（或 `Delete`），回到主写入流：Update 单元在 Fragment **Step 1 就地更新**（`get_new_mem_units_and_update_memories :224-231`，直接 `update_memories` 覆盖）；Delete 单元集中删除（`:232-234`）。**消歧失败（LLM 不认）则该指令整体跳过**——宁可不改，不改错条。

---

## 场景六：第二天、新会话开场——记忆被召回

**情境**：周六早上，张三开了**新会话**（session 换了）问：「我上次说我喜欢什么主题来着？」——记忆本体按 user×scope 存，跟 session 无关，所以照样记得。

### 6.0 本轮实际时序（对照底图 §0.5，全 12 步）

| 步 | 本情境实际发生了什么 |
|---|---|
| 1 开场 | 新会话：恢复历史 = 空；user 消息入 Context |
| 2 ★① recall | **三路全部命中**：变量 2 条（KV 直读）＋ 画像 1 条（score 0.81）＋ 摘要 1 条 → 拼成便签缓存 |
| 3 ★② 注入 | 每轮模型调用前删旧插新——发给 LLM 的请求里多一条 system 便签（`rail_transient`，不落盘） |
| 4 模型 | 带着便签作答：一轮直接给最终答案「你上次说你偏好深色主题的 IDE」（无需工具） |
| 5 | 无工具轮，跳过 |
| 6 终态 | 最终答案入 Context；📌 `save_contexts` 落盘（本轮 2 条：user ＋ 答案） |
| 7 ★③ | InvokeCompleted → **后台照常启动**（写路径的机器每次终态都会转，与读无关） |
| 8-9 后台提取 | 锁内落原料 2 条 → LLM① 判定 `has_key_information=false`（「我上次说什么」是**白问、无新信息**）→ **步 9 第二次 LLM 起全部短路**（见场景三） |
| 10-11 | 未到达（已短路） |
| 12 drain | 默认不等待 |

**本场景重点展开步 2-3（读路径）；步 7-11 的完整展开在场景二。** 一次 invoke 的读与写就是这样拼在同一轮里的：这里读出了场景二写入的「偏好深色主题」，而本轮结尾的后台写入因为无新信息而短路——**读和写各有各的节奏，互不干扰**。

### 6.1 入口调用链：两个时机、两段代码

**时机①——BeforeInvoke（每次 invoke 一次）**，循环开头（`react_agent.rs:1171`）→ rail 的 `recall`（`react_agent_memory_rail.rs:195`）：

```rust
// react_agent_memory_rail.rs:195-227（节选）
async fn recall(&self, ctx: &mut AgentCallbackContext<'_>) -> Result<(), BaseError> {
    if ctx.invocation.get::<ReActMemoryInvocation>(&self.state_key).is_some() {
        return Ok(());                        // 幂等：一次 invoke 只召回一次
    }
    let config = self.effective_config();
    let fields = recall(self.engine(), &query, &user_id, &self.scope_id, &config).await?;
    // fields → prompt 存进 invocation 状态，等时机②取用
    ctx.invocation.insert(self.state_key.clone(), invocation);
}
```

recall 内部（`:366`）按开关分三路调引擎：

```rust
// react_agent_memory_rail.rs:419-455（节选）
if config.enable_user_profile || config.enable_semantic_memory || config.enable_episodic_memory {
    let fragments = engine.search_user_mem(MemorySearchRequest {
        query, num: 10, user_id, scope_id, threshold: 0.3,     // 写死的默认值
    }).await?;
}
if config.enable_summary_memory {
    let summaries = engine.search_user_history_summary(MemorySearchRequest {
        query, num: 5, user_id, scope_id, threshold: 0.3,
    }).await?;
}
```

**时机②——BeforeModelCall（每轮模型调用都发）**，在 `railed_model_call` 里（`react_agent.rs:480`）→ rail 的 `inject_prompt`（`react_agent_memory_rail.rs:229`）：

```rust
// react_agent_memory_rail.rs:234-262（节选）
messages.retain(|message| {                       // ① 先删上一轮注入的旧消息
    message.get("metadata").and_then(|m| m.get(ATTACHMENT_KEY))
        .and_then(Value::as_str) != Some(self.scope_id.as_str())
});
let message = BaseMessage {
    role: "system".into(),
    content: Value::String(prompt.clone()),      // ② 插入召回拼好的 prompt
    metadata: Some(serde_json::json!({
        ATTACHMENT_KEY: self.scope_id, "rail_transient": true,   // ★ 标记
    })),
};
messages.insert(insert_at, message);             // 插在第一条非 system 消息之前
```

`rail_transient` 标记的下游效果（`react_agent.rs:507-514`）：上下文压缩时这些消息被剔除出持久化列表——**记忆注入只存在于发给 LLM 的请求副本里，永远不进检查点**。查库时你会发现消息表/检查点里从没有「以下是长期记忆」这句话。

### 6.2 读取链四层展开（以 `search_user_mem` 为例）

**第 1 层：引擎门面**（`mod.rs:1367`）——发事件、换嵌入、组参数：

```rust
// mod.rs:1371-1394（节选）
self.emit(MemoryEvent::SearchStarted, ...).await;
self.apply_scope_embedding(request.scope_id).await;   // 换该 scope 的嵌入模型
let mut params = SearchParams::new(request.user_id, request.scope_id, request.query);
params.top_k = request.num;  params.threshold = request.threshold;
params.search_type = Some(self.fragment_type.clone());  // [user_profile, episodic, semantic]
```

**第 2 层：SearchManager**（`search_manager.rs:157`）——验证、按拥有者分组、合并、阈值、截断：

```rust
// search_manager.rs:226-233 —— 合并后的统一处理
if result.len() as i64 > top_k { sort_by_score_desc(&mut result); }   // 超了才排
result.retain(|item| item["score"].as_f64().unwrap_or(0.0) >= threshold);
truncate_like_python_slice(&mut result, top_k);
```

fragment manager 注册在三个键下，但 `group_by_manager` 保证**每个 manager 只被调一次、带着它拥有的全部类型**。

**第 3 层：FragmentMemoryManager::search**（`fragment_memory_manager.rs:563`）——转调索引。

**第 4 层：SimpleMemoryIndex::search**（`store/index/simple.rs:786`）——真正干活的地方：

```rust
// simple.rs:795-802 —— 无嵌入模型：log + 空（搜索不报错，写入才报错）
let Some(embedding) = self.embedding_model() else {
    log::error!("[memory] Simple memory index: embedding model not initialized, \
                 search returns nothing (scope {scope_id})");
    return Ok(Vec::new());
};
let query_vector = embedding.embed_query(request.query).await?;

// simple.rs:813-843 —— 逐 mem_type 查向量 collection（名 = uid_{user}_gid_{scope}_mtype_{type}）
let hits = self.vector.search(VectorSearchRequest {
    collection_name: &collection,
    query_vector: &query_vector, vector_field: "embedding", top_k, ..
}).await?;

// simple.rs:848-864 —— 向量只给 id+分数，正文回读 KV + 解密
let values = self.kv.mget(&key_refs)?;
for (mem_id, raw) in hit_ids.iter().zip(values.iter()) {
    let mut data = parse_kv_data(&read_kv_value(raw)?)?;
    Self::decode_payload(codec.as_ref(), &mut data)?;      // ← AES 解密
    results.push((Self::kv_data_to_memory_doc(&data, mem_id), score));
}
```

张三的查询「我上次说我喜欢什么主题来着？」嵌入后与「用户偏好深色主题的IDE」（若未删）或「用户偏好浅色主题的IDE」（若已改口）余弦最近，score≈0.8 > 0.3 → 命中。**变量**是另一条不走向量的路：`get_variables`（`mod.rs:1324`）→ `variable_manager.rs:150` 具名精确 get / 前缀遍历，AES 解码。

---

## 场景七：workflow 图也用同一引擎（第二消费面）

**情境**：有人不用 rail，而是在工作流里画了两个节点：`memory_write` / `memory_retrieval`。**触发时机完全由图引擎决定**——跑到该节点才执行，而不是聊完一轮自动触发。

入口（`workflow/components/resource/memory_write_comp.rs`，组件在 `:104` 持 `Arc<dyn LongTermMemory>`，来自节点配置注入）：

```rust
// memory_write_comp.rs:244-269（节选）—— invoke_impl：图节点执行体
async fn invoke_impl(&self, ...) -> ... {
    // 校验 messages 非空后：
    self.config.memory.add_messages(AddMessagesRequest {
        messages, agent_config, user_id, scope_id, session_id,
        timestamp, gen_mem, gen_mem_with_history_msg_num,
    }).await?;                                    // 注意：契约 trait 版 add_messages 返回 ()
    Ok(json!({"success": true}))
}
```

`memory_retrieval_comp.rs:227` 同构：双路搜索（`search_user_mem` + `search_user_history_summary`）→ 输出 `{fragment_memory_results, summary_results}`。两个组件消费的是**共享契约 trait**（`memory/long_term_memory_contract.rs:262`），引擎是该 trait 的实现方之一——组件永远不知道背后是哪个引擎。

---

## 场景八：运营翻账与合规删除

**情境**：运营在管理后台问「这个 scope 下都记了些什么」；合规要求删除某租户全部记忆。

- **翻账**：`get_user_mem_by_page`（`mod.rs:1512`）——分页直读索引（不走向量）：`SearchManager::list_user_mem`（`search_manager.rs:243`）→ `list_memories`（`simple.rs:893`：读全量 id 清单 → mget → 解密 → 类型过滤 → 排序分页）。`user_mem_total_num`（`:1490`）数画像条数。
- **按租户删除**：`delete_mem_by_scope`（`mod.rs:931`）——先经 scope_user_mapping 枚举该 scope 的**所有 user**，逐个拿锁调 `delete_mem_by_user_id`，最后删映射表。**触发时机：管理员操作，与对话流程无关。**

---

## 场景九：多实例与崩溃——两道永远在线的保险

- **用户级锁**（场景二 T2）：多实例部署下，两个 pod 同时为张三跑提取也不会互踩——第二个实例自旋等待。TTL 10s 保证持锁者崩溃后锁自动释放。
- **向量回灌**（场景一 `rehydrate_from_kv`，`simple.rs:240-306`）：向量库是进程内的，重启即丢。启动时从 KV 分批（100 条/批）重读 payload、重新 embed、先 delete 再 add（幂等）。**触发时机：每次 `with_sqlite_store` 启动。**
- 还有一个隐性消费面：`OpenJiuwenMemoryProvider`（`memory/external/openjiuwen_memory_provider.rs:210`）把整个引擎包装成 `MemoryProvider`，`prefetch`（`:470`）走同样的双路搜索、`sync_turn`（`:541`）走 `add_messages_full`——被 `MemoryRail`（外部后端形态的 rail，`single_agent/rail/memory_rail.rs`）驱动，时机与场景六同构。

---

## 附录

### A. 数据模型速查

| 名 | 定义处 | 备注 |
|---|---|---|
| `MemoryType`（6 值） | `long_term_memory_contract.rs:96` | wire 名 snake_case，全链路分发主键 |
| `FragmentMemoryUnit` | `memory_unit.rs:88` | 画像/语义/情景共用，带 `operation_type` |
| `VariableUnit` | `memory_unit.rs:115` | 无 mem_id，键值对形态 |
| `SummaryUnit` | `memory_unit.rs:152` | 会话摘要 |
| `MemInfo` / `MemResult` | `long_term_memory_contract.rs:135/161` | 搜索结果对外货币 |
| `AddMemResult`（五组） | `mod.rs:261` | `add_messages_full` 的完整应答 |

### B. 存储布局速查

| 存什么 | 在哪 | 键/表 |
|---|---|---|
| 片段/摘要正文（AES） | KV | `UMD/{user}/{scope}/{mem_id}` |
| id 清单（24 字符/条拼接） | KV | `UMD/{user}/{scope}/[type/]ids` |
| 变量（AES） | KV | `user_var/{user}/{scope}/{name}`（另有 session_var 前缀） |
| scope 配置（API key 加密） | KV | `memory_scope_config/{scope}` |
| 分布式锁 | KV | `_lock/user/{user_id}`（TTL 10s） |
| 向量 | Vector | collection `uid_{user}_gid_{scope}_mtype_{type}` |
| 原始消息（AES content 列） | SQLite | `user_message` 表 |
| scope↔user 登记 | SQLite / KV | `scope_user_mapping` 表 / `scope_user_mapping/{scope}/{user}` |
| mem_id 生成 | `data_id_manager.rs:62` | 48bit 毫秒 + 3B 随机 + 3B 用户 hash = 24 hex |

### C. 与 Python 上游的关键差异（mod.rs 头注 18 条的精华）

单例→普通 struct（调用方构造）；反射注册索引→`set_memory_index` 注入；装饰器事件→注入 sink 显式 emit；`msg.content[:N]` 原地截断→返回新 Vec；上游 `migration/` 整体砍掉（D11）。三条安全语义原样保留：加密失败原文落库、解密失败返回密文、裁决失败宁多勿丢。

### D. 死代码

`user_mem_store.rs` / `semantic_store.rs`（共 1500 行）是旧架构兼容保留物，**全仓零生产调用方**（grep 零命中 + 文件头自述），读代码可跳过。`memory_meta_manager.rs` 是唯一存活的 migration 遗物（schema 版本簿记，被 SqlMessageStore 消费）。

### E. 验证命令

```bash
cargo test -p openjiuwen-core memory::long_term::               # 引擎单元测试
cargo test -p openjiuwen-core --test react_agent_memory_parity  # rail 端到端契约
cargo test -p openjiuwen-core --test react_rail_durable         # transient 不落盘契约
cargo test -p openjiuwen-core --test arch_memory_layers         # 分层门禁（改码后必跑）
```

### F. 关键技术全链路代码索引（对着代码走读用）

#### F.1 Embedding 全链路：谁在哪一步把文本变成向量

| 环节 | 代码位置 | 说明 |
|---|---|---|
| trait 定义 | `store/embedding/mod.rs:70` | `pub trait Embedding`，两个方法：`embed_query :72`（单条，查询用）/ `embed_documents :75`（批量，写入用） |
| 默认实现 | `store/embedding/openai_compatible.rs:129` | `OpenAiCompatibleEmbedding`，`impl Embedding :372`（query `:375` / documents `:387`），OpenAI 兼容接口的 HTTP 调用 |
| 装配注入 | `memory/long_term/mod.rs:558-559` | `with_sqlite_store` 里 `index.set_embedding_model(embedding)`——嵌入模型长在**索引**上，不是引擎上 |
| 引擎级兜底 | `mod.rs:454/:1661` | `base_embed` 字段；`apply_scope_embedding`：scope 的 → 引擎的 → 保持原状 |
| scope 级工厂 | `mod.rs:250/:1678` | `ScopeEmbeddingFactory`（注入 seam，对应上游 `APIEmbedding(config=…)`）；`get_scope_embedding_model :1678` 带缓存 |
| **写入侧调用** | `store/index/simple.rs:657` | `add_memories` 内 `embedding.embed_documents(&texts, None)`——每类型一批（分组见 F.2） |
| 建 collection | `simple.rs:662 → :496` | `ensure_collection(名, 维度)`——维度取自**第一条向量的长度**（`:661`），即嵌入模型决定 schema |
| **查询侧调用** | `simple.rs:802` | `search` 内 `embedding.embed_query(request.query)`——写/读用同一模型，向量空间才一致 |
| 回灌重算 | `simple.rs:278` | `rehydrate_from_kv` 里**重新** `embed_documents`——重启后向量全量重算，**没有缓存**（lite 引擎才有 embedding_cache 表）；幂等靠先 `delete_docs_by_ids :289` 再 `add_docs :297` |

对读代码的提示：嵌入模型由 `SimpleMemoryIndex` 内部 `Mutex<Option<Arc<dyn Embedding>>>` 持有（`simple.rs:202`），`embedding_model() :310` 克隆出来用——**锁不跨 await**。

#### F.2 三仓库同步写入：`SimpleMemoryIndex::add_memories` 逐步行号（`simple.rs:616-690`）

| 行 | 做什么 |
|---|---|
| `:623` | 空批直接返回 |
| `:630-639` | 按 `mem_type` 分组（**保持首次出现顺序**——决定 collection 创建先后，可观测行为） |
| `:641-642` | 克隆嵌入模型与 codec（内锁不跨 await） |
| `:649-654` | 无嵌入模型 → **报错**（写入严格；对照搜索侧 `:795-801` 是 log+返回空的宽松口径） |
| `:657` | `embed_documents` 批量嵌入本组文本 |
| `:661-664` | 首条向量定维度，`ensure_collection` 建向量 collection |
| `:667-672` | zip 组装 `{"id": …, "embedding": …}` → `vector.add_docs` **向量入库**（仓库二） |
| `:675` | `kv_mem_key(user, scope, id)` 拼 `UMD/…` 键 |
| `:676` | `memory_doc_to_kv_data`：六个命名键（id/user_id/scope_id/mem/mem_type/timestamp）+ 其余进 fields |
| `:680-682` | **只对 `mem` 字段过 codec**——id/类型/时间戳/清单保持**明文**（路由 `mem_type_from_index` 和 `parse_all_ids` 需要读它们，`simple.rs:677-679` 注释明说） |
| `:684-687` | serde 序列化 → `kv.set` **正文入库**（仓库一） |
| `:688` | `add_id_to_tracking`（`:383-404`）：全量清单 + 分类型清单各追加一笔、去重后再写（**目录页**，仓库一的另一半） |

#### F.3 嵌入模型的"两用一点"

- **写**用 `embed_documents`（批量、一次一组同类型文本）；
- **查**用 `embed_query`（单条问题）；
- **不**用的地方：变量（不走向量）、`get_by_id`/`list_memories`（按 id/清单直读）。
- 唯一一致性要求：**全集群同一款嵌入模型**——两处调用共用 `set_embedding_model` 装进索引的那一个，换模型=全部向量作废（回灌时按新模型重算，相似度才自洽）。

#### F.4 裁决输入的细节（`mem_update_checker.rs`）

- `format_input :123-128`：新旧记忆行序进 prompt 前会**反转**（`IndexMap` 保序，是上游继承的可观测行为，改序会改变模型裁决倾向）；
- `check :174-188`：无模型 → `all_add` 全部加（宁多勿丢的入口）；重试 `DEFAULT_RETRIES=3`（`:111`）后解析仍失败 → 同样全加（`:267-268`）；
- 三态映射 `:301-331`：冗余丢新 / 冲突加新删旧（**只删 `old_memories` 里真实存在的 id**，防幻觉）/ 共存仅加新。

#### F.5 与其他文档的分工

本文档（deep-dive）= 引擎内部；`docs/memory-architecture.md` = 五引擎全景；两份 PPT（`memory-system-overview.html` 知识地图 / `memory-module-features.html` 功能讲解）= 讲给别人的场合。
