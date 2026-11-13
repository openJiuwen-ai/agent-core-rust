# jiuwen-core 记忆系统详解（v3）

> 目标读者：要读懂「记忆怎么存、怎么管、怎么读、**在 agent 每轮循环里怎么被具体使用**」的工程师。
> 代码位置以 `path:line` 标注（行号基于 main@bdbda10（!59 react-agent-memory-rail 合并），可能少量漂移；路径不会变）。
> 未注明仓库前缀的路径均相对 `crates/core/src/`。

---

# 第一部分：概览（先建立全局图景）

## 1.1 一句话总结

这个仓的记忆 = **第 2 层 `crate::memory` 下的五个互相独立的引擎**（长期记忆 / 文件式编码记忆 / 知识图谱 / 外部后端 / 空闲整理），底下靠**第 1 层 `crate::store` 的存储面**落盘，上面通过**四条接入门面**进入 agent 运行时——其中最核心的一条是 **single_agent 的 rail 挂钩**：记忆在 ReAct 循环的固定生命周期点被召回、注入、回写。

## 1.2 全景图

```mermaid
flowchart TB
    subgraph CONSUMERS["接入门面（谁在用记忆）"]
        RAIL["single_agent/rail<br/>ReActAgentMemoryRail → long_term 引擎<br/>MemoryRail → 任意 MemoryProvider"]
        WF["workflow/components<br/>memory_write_comp / memory_retrieval_comp"]
        HARN["harness<br/>MemoryRecallRail + CodingMemory 服务（lite 宿主）"]
    end

    subgraph ENGINES["crate::memory（第 2 层）五个独立引擎"]
        LT["long_term 长期记忆<br/>LLM 提取五类记忆"]
        LITE["lite 文件式编码记忆<br/>记忆 = .md 文件"]
        GR["graph 知识图谱<br/>实体-关系-事件"]
        EXT["external 可插拔后端<br/>MemoryProvider 统一面"]
        DREAM["dreaming 空闲整理调度"]
    end

    subgraph STORE["crate::store（第 1 层）存储面"]
        S["kv / db / message / vector<br/>index(SimpleMemoryIndex)<br/>embedding / reranker"]
    end

    RAIL --> LT
    WF --> LT
    HARN --> LITE
    EXT --> LT
    DREAM -.调用方注入.-> LT
    LT --> S
    LITE --> LITEDB["自建 memory.db<br/>（rusqlite，不经 store 面）"]
```

**分层规则**（本仓最硬约束，`.claude/rules/jiuwen-core-openjiuwen-core-structure-rules.md`）：`memory` 是第 2 层，与 `session` / `context` 同层互不引用；只能向下用 `{tools, models, store} + common`。改记忆代码后跑 `cargo test -p openjiuwen-core --test arch_memory_layers` 验证。

**易混点**：`crate::memory`（本文主角）≠ `src/jiuwen-memory/`（外部 git 子模块，无关，不读不写）。

## 1.3 五引擎速查

| 引擎 | 目录 | feature 刀 | 存储 | 谁在用 |
|---|---|---|---|---|
| long_term | `memory/long_term/` | `memory-longterm` | KV+向量+SQLite（AES-256-GCM 加密） | ReAct rail、workflow 组件、OpenJiuwenMemoryProvider |
| lite | `memory/lite/` | `memory-lite` | `.md` 文件本体 + `memory.db` 索引 | harness CodingMemory、工具层 |
| graph | `memory/graph/` | `memory-graph` | MemoryGraphStore（注入面） | **crate 内零消费方**（孤岛） |
| external | `memory/external/` | `memory-external` | 各后端自定 | MemoryRail、harness |
| dreaming | `memory/dreaming/` | `memory-dreaming` | 无（纯调度器） | 调用方注入 sweep |

设备档：`l0`（128MB）**不带任何 memory**；`l1` 带 longterm+external；默认 `full` 全量。

---

# 第二部分：agent 架构与 ReAct 循环解剖

要理解记忆怎么用，必须先精确知道 ReAct 循环在哪些点埋了钩子。

## 2.1 运行时角色

- **`ReActAgent`**（`single_agent/react_agent.rs`）：agent 本体。持模型（`Model`）、工具分发（`ability_manager` / `tool_dispatch`）、上下文引擎（`context_engine`，负责会话历史持久化）、**`callback_manager`（rail 注册表）**。
- **`ReactRuntime`**（`single_agent/runtime/react.rs:142`）：durable 版运行时——把循环状态做成 `ExecutionSnapshot` 存进 `SessionStore`，进程崩了可恢复（`continue_run`）。
- **rail**（`single_agent/rail/mod.rs:503` 的 `trait AgentRail`）：挂在循环上的生命周期钩子集，默认全 no-op，实现方只覆写关心的钩子。`fire_rail_event`（`rail/mod.rs:572`）把事件映射到 trait 方法。

## 2.2 循环主体（会话版，`react_loop_invoke_scoped`，react_agent.rs:1121）

这是「一次 invoke」的完整骨架。**记忆 rail 的三个钩子插在标注 ★ 的位置**：

```text
recover_context（从 checkpointer 恢复会话历史）           react_agent.rs:1131
add user 消息入上下文                                     :1133
构建 AgentCallbackContext（invocation.query/conversation_id）:1155-1168
fire BeforeInvoke                                 ★①     :1171   ← 记忆召回（每次 invoke 一次）
若 rail 请求 force-finish → 直接短路出结果               :1178

for iteration in 0..max_iterations                        :1182
│  inject_pending_steering（rail 排队的转向指令注入）      :1191
│  call_model（railed 版，见 2.3）
│  │   fire BeforeModelCall                       ★②     :480    ← 记忆注入（每轮模型调用都发）
│  │   budget.fit：上下文超预算时压缩；
│  │     ⚠ metadata.rail_transient=true 的消息被剔除出持久化历史 :507-514
│  │   LLM.invoke / stream                        :529-539
│  │   fire AfterModelCall（rail 可改写响应）             :543
│  若 force-finish → break                                 :1209
│  assistant 消息（含 tool_calls）入上下文                 :1229
│
│  if 无 tool_calls（模型给出最终答案）                    :1241
│  │   save_contexts（整段对话落 checkpointer）           :1249-1257
│  │   break
│
│  for 每个工具调用                                        :1274
│  │   fire BeforeToolCall（rail 可改参数 effective_tool_call）:1280-1293
│  │   dispatch.execute（真正执行工具）                    :1315-1322
│  │   fire AfterToolCall / OnToolException（rail 可改结果）:1341-1355
│  │   tool 消息入上下文                                   :1363-1376
│
│  save_contexts（每轮工具后持久化 → 中断可从上轮恢复）     :1391-1399

fire AfterInvoke（finally 语义；rail 可用 force-finish 改结果）:1412
fire InvokeCompleted                              ★③     :1429   ← 记忆异步回写（终态后一次）
返回 result
```

**要点**：

- ★①②③ 就是记忆参与循环的全部入口。**工具调用本身没有记忆钩子**——记忆不直接干预工具执行，除非记忆以「工具」形态注册（见 MemoryRail 的 `tools()`）。
- `save("completed")` / `save_contexts` 是**接受边界**：durable 版里 `InvokeCompleted` 只在终态已持久化**之后**才发（`runtime/react.rs:681-707` 注释明说：rail 可能在此检查候选结果并要求继续，所以必须先落盘再发完成事件）。
- durable 版（`ReactRuntime::drive`，`runtime/react.rs:347`）把同一循环改成状态机：每轮开头检查 `RunState`/取消/迭代上限，工具批执行挪到 `DurableToolExecutor::continue_queued`，模型步进是 `durable_model_step`（`react_agent.rs:963`，内部同样走 `railed_model_call`，钩子点位不变）。

## 2.3 railed 模型调用（`railed_model_call`，react_agent.rs:464）

每次模型调用被包成「重试环」，这决定了 ★② 的触发频率：

```mermaid
flowchart TB
    A["attempt 循环（重试时 OnModelException 后再来）"] --> B["fire BeforeModelCall ★②<br/>（每次 attempt 都发）"]
    B --> C{"rail 请求 force-finish?"}
    C -->|是| D["fire AfterModelCall → 返回 None（跳过）"]
    C -->|否| E["effective_model_inputs<br/>（读 rail 改写后的消息/工具）"]
    E --> F["budget.fit 上下文压缩<br/>⚠ 剔除 rail_transient 消息"]
    F --> G["llm.invoke / invoke_with_config"]
    G -->|成功| H["stash_model_response<br/>fire AfterModelCall<br/>（rail 可改写响应）"]
    G -->|失败| I["fire OnModelException<br/>rail 可请求 retry → 下一 attempt"]
```

`rail_transient` 机制（`react_agent.rs:507-514`）：压缩后写回 `ctx.extra["coding.compacted_messages"]` 的消息列表会**过滤掉 `metadata.rail_transient == true` 的消息**——记忆注入的 system 消息打这个标记，意味着它「只在本次模型调用中存在」，不进入压缩后的持久历史、不落 checkpointer、下轮重新注入。

---

# 第三部分：记忆在每轮 loop 里的具体用法（核心章节）

两条记忆 rail，行为模型不同，对照着看最清楚：

| | `ReActAgentMemoryRail` | `MemoryRail` |
|---|---|---|
| 位置 | `single_agent/rail/react_agent_memory_rail.rs:32` | `single_agent/rail/memory_rail.rs:32` |
| 背后 | `Arc<LongTermMemory>`（long_term 引擎本体） | `Arc<dyn MemoryProvider>`（任意外部后端） |
| 召回时机 | **BeforeInvoke 一次**（结果缓存在 invocation 状态） | **每次 BeforeModelCall 都重新 prefetch** |
| 召回方式 | 引擎 API 直调（变量+向量双路） | provider.prefetch（60s 超时） |
| 注入形态 | system 消息（标记 `openjiuwen_react_memory`+`rail_transient`） | `<memory-context>` system 消息（标记 provider 名） |
| 回写时机 | InvokeCompleted 后 **tokio::spawn 后台写**（不阻塞返回） | AfterInvoke 同步 sync_turn（带熔断器） |
| 额外能力 | — | 把 provider 工具注册进 agent、贡献 prompt section |

## 3.1 ReActAgentMemoryRail 逐阶段拆解

### ★① BeforeInvoke → recall()（`react_agent_memory_rail.rs:195`）

```text
recall(ctx):
  1. 幂等检查：invocation 状态里已有 ReActMemoryInvocation → 直接返回
     （一次 invoke 只召回一次；重试/下一轮迭代不会重复查）
  2. 取 query、user_id（从 query_payload.user_id）、conversation_id
  3. 按配置开关分三路调引擎（:366 recall 函数）：
     a. mem_variables 非空 → engine.get_variables(All) → 过滤出配置的变量
        → keywords["sys_memory_variables"]
     b. enable_long_term_mem → search_user_mem(query, num=10, threshold=0.3)
        → 过滤出画像/语义/情景片段内容
     c. enable_summary_memory → search_user_history_summary(query, num=5, 0.3)
        → 摘要内容
  4. 拼 prompt（:334 memory_prompt）：
     "以下是与当前问题相关的长期记忆，请仅在相关时参考：\n{变量JSON}\n用户画像记忆：..."
  5. 存入 invocation 状态（state_key = "react-memory:{自增id}"），等 ★② 取用
```

注意失败语义：`recall_contents` 出错只 `log::error!` 并返回空（`:395-401`）——**记忆检索失败不打断 agent 回答**。

### ★② BeforeModelCall → inject_prompt()（`:229`，每轮模型调用都执行）

```text
inject_prompt(ctx):
  1. 从 invocation 状态取 ReActMemoryInvocation（没有 → 本轮不注入）
  2. messages.retain(...) 删掉上一轮注入的旧消息
     （判定：metadata.openjiuwen_react_memory == 本 rail 的 scope_id）  :234-240
  3. 新建 system 消息：
     content = recall 拼好的 prompt
     metadata = { openjiuwen_react_memory: scope_id, rail_transient: true }
  4. 插入位置：第一条非 system 消息之前（系统提示之后、对话之前）      :255-262
```

**「删旧插新」+「transient」的组合拳**就是记忆在多轮循环里的存在方式：

- 第 1 轮模型调用：注入记忆 M(query₁)
- 模型要工具 → 工具结果入上下文 → 第 2 轮模型调用：删掉 M(query₁)，注入 M(query₁)（**同一份**，因为 recall 缓存在 invocation 级；除非 query 变了——steering 注入新 user 消息时 recall 不重跑，仍用 invoke 开始时的召回）
- 上下文压缩（budget.fit）时，transient 消息被剔除——**记忆永不挤占持久化预算**
- 会话落 checkpointer 时同样不带记忆消息——**下一轮 invoke 重新召回**，永远基于最新记忆库

### ★③ InvokeCompleted → commit_result()（`:265`，终态持久化后一次）

```text
commit_result(ctx):
  1. 取 invocation 状态；ctx.inputs.result 里提取答案文本
     （answer_text :349 兼容三种结果形态：裸字符串 / {result_type:"answer",output} /
       {type:"answer",payload:{output}}）
  2. enabled 检查（scope_id 非空 且 开了长期记忆或有变量）
  3. write_started 原子防重（一个 invocation 只写一次）
  4. schedule_write（:163）：
     - 先 reap_finished_writes()：收割已结束的后台任务（错误记入 MemoryWrites.error）
     - tokio::spawn(write_messages(...))：把 [user(query), assistant(answer)]
       两条消息交给引擎 → engine.add_messages_full(gen_mem=true,
       gen_mem_with_history_msg_num=2)（走第四部分的完整提取链）
     - 注册 waker：drain 时可被唤醒
```

**答案先回给用户，记忆提取（要调 LLM）在后台跑**——这是刻意的性能设计。需要持久化保证的场景（如「答完必须落记忆再返回」）由 `drain()` 兜底（`:114 wait_for_memory`：持有 barrier 锁 → poll_fn 轮询所有 JoinHandle → 全部收尾或首个错误返回）。`AgentRail::drain` 是 trait 钩子（`rail/mod.rs:551`），执行器在 invoke 收尾时调用。

### 完整多轮时序图

```mermaid
sequenceDiagram
    autonumber
    participant U as 用户
    participant RT as ReActAgent循环
    participant MR as ReActAgentMemoryRail
    participant LTM as LongTermMemory引擎
    participant LLM as LLM
    participant T as 工具

    U->>RT: invoke("帮我记住我喜欢深色模式")
    RT->>MR: ★① BeforeInvoke
    MR->>LTM: get_variables + search_user_mem(10,0.3) + search_summary(5,0.3)
    LTM-->>MR: 相关记忆（本次可能为空）
    Note over MR: prompt 缓存进 invocation 状态

    rect rgb(240,248,255)
        Note over RT: 第 1 轮 iteration=0
        RT->>MR: ★② BeforeModelCall
        MR->>RT: 删旧注入→插 system 消息(rail_transient)<br/>「以下是相关长期记忆…」
        RT->>LLM: 消息+工具schema
        LLM-->>RT: tool_call(memory_write...)
        RT->>T: 执行工具
        T-->>RT: 结果
        RT->>RT: save_contexts(每轮工具后持久化)
    end

    rect rgb(240,255,240)
        Note over RT: 第 2 轮 iteration=1
        RT->>MR: ★② BeforeModelCall（再发一次）
        MR->>RT: 删旧插新（同一份 prompt）
        RT->>LLM: 消息+工具schema
        LLM-->>RT: 最终答案文本
        RT->>RT: save("completed") 持久化终态
    end

    RT->>MR: ★③ InvokeCompleted
    Note over MR: answer 提取 + write_started 防重
    MR->>MR: tokio::spawn 后台任务
    RT-->>U: 返回答案（不等记忆写入）
    Note over MR,LTM: 后台: add_messages_full<br/>LLM 提取→变量/画像/语义/情景/摘要→落库
    opt drain 被调用时
        RT->>MR: drain()
        MR-->>RT: 等待全部后台写收尾
    end
```

## 3.2 MemoryRail（外部 provider 版）逐阶段拆解（`memory_rail.rs`）

### 生命周期贡献（注册时，非循环内）

- `priority() = 75`（`:206`，先于默认 50 的 rail 跑）
- `tools()` / `tool_instances()`（`:212/:220`）：provider 的 `get_tool_schemas()` 逐个转成 `MemoryTool`（`:181`，invoke 时转调 `provider.handle_tool_call`）——**记忆变成 agent 可调用的工具**（如 `ltm_search`、`external_memory_search`）
- `prompt_sections()`（`:236`）：`system_prompt_block()` 进系统提示（如「你有外部记忆工具，相关时主动查询」）

### 循环内钩子

```text
BeforeInvoke  → ensure_initialized（:80，provider.initialize 一次）
BeforeModelCall → before_model_call（:255）→ prefetch_into_model_inputs（:89）：
    1. 删掉旧的 PREFETCH_MARKER 消息（:93-98）
    2. last_user_text(inputs.messages) 取最后一条 user 消息作 query
    3. provider.prefetch(query)（60s 超时，失败静默跳过）
    4. 非空 → 插入 system 消息：
       "<memory-context>\n[System note: recalled memory context ...]\n{内容}\n</memory-context>"
       metadata 带 {PREFETCH_MARKER: true, provider 名}
    5. 经 rail_writeback::stash_inputs 写回（rails 收 &ctx，需显式回写）
AfterInvoke   → after_invoke（:265）→ sync_after_invoke（:136）：
    1. query 和 assistant 答案都非空才回写
    2. 熔断器：连续 3 次失败 → 冷却期内直接跳过，恢复成功后清零
    3. provider.sync_turn(user_msg, assistant_msg)（60s 超时）
uninit        → spawn provider.shutdown()
```

与 ReActAgentMemoryRail 的**关键差异**：prefetch 是**每次模型调用都重新执行**（没有 invocation 级缓存）——因为外部 provider 语义就是「每轮取最新上下文」，且 query 取的是**当前消息列表的最后一条 user 消息**（多轮中可能变化）。

## 3.3 harness 的 MemoryRecallRail（lite 引擎宿主侧，第三种形态）

`crates/harness/src/rails/memory_recall.rs`，挂在 harness 装配的 agent 上，服务 lite/编码记忆：

```text
BeforeInvoke → prepare（:147）：
    service.synchronize(scope)（:160，先对账：扫 .md 与 .revision.json、增量索引）
    service.recall(RecallRequest)（:165）→ 结果存 ctx.extra["coding.memory.recall"]
BeforeModelCall → before_model（:289）：
    对每个召回 source 调 service.read(scope, id)（:311）按版本校验
    （文件被外部改过 → 标 Stale 不注入）
    附件以 coding_memory_attachment 标记插在最后一条 user 消息前（:368-374）
    超长时二分截断到 max_chars（:186-235）
```

特色：**先对账再召回**（.md 是人可编辑的，版本可能漂移）+ **版本校验后注入**（过期不注入）。

## 3.4 全程走读实例：一次真实对话里，什么被记录、何时被记录

> 用一个具体到每条消息的例子，把前文的机制「演」一遍。
> 所有行为均对应前文代码位置；标 📌 的是**落盘点**（有数据真正写进存储）。

### 3.4.0 设定

```text
agent    = ReActAgent + ReActAgentMemoryRail(scope_id="app_x", 全开关：变量/画像/语义/情景/摘要)
engine   = LongTermMemory::with_sqlite_store("app_x.db", llm, embedding)   // 本地栈
user_id  = "u_123"，session_id = "s_001"
业务工具  = save_preference(key, value)   ← 注意：这是普通业务工具，与记忆系统无关
```

### 3.4.1 第 1 轮 invoke：「我叫张三，是个后端工程师。帮我记住：我偏好深色主题的 IDE。」

```mermaid
sequenceDiagram
    autonumber
    participant U as 用户
    participant Loop as ReAct循环
    participant Rail as MemoryRail
    participant LLM as LLM
    participant Tool as save_preference
    participant CP as 检查点<br/>(checkpointer)
    participant BG as 后台写任务<br/>(tokio::spawn)
    participant MEM as 记忆库<br/>(KV+向量+SQLite)

    U->>Loop: invoke("我叫张三，…帮我记住：我偏好深色主题的 IDE")
    Loop->>Rail: ★① BeforeInvoke → recall()
    Rail->>MEM: search_user_mem(10,0.3) + get_variables
    MEM-->>Rail: 空（新用户，库是空的）
    Note over Rail: prompt=None 缓存进 invocation 状态

    rect rgb(240,248,255)
        Note over Loop: iteration 0
        Loop->>Rail: ★② BeforeModelCall → inject_prompt()
        Note over Rail: 无可注入（prompt=None），跳过
        Loop->>LLM: [system提示, user问题] + 工具schema
        LLM-->>Loop: assistant(content="", tool_calls=[{save_preference, {key:"ide_theme", value:"dark"}}])
        Loop->>Tool: BeforeToolCall（无记忆钩子）→ 执行
        Tool-->>Loop: {"success":true,"key":"ide_theme","value":"dark"}
        Note over Loop: assistant(tool_call) + tool结果 入上下文
        📌 Loop->>CP: save_contexts<br/>落:[user问题, assistant(tool_call), tool结果]<br/>（react_agent.rs:1391，每轮工具后都落）
    end

    rect rgb(240,255,240)
        Note over Loop: iteration 1
        Loop->>Rail: ★② BeforeModelCall（再发，仍无注入）
        Loop->>LLM: [system, user, assistant(tool_call), tool结果]
        LLM-->>Loop: "好的张三，已记录：你偏好深色主题的 IDE。"（无tool_calls）
        📌 Loop->>CP: save_contexts 终态落盘<br/>（:1249，含最终答案）
    end

    Loop->>Rail: ★③ InvokeCompleted → commit_result()
    Rail->>BG: spawn 后台写（write_started 防重）
    Loop-->>U: 返回答案 ←←← 用户此刻拿到结果，不等记忆！

    Note over BG,MEM: ═══ 以下全部在后台，用户已经走了 ═══
    BG->>MEM: 加锁 user/u_123（DistributedLock）
    BG->>MEM: get_history_messages(session=s_001, num=2) → 空（第一次）
    📌 BG->>MEM: 消息表落 2 条：user问题 + assistant答案<br/>（各差1ms，mod.rs:1038-1051）
    Note over BG: ── 提取链（要调 LLM）──
    BG->>LLM: ①MemoryAnalyzer(memory_analysis_prompt)<br/>输入=本轮2条+历史0条
    LLM-->>BG: {has_key_information:true,<br/>variables:[name=张三, job=后端工程师],<br/>summary:"用户自我介绍并要求记录IDE主题偏好"}
    BG->>LLM: ②Extractor(fragment_memory_prompt, 含时间窗)
    LLM-->>BG: user_profile类:["用户偏好深色主题的IDE"]，无显式指令
    Note over BG: ── 写入裁决 ──
    BG->>MEM: FragmentManager: 新记忆1条→搜相似top5→无>0.75<br/>→快路径直接写（零额外LLM）
    📌 BG->>MEM: KV:UMD/u_123/app_x/{mem_id}=AES("用户偏好深色主题的IDE")<br/>向量:uid_u_123_gid_app_x_mtype_user_profile<br/>ids清单更新
    📌 BG->>MEM: VariableManager:AES写 user_var/u_123/app_x/name=张三<br/>user_var/.../job=后端工程师
    BG->>MEM: 释放锁 → AddMemResult
```

### 3.4.2 「谁、在什么时候、记录了什么」总表

一次 invoke 中的每条消息 × 三个记录者（✅=记录，❌=不记录）：

| 消息 | 会话检查点（聊天记录） | 记忆消息表（提取原料） | 记忆本体（KV+向量） |
|---|---|---|---|
| user「我叫张三…」 | ✅ 每轮工具后 + 终态（:1391/:1249） | ✅ InvokeCompleted 后台、锁内（:1038） | — （经提取转化） |
| assistant(tool_call) | ✅ 同上（:1229 入上下文） | ❌ **不进**（write_messages 只挑 query+answer 两条，:471-477） | ❌ |
| tool 结果 `{"success":true,…}` | ✅ 同上（:1363） | ❌ **不进** | ❌ |
| 记忆注入的 system 消息 | ❌ `rail_transient`，不落盘 | ❌ | ❌ |
| assistant 最终答案 | ✅ 终态落盘 | ✅ 第二条 message | — （经提取转化） |
| 提取产物（变量/画像/摘要） | — | — | ✅ 后台锁内落库 |

**落盘时刻轴**（一次 invoke 共 6 个点）：

```text
T0  BeforeInvoke            记忆召回（只读，不落盘）
T1  每轮工具执行完           📌 save_contexts → 检查点（含 user/assistant(tool)/tool，不含 transient）
T2  终态（拿到无tool_calls的回答）📌 save_contexts / save("completed") → 检查点补上最终答案
T3  InvokeCompleted          spawn 后台任务，立即返回用户
T4  后台·锁内               📌 消息表 2 条 → ①LLM → ②LLM → 裁决 → 📌 KV+向量落库
T5  drain()（若被调用）      等待 T4 收尾（wait_for_memory）
```

**两个关键澄清**：

1. **「发给模型的」≠「落盘的」**。inject_prompt 改写的是 `ctx.inputs` 里的消息副本（`durable_model_step :982` 从 snapshot **clone** 出来塞进 ctx 的），budget 压缩时 `rail_transient` 消息再被剔除（:507-514）——所以记忆注入**只存在于发给 LLM 的请求里**，检查点/快照的 messages 数组里永远不会出现。
2. **工具往返是「会话记忆」，不是「长期记忆」**。save_preference 的调用过程只进检查点（为了让本会话上下文连贯、断点可恢复）；长期记忆提取的输入**只有 user query + 最终 answer 两条**——工具怎么执行的对记忆不可见。想让模型记住工具结果，得让模型把它复述进最终答案。

### 3.4.3 第 2 轮 invoke（一小时后，换了 session 也一样）：「我上次说我喜欢什么主题来着？」

```mermaid
sequenceDiagram
    autonumber
    participant U as 用户
    participant Loop as ReAct循环
    participant Rail as MemoryRail
    participant LLM as LLM
    participant MEM as 记忆库

    U->>Loop: invoke("我上次说我喜欢什么主题来着？")
    Loop->>Rail: ★① BeforeInvoke → recall()
    Rail->>MEM: get_variables(u_123, app_x)
    MEM-->>Rail: {name:"张三", job:"后端工程师"}
    Rail->>MEM: search_user_mem("我上次说…", top10, 0.3)
    MEM-->>Rail: 命中「用户偏好深色主题的IDE」score=0.81<br/>（向量近邻，跨session共享）
    Rail->>MEM: search_user_history_summary(top5)
    MEM-->>Rail: 命中上轮摘要 score=0.62
    Note over Rail: prompt = "以下是与当前问题相关的长期记忆…<br/>sys_memory_variables:{name:张三,…}<br/>用户画像记忆：用户偏好深色主题的IDE<br/>摘要记忆：用户自我介绍并要求记录…"

    Loop->>Rail: ★② BeforeModelCall → 删旧插新注入（rail_transient）
    Loop->>LLM: 发出 [system, system(记忆注入), user问题]
    Note over LLM: 落盘副本只有 [system, user]——注入的这条哪都不去
    LLM-->>Loop: "你上次说你偏好深色主题的 IDE。"（无需工具，一轮结束）
    Loop-->>U: 返回答案
    Note over Rail: ★③ 后台照例跑提取：<br/>①LLM 看到 history=第1轮的2条消息<br/>（消息表按 session 隔离）<br/>has_key_information=false（无新信息）<br/>→ 不做②，什么都不写
```

第 2 轮揭示的三个设计点：

- **消息表按 session 隔离，记忆本体按 user×scope 跨 session 共享**：提取的 history 窗口只看本 session（`message_manager.get(..., session_id, 2)`），但向量召回不带 session 过滤——换会话照样记得你。
- **无新信息不写**：`has_key_information=false` 短路掉第二次 LLM（generation.rs:285），白问的「我上次说什么」不会污染记忆库。
- **召回是 invoke 级缓存的**：第 2 轮 invoke 的 iteration 0 和潜在 iteration 1 注入的是同一份 prompt（recall 只在 BeforeInvoke 跑一次）。

### 3.4.4 durable 版对照：崩溃恢复时「记录」意味着什么

`ReactRuntime::drive`（runtime/react.rs:347）把同一循环做成状态机，**每个状态转移都落 SessionStore**，落点名即证据：

```text
save("model_started")        模型请求发出前
save("model_response_saved") 模型返回 tool_calls 后（batch_pending=true）
save("observations_saved")   工具批执行完、结果入 messages 后（drive :399）
save("completed")            终态持久化——这是「接受边界」（:681）
save("completion_hook_completed")  InvokeCompleted 钩子跑完后（:707）
```

若进程在工具执行中途崩溃：重启后 `continue_run` 从 `model_response_saved` 恢复，ExecutionSnapshot 里 `in_flight` 标记使状态变 `RecoveryRequired`（:366-370），工具不会盲目重跑——由宿主决定重放或对账。而记忆侧天然安全：后台写任务要么整个没开始（崩溃在 T3 前），要么在分布式锁内完整跑完——**用户级锁保证了同一用户不会出现半截提取**。

---


# 第四部分：long_term 引擎内部（写入/存储/读取全链路）

引擎本体 `memory/long_term/mod.rs:413` 的 `pub struct LongTermMemory`。装配两步：`register_store`（`:605`，装 KV/DB/Message/Embedding 四存储）→ `set_config`（`:688`，AES codec + 建 8 个 manager）。便捷构造 `with_sqlite_store`（`:511`）：SQLite 全家桶 + 进程内向量库 + 启动 `rehydrate_from_kv` 回灌向量。

## 4.1 数据模型与存储布局

五类记忆（`MemoryType`，`long_term_memory_contract.rs:96`）：

| 类型 | 单元 | 归属 manager | 存哪 |
|---|---|---|---|
| user_profile / semantic_memory / episodic_memory | FragmentMemoryUnit | FragmentMemoryManager | 向量 collection + KV payload |
| variable | VariableUnit | VariableManager | KV 键值（AES） |
| summary | SummaryUnit | SummaryManager | 向量 collection + KV payload |
| （原始消息） | BaseMessage | MessageManager | SQLite 消息表（AES） |

`SimpleMemoryIndex`（`store/index/simple.rs`）的 KV/向量布局（`:12-98` 注释）：

```text
KV（默认 SqliteKVStore / Redis）:
  UMD/{user_id}/{scope_id}/{mem_id}          → 记忆 JSON{id,user_id,scope_id,mem,mem_type,timestamp,...}（正文 AES 加密）
  UMD/{user_id}/{scope_id}/ids               → 全量 id 清单（24 字符/id 无分隔拼接）
  UMD/{user_id}/{scope_id}/{mem_type}/ids    → 分类型 id 清单
  user_var/{user_id}/{scope_id}/{name}       → 变量值（AES）
  memory_scope_config/{scope_id}             → scope 配置（模型 API key 加密）
  user/{user_id}                             → DistributedLock 锁键

Vector（默认 InMemoryVectorStore，重启丢 → 启动回灌）:
  collection: uid_{user}_gid_{scope}_mtype_{type}    schema: id VARCHAR + embedding FLOAT_VECTOR

SQLite（默认 SqliteDbStore）:
  scope_user_mapping 表（scope↔user 登记，无 DB 时退化 KV 后端）
  消息表（SqlMessageStore 自建，AES 加密正文）
```

**scope 体系**：`user_id × scope_id` 双键贯穿一切；scope 各配 LLM/embedding（`set_scope_config :822`，写时加密入 KV + 内存缓存，`get_scope_config_cached :1640` 读）。模型解析三级回退（`get_scope_llm :1718`）：scope 模型 → 系统默认 → base_llm。

## 4.2 写入全链路：add_messages_full（`mod.rs:970`）

```mermaid
sequenceDiagram
    autonumber
    participant C as 调用方(rail/组件)
    participant E as LongTermMemory
    participant L as DistributedLock
    participant G as Generator
    participant A as LLM
    participant W as WriteManager
    participant F as FragmentMemoryManager
    participant I as SimpleMemoryIndex
    participant DB as MessageManager/SQLite

    C->>E: add_messages_full(8个参数)
    E->>E: emit(MEMORY_ADDED)
    E->>E: 校验scope_id/取scope LLM与embedding配置
    E->>L: 锁 user/{user_id}
    rect rgb(235,245,255)
        note right of L: 锁内——多实例下同一用户写串行
        E->>DB: 原始消息逐条入库(时间戳+1ms/条)
        E->>E: scope_user_mapping 登记
        alt gen_mem=false
            E-->>C: 只存了消息,返回
        end
        E->>E: check_messages:须含人类消息,其余截断input_msg_max_len
        Note over G: ── 提取链 generation.rs:204 ──
        E->>G: gen_all_memory(messages+history)
        G->>A: ①MemoryAnalyzer.analyze<br/>memory_analysis_prompt
        A-->>G: {has_key_information, variables, summary}
        alt enable_long_term_mem 且 has_key_information
            G->>A: ②Extractor.extract<br/>fragment_memory_prompt(含周一~周日时间窗)
            A-->>G: 三类category + 显式指令(old_mem/instruct)
            opt 有显式更新/删除指令
                G->>E: 对每条old_mem: top1搜索已有记忆
                G->>A: ③semantic_validation逐条确认<br/>答CORRECT才认定
            end
        end
        G-->>E: 五类记忆单元(按wire name分桶)
        Note over W: ── 写入裁决 write_manager.rs:66 ──
        E->>W: add_memories(map)
        W->>F: 整map交给每个distinct manager<br/>(Arc::ptr_eq去重,各取各桶)
        F->>I: 新记忆先搜top5相似(score>0.75)
        alt 仅1条新记忆且无相似
            F->>I: 直接写(零LLM)
        else
            F->>A: ④MemUpdateChecker.check<br/>memory_update_check.md裁决Add/Delete
            F->>I: 按裁决增删
        end
        F->>I: AES加密正文→KV + 向量入collection
    end
    E-->>C: AddMemResult(五组列表)
```

**提取链要点**（`process/extract/generation.rs:204`）：

1. 守卫：messages/user_id/scope_id 空 → 空 map（`:225`）。
2. **第一次 LLM**（`MemoryAnalyzer::analyze`，`memory_analyzer.rs:114`，模板 `prompts/memory_analysis_prompt.md`）：变量与摘要一次产出 `MemoryAnalyzerResult{has_key_information, variables, summary}`；重试 3 次。
3. 变量直接转 `VariableUnit` 入桶（不受 `enable_long_term_mem` 限制——`:269` 短路只挡后面的）。
4. `enable_summary_memory` 开 → `SummaryUnit` 入桶；`has_key_information=false` → 到此为止。
5. **第二次 LLM**（`LongTermMemoryExtractor::extract_long_term_memory`，`long_term_memory_extractor.rs:71`，模板 `fragment_memory_prompt`，附 `build_time_context` 时间窗）：产出三类 category 数组 + `has_explicit_instruct`/`instruct_memories`。
6. **显式指令消歧**（`process_memory_operations :586`）：用户说「更新我喜欢 X」时，对每条 `old_mem` 以 top_k=1 搜已有记忆取最高分，再用 `semantic_validation` 模板**逐条追加 LLM 调用**确认「old_mem 指的是否就是这条」（答含 CORRECT 且无 WRONG 才算，`:726`）。
7. `category_to_class`（`:115`）映射；未知类别落 Unknown 桶被丢；`enable_user_profile/semantic/episodic` 三开关过滤（`:326`）。

**写入裁决要点**（`write_manager.rs:66` + `fragment_memory_manager.rs:371`）：

- WriteManager **不按类型分发**——整个 map 原样交给每个 distinct manager（`unique_managers :181` 按 `Arc::ptr_eq` 去重，fragment manager 注册在三个键下也只跑一次），各 manager 自取自己的桶；第一个失败即中止。
- Fragment 四步：① 分类批次（`Update`+非空 → 直接覆盖更新；`Delete` → 删除集；其余 → 新增集，`:198`）② 新记忆搜 top5、score>0.75 相似旧记忆（`:261`）③ 快路径：单条新且无相似 → 直接写零 LLM（`:420`）；否则 `MemUpdateChecker`（`memory_update_check.md`，LLM 裁决 Add/Delete，`:438`）④ 按裁决执行。
- `update_mem_by_id / delete_mem_by_id` 的路由类型**从索引文档读**（`mem_type_from_index :152`：`get_by_id → doc.type_ → 找到拥有它的 manager`）。
- VariableManager：只认 variable 桶，AES 加密写 `user_var/...`；`update_user_variable`（`variable_manager.rs:106`）先 query 确认存在才覆盖。

## 4.3 读取全链路

### 向量搜索：search_user_mem（`mod.rs:1367`）/ search_user_history_summary（`:1434`）

```text
1. emit(MEMORY_SEARCH_STARTED)
2. 校验 scope_id；apply_scope_embedding（把该 scope 的嵌入模型装进索引，引擎级回退 base_embed）
3. SearchParams{top_k=num, threshold, search_type}:
     search_user_mem           → [user_profile, semantic_memory, episodic_memory]
     search_user_history_summary → [summary]
4. SearchManager::search（search_manager.rs:157）:
     search_type=None → 广播全部 distinct manager（:186）
     有值 → 先验证每个名字在 ALL_MEM_MANAGER_LIST（:168）
     group_by_manager（:407，Arc::ptr_eq 分组——一个 manager 拥多类型只调一次）
     → 各 manager 调 index.search（query 向量化 → 各 collection 近邻 → 读回 KV 解密 → (doc,score)）
5. 合并后：仅当 len>top_k 才排序；score>=threshold（默认 0.3）过滤；截 top_k（:226-233）
6. user_mem 版再按 score 降序重排 + truncate；转 MemResult
7. emit(MEMORY_SEARCH_FINISHED, result_count/search_type)
```

### 非向量读取

- `get_variables`（`mod.rs:1324`→`search_manager.rs:378`）：指定名 → 精确 get `user_var/{user}/{scope}/{name}`；All → `get_by_prefix` 前缀遍历，末段作变量名，AES 解码。
- `get_user_mem_by_page`（`mod.rs:1512`→`search_manager.rs:243`）：直接打索引分页（`start=nums*(page-1)`），可选单类型过滤。
- `get_recent_messages`（`mod.rs:1119`）：SQLite 消息表按会话取最近 N 条（写入提取时的 history 窗口）。

### 管理操作（全在用户级分布式锁内）

| 操作 | 位置 |
|---|---|
| update_mem_by_id（换内容重嵌向量） | `mod.rs:1272` |
| delete 按 id / 按 user / 按 scope | `mod.rs:1192 / :1235 / :931`（按 scope 先经 mapping 枚举所有 user） |
| scope 配置 CRUD | `mod.rs:822 / :860 / :897` |
| 变量 CRUD | `mod.rs:1324 / :1556 / :1592` |
| 跨索引迁移（批 100） | `migrate_between_indices :631` |

---

# 第五部分：lite 引擎内部（文件式编码记忆）

## 5.1 数据布局：文件是本体，SQLite 是索引

```text
workspace/
├── USER.md                    ← 用户画像记忆（basename 决定落点）
└── memory/                    ← 记忆节点（node_name 默认 "memory"；coding 版 "coding_memory"）
    ├── MEMORY.md              ← coding 节点专用：所有记忆的索引页（≤200 行）
    ├── 任意.md                 ← 一文件一条记忆（coding 版须带 frontmatter）
    ├── daily_memory/
    │   └── YYYY-MM-DD.md      ← 按日期归档
    ├── sessions/**/*.jsonl     ← 会话记录（也被索引）
    ├── memory.db              ← SQLite 索引
    └── memory.db.rebuild.lock ← 跨进程重建锁
```

`memory.db` 表（`manager.rs:554-604`）：`meta`（版本标记）、`files(path,source,hash,mtime,size)`、`chunks`（每 chunk 一行 + `embedding` BLOB）、`chunks_fts`（FTS5 trigram，contentless）、`embedding_cache`。

frontmatter（`frontmatter.rs`）：`---` 围栏扁平 `key: value`，必填 `name/description/type`（type ∈ user/feedback/project/reference），enrich 补 `created_at/updated_at`。

分块（`internal.rs:370` chunk_markdown）：**不按标题**——逐行累加估算 token，超 256 切块，尾部 overlap 32 回填，记录 1-based 行区间。

## 5.2 一次 search 的完整流程（`manager.rs:1079`）

```mermaid
flowchart TB
    A["search(query, opts)"] --> B{"sync.on_search 且 dirty?"}
    B -->|是| C["先增量 sync（保证搜到最新文件）"]
    B -->|否| D["跳过"]
    C --> E
    D --> E["SearchOptions 覆盖默认<br/>min_score=0.3, max_results=10"]
    E --> F["candidates = min(200, max_results×2)"]
    F --> G1["关键词臂 search_keyword :1225<br/>split_query_tokens（前10词，<3字符为short）<br/>long → chunks_fts MATCH（trigram, BM25=1/(1+|rank|)）<br/>short → LIKE，固定分0.5"]
    F --> G2["向量臂 :1152<br/>embed（60s超时）→ 全表读 chunks.embedding<br/>内存算余弦，分=max(0,(1+cos)/2)"]
    G1 --> H["merge_hybrid_results :1743<br/>按 chunk id 聚合，score = 0.7×向量 + 0.3×文本"]
    G2 --> H
    H --> I["min_score 过滤 → take(max_results)"]
    I --> J["SearchResult[]<br/>id='path:start:end', 行区间, 700字符snippet, citation"]
```

无向量配置时退化为纯关键词 + 低门槛 0.1（`:1127`）。

## 5.3 增量同步：内容 hash 判重（`manager.rs:656`）

- **判重依据是 FNV-1a 内容 hash**（`internal.rs:344`），非 mtime——touch 不触发重编；与 `files` 表存量 hash 相同即跳过。
- 删除靠 `drop_stale_paths`（`:859`）：索引有而文件列表无 → 级联删 chunks/fts。
- `index_file`（`:885`）：先批量取 embedding（有 cache），再**单事务**删旧插新。
- 启动 `initialize`（`:374`）：embedding provider/model/chunkTokens 变更或 FTS 迁移 → 拿 `fs2` flock（120s 超时）**清表全量重建**；否则 `sync("initial")` 增量。
- watch（`:1549`）：notify 监听 memory 目录（非递归），`.md` Create/Modify/Remove 置 dirty，**2s debounce** 后 `sync("watch")`——永远增量。人改文件 → 下次搜索自动看到。

## 5.4 工具层：agent 操作记忆的 API

普通版（`memory_tool_ops.rs`，bootstrap `memory_tools.rs:35` 的 `init_memory_manager_async`，受 `MEMORY_ENABLED` 环境开关控制 `config.rs:225`）：

| 工具 | 位置 | 行为 |
|---|---|---|
| memory_search | `:121` | manager.search + 每条结果加 `citation`（`path#L1-L2`） |
| memory_get | `:179` | manager.read_file |
| write_memory | `:221` | 校验路径后 append/创建 |
| edit_memory | `:261` | 要求 old_text 恰好出现一次 |
| read_memory | `:359` | 带行区间读 |

`validate_memory_path`（`:84`）按 basename 分派落点：`USER.md` → workspace 根；`MEMORY.md` → memory 节点；`YYYY-MM-DD.md` → `daily_memory/`；其余直接挂节点。

coding 版（`coding_memory_tool_ops.rs:409/468/635`）的 write 是**最重的一条工具链**：

```text
write(coding版) :468:
  1. 必须含 frontmatter（name/description/type）→ enrich 时间戳
  2. search_similar（:184）：搜 top5、阈值 0.75，排除 MEMORY.md 与自身
  3. MemUpdateChecker：LLM 判冗余/冲突（:218）
     → 冗余返回 {mode:"skip"}；冲突返回 {conflicting_files}
  4. 目录快照 + per-file 锁的乐观并发（:512-596，2 次重试后降级无验证写入）
  5. upsert MEMORY.md 索引行（:143，上限 200 行）
```

---

# 第六部分：其余记忆相关组件

## 6.1 external：MemoryProvider 统一面（`memory/external/provider.rs:120`）

```text
name / is_available / initialize(ctx)
get_tool_schemas()                  → OpenAI 风格工具描述
handle_tool_call(name, args)        → JSON 字符串（失败也编码在 JSON 里）
prefetch(query, ctx)                → 每轮预取文本
sync_turn(user_msg, assistant_msg)  → 每轮回写
system_prompt_block()               → Text 或 Localized
```

五个实现：`OpenJiuwenMemoryProvider`（`:210`，把 long_term 引擎包成 provider：initialize 装配引擎、prefetch 双路搜索拼 `## Related Memories`、sync_turn 调 `add_messages_full`、暴露 `ltm_search`/`ltm_search_summary` 工具）、`Mem0MemoryProvider`（REST 驱动 mem0 服务，`mem0_client.rs` 自建 HTTP seam）、`PluginMemoryProvider`（`:20`，dlopen 动态库插件）、`InMemoryMemoryProvider`、`HttpMemoryProvider`。

**插件链路**（`PluginMemoryProvider::from_openjiuwen_dir :58`）：读根目录 `.openjiuwen.json` 的 `plugins.memory` alias → `plugin.json` 映射到 `.dll/.so` → dlopen + probe 校验（ABI 版本 3、`PluginKind::Memory`，`plugin/plugin_sdk/mod.rs:144/:60`）→ `plugin_entry()` 造实例 → vtable 五回调（initialize/prefetch/sync_turn/handle_tool_call/tool_schemas）持 `call_lock` 跨 C ABI 转调。示例插件 `plugins/memory/jiuwen/src/lib.rs:205` 是演示级（`Vec<String>` + 子串过滤），真实后端走 mem0 线。`.\build-plugin.ps1 -Run` 本地验证。

## 6.2 graph：知识图谱引擎（`memory/graph/`）

`GraphMemory`（`graph_memory/base.rs`）+ 实体/关系/Episode 模型（`extraction/`，cn/en 双语抽取 prompt）+ 声明式 schema（`EntityDef`/`RelationDef`）+ 查询表达式树（`query_expr.rs`）+ 结果排序（`result_ranking.rs`）。存储面 `MemoryGraphStore` 故意留在 memory 不上收 store（graph 专属词汇，W 批 D3）。**crate 内零生产消费方**——能力齐备，等接入方。

## 6.3 dreaming：空闲整理（`memory/dreaming/orchestrator.rs:78`）

通用调度器：`start()` spawn 循环 → 初延迟 120s（可调）→ 每轮（下限 60s）先 `BusyChecker()` 问 agent 忙不忙（忙 → 跳过）→ `SweepFn()`（调用方注入，比如「让 LLM 重读/合并/淘汰旧记忆」）。`stop()` CancellationToken 取消；幂等；`health()` 出状态。crate 内无默认消费者。

## 6.4 记忆事件（`memory/memory_events.rs`）

上游的全局回调框架 → 注入 sink（`MemoryEventSink :103`）。五个事件：`MEMORY_ADDED / SEARCH_STARTED / SEARCH_FINISHED / UPDATED / DELETED`（线名 `_framework:memory_*`）。**emit 不可失败**（观察者不能打断写入）；payload 是动态 JSON map；`set_event_sink`（`mod.rs:574`）安装。

## 6.5 与记忆相关但容易混淆的

- **`store::checkpoint`（会话检查点）不是记忆**：它是 session 快照恢复，恰好同住 store 层。但间接相关：rail_transient 的记忆消息不落 checkpointer，靠的是 §2.3 的过滤链。
- **`Embedding` / `Reranker` 面**：检索配套（嵌入给向量排序，重排可二次精排召回）。
- **错误面** `memory/errors.rs`：`MEMORY_*` 状态码统一桥接（KV 失败 → 158007 等）。
- **行为契约测试**：`crates/core/tests/react_agent_memory_parity.rs`（rail 行为）、`react_rail_durable.rs`（transient 消息不落盘）、`react_agent_rail_metadata.rs`（元数据形状）——改 rail 前先读这三个。

---

# 第七部分：代码地图

```text
crates/core/src/
├── single_agent/
│   ├── react_agent.rs              # ReActAgent：react_loop_invoke_scoped :1121（循环骨架）
│   │                                #   railed_model_call :464（★②点位+rail_transient过滤）
│   │                                #   durable_model_step :963 / durable_invoke_completed :855
│   ├── runtime/react.rs            # ReactRuntime::drive :347（durable 状态机版循环）
│   └── rail/
│       ├── mod.rs                  # AgentRail trait :503 / fire_rail_event :572 / RailExecutor
│       ├── react_agent_memory_rail.rs  # ★ recall :195 / inject_prompt :229 / commit_result :265
│       └── memory_rail.rs          # prefetch :89 / sync_after_invoke :136（熔断）
├── memory/
│   ├── long_term_memory_contract.rs  # LongTermMemory trait :262（workflow 组件共用）
│   ├── memory_events.rs              # MemoryEventSink :103
│   ├── long_term/
│   │   ├── mod.rs                    # 引擎本体 :413；add_messages_full :970；search :1367/:1434
│   │   ├── codec/aes_storage_codec.rs# AES-256-GCM
│   │   ├── common/distributed_lock.rs# KV 分布式锁
│   │   ├── process/extract/generation.rs        # gen_all_memory :204（提取链编排）
│   │   ├── process/extract/memory_analyzer.rs   # 第①次 LLM（变量+摘要）
│   │   ├── process/extract/long_term_memory_extractor.rs # 第②次 LLM（三类片段）
│   │   ├── manage/index/write_manager.rs         # add_memories :66
│   │   ├── manage/index/fragment_memory_manager.rs # 四步写入裁决 :371
│   │   ├── manage/search/search_manager.rs       # search :157 / 变量读取 :378
│   │   └── prompts/                 # memory_analysis / fragment_memory / memory_update_check / semantic_validation
│   ├── lite/
│   │   ├── manager.rs               # MemoryIndexManager：search :1079 / sync :656 / watch :1549
│   │   ├── memory_tool_ops.rs       # 普通版五工具
│   │   ├── coding_memory_tool_ops.rs# coding 版 read/write/edit（LLM 去重+乐观并发）
│   │   └── internal.rs              # chunk_markdown :370 / FNV hash :344
│   ├── graph/                       # GraphMemory + extraction/ + query_expr
│   ├── external/                    # provider.rs :120 + 五实现
│   └── dreaming/orchestrator.rs     # DreamingOrchestrator :78
├── store/
│   └── index/simple.rs              # SimpleMemoryIndex（UMD 布局 :12-98）
├── workflow/components/resource/
│   ├── memory_write_comp.rs         # invoke_impl :244（持 Arc<dyn LongTermMemory>）
│   └── memory_retrieval_comp.rs     # invoke_impl :227（双路搜索）
└── plugin/plugin_sdk/mod.rs         # MemoryVTable :144

crates/harness/src/
├── rails/memory_recall.rs           # lite 召回 rail（对账+版本校验）
├── services/memory/{mod,reconcile}.rs  # CodingMemory :180 / synchronize :679 / 原子发布 :13
└── examples/memory_tools.rs         # lite 引擎最佳示例

plugins/memory/jiuwen/src/lib.rs    # 插件 demo（plugin_entry :205）
.openjiuwen.json                     # 插件选择（memory: jiuwen_memory）
```

**验证命令**：

```bash
cargo test -p openjiuwen-core memory::                        # 记忆单元测试
cargo test -p openjiuwen-core --test arch_memory_layers       # 分层门禁
cargo test -p openjiuwen-core --test react_agent_memory_parity # rail 行为契约
cargo test -p openjiuwen-core --test react_rail_durable       # transient 不落盘契约
cargo test -p openjiuwen-harness --features test-support      # harness 侧（lite/对账）
.\build-plugin.ps1 -Run                                       # 插件 demo（Windows）
```
