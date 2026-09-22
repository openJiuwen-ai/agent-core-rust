# 关于 openjiuwen-capi 接口面覆盖度的对齐说明（TV 侧接入评估）

> 用途：发给负责 jiuwen-core Rust 化 + C++ 胶水层的上游同事，对齐"接口面缺口"这件事。
> 结论是符号级取证得出的，不是主观感受。日期：2026-09-21

---

## 一、背景

我们（TV 设备侧）把 `tvservice` SA 从旧的 `libjiuwen_core.z.so`（C++ 实现，设备上运行中）切到新的 Rust 版核心时，
遇到一个障碍：**C++ 胶水层 `crates/openjiuwen-capi` 目前的接口面覆盖不了 tvservice 现有调用**。
想和你们对齐：这是"计划内、后续会补"，还是"需要我们自己适配"。

---

## 二、取证方法（可复现，非猜测）

不停留在"看头文件感觉不够"，而是从**二进制符号层**取 tvservice 的真实依赖面：

```bash
# 1) 旧 C++ 库的导出面
llvm-nm -D --defined-only libjiuwen_core.z.so | awk '{print $NF}' | sort -u   # 214 个

# 2) tvservice 全部库（14 个 .so）的未定义面
for f in deploy-pkg/system/lib64/*.so; do llvm-nm -D -u "$f" | awk '{print $NF}'; done | sort -u   # 913 个

# 3) 交集 = tvservice 真正依赖 jiuwen_core 的调用面
comm -12 <(2) <(1) | llvm-cxxfilt | sed 's/(.*//' | sort -u
```

结果：**37 个符号 / 29 个 API 条目**，且**全部只来自 `libtvservice_services.z.so` 一个库**（其余 13 个库零依赖）。

再与 `libopenjiuwen_capi.so` 导出的 **22 个 C 函数**逐条比对。

---

## 三、比对结果

| 分类 | 条目数 | 说明 |
|---|---|---|
| 零改动直接可用 | **0** | 没有一条能原样平移 |
| 语义可对应、需改写 | 8 | Agent 建/调/加工具 3 条 + `AnyValue`/`ToolInfo`/`UserMessage` 5 条 |
| **capi 无对应出口** | **21** | 详见下表 |

### 3.1 需要改写的 8 条（模型差异）

| tvservice 现有 | capi 现状 | 差异 |
|---|---|---|
| `Agent::Agent(const shared_ptr<AgentConfig>&)` | `openjiuwen_react_agent_new(runtime, agent_card, ...)` + `..._configure(JSON)` | 配置模型不同，需拆成 card + JSON |
| `Agent::Invoke(const shared_ptr<Request>&, const StreamFilter&, const function<void(const shared_ptr<StreamData>&)>&)` | `openjiuwen_react_agent_invoke`（同步 JSON 出参）/ `..._stream` + `agent_stream_poll` | C++ 是"请求对象 + 流过滤 + 回调"；capi 是 JSON 进 JSON 出 / JSON 事件轮询 |
| `Agent::AddTools(const vector<string>&)`（按**名字**注册） | `openjiuwen_react_agent_add_tool(tool_card, callbacks)` | C++ 靠全局注册表按名解析；capi 需直接给 card + 回调，且无注册表 |
| `AnyValue`（构造/赋值/析构，11 个重载符号） | 无（capi 用 `json_view`） | 数据模型差异，需 JSON 化 |
| `ToolInfo::createToolInfo(name, desc, vector<tuple<string,string,string,bool>>, unordered_map<string,AnyValue>)` | `openjiuwen_tool_card{id,name,description,input_params,properties}` | 可 JSON 化对应 |
| `UserMessage::UserMessage(const string&)` | `invoke` 的 `inputs` JSON | 消息构造改 JSON |

### 3.2 capi 无出口的 21 条

| # | tvservice 用到（带签名） | 数量 |
|---|---|---|
| 1 | `jiuwen::Workflow::{Workflow(const WorkflowConfig&), AddComponent(const ComponentConfig&), AddConnect(string,string), AddConditionConnect(string,string,string)}` | 4 |
| 2 | `jiuwen::Component::{ProcessStreamInput(const shared_ptr<StreamData>&, const shared_ptr<RuntimeContext>&), GetStreamFilter(StreamFilter&), NotifyCancel(), NotifyTimeout(int)}` + `vtable for jiuwen::Component` | 5 |
| 3 | `jiuwen::ResourceManager::{GetInstance(), RegisterComponent(string, string, function<unique_ptr<Component>(const ComponentConfig&)>), RegisterTool(const ToolInfo&, function<shared_ptr<Tool>()>), RegisterWorkflow(const ToolInfo&, function<shared_ptr<Workflow>()>)}` | 4 |
| 4 | `common::TaskTraceManager::{Instance(), ListTaskIds(size_t&,size_t,size_t), GetTaskTracesAsSpanViews(const string&), RecordExternalSpan(string,string,string,time_point,time_point), RegisterSidecarFlusher(function<void(const string&)>)}` | 5 |
| 5 | `jiuwen::Agent::{Cancel(const string&, const string&), SubmitUserInputResponse(const string&, UserResponseType, const string&)}` | 2 |
| 6 | `jiuwen::RegisterPromptHook(const shared_ptr<PromptHook>&)` | 1 |

---

## 四、我们的分类判断：两类缺口，性质完全不同

### A 类：**Rust 内核已实现，只差 C ABI 出口**（加接口即可，工作量可控）

| 能力 | Rust 内核证据（相对 `crates/openjiuwen-core/src`） |
|---|---|
| 资源注册（对应 `ResourceManager`） | `runner/resource.rs:275` `pub struct ResourceMgr` |
| 工作流（对应 `Workflow`） | `workflow/workflow_config.rs:14` `WorkflowConfig`、`workflow_spec.rs:12` `WorkflowSpec`、`workflow/mod.rs:28` `trait WorkflowChunk` |
| Trace（对应 `TaskTraceManager`） | `session/tracer/span.rs`（`Span`/`TraceAgentSpan`/`TraceWorkflowSpan`）、`span_manager.rs` `SpanManager`、`workflow_utils.rs` `trait TraceSession` |
| 中断/回填（对应 `SubmitUserInputResponse`） | `session/checkpointer/`（`TASK_STATUS_INTERRUPT`、`interrupt_agent_execute`、中断-恢复） |
| 取消（对应 `Agent::Cancel`） | `single_agent/runtime/mod.rs:106 cancel()`、`:112 cancelled()`、`:378 cancel(identity)`；`runtime/react.rs:960` |

### B 类：**内核没有对应抽象**（需要一起定方案）

| 能力 | 情况 |
|---|---|
| C++ 式「可继承 `Component` + 虚函数/vtable」 | `trait Component` / `struct Component` / `ComponentConfig` 在 core 内**零命中**；Rust 走 `graph`（`pregel.rs`/`store.rs`）+ `operator`（`llm_call`/`tool_call`/`memory_call`）模型 |
| C++ 语义的 `PromptHook` | 仅 `duplexagent/schema/barge_gated_cancel_hook.rs:18` `trait BargeGatedCancelHook`，用途完全不同 |

补充说明：`-p openjiuwen-capi` 构建时已把整个 core 编进同一个 `.so`
（`cargo tree` 计数 761 个 crate；产物内部符号 18,962 个，其中含 `openjiuwen` 字样 2,282 个、react/agent/llm 相关 404 个），
**所以缺的不是"编译范围"，而是"出口"**。

---

## 五、想请教三个问题

1. **capi 的定位**是"最小通用 C ABI（只覆盖 react agent 主干）"，还是"要覆盖旧 C++ 库的全部能力"？
   上面 A 类那几项**是否在计划里、大概什么时间点**？
2. 如果 capi 短期内不扩，**建议 tvservice 这种重度使用者怎么接**？
   （自行在 C++ 侧写适配层 / 使用 `openjiuwen-harness` / 你们另出一个 device 专用 crate / 其他？）
3. `Component` 与 `PromptHook` 这两块，**推荐我们怎么改**？
   （改成"注册回调 + 句柄"式？还是按 `operator`/`graph` 模型重写组件？PromptHook 是否建议改成 tool 或 rail 形式？）

---

## 六、附：我们这边的材料

| 材料 | 内容 |
|---|---|
| `gap-analysis-tvservice-vs-capi.md` | 29 条 API 逐条映射表、缺口分级（P0/P1/P2）、三条改造路线对比 |
| `evidence/3-callsurface-mangled.txt` | tvservice 依赖的 37 个符号（mangled 原文） |
| `evidence/4-callsurface-demangled.txt` | 同上，demangle 后可读版 |
| `evidence/5-capi-exported-symbols.txt` | capi 现有 22 个导出接口 |
| `lib/libopenjiuwen_capi.so` | 我们已编译并在设备上冒烟通过的产物（`aarch64-unknown-linux-ohos`） |
| `capi-new-abi-proposal.md` | **我们提议的新增 C ABI 函数清单（含签名建议、优先级、验收方式）** |

需要任何明细文件，我可以直接发过去。
