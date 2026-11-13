# Matcher C API 与 C++ Host

Matcher 绑定复用 Core 的 `TaskMatcher`、`MatcherRegistry`、`MatcherRunner`。Host 决定未命中进入 ReAct、命中执行工具后结束、或注入 few-shot 后进入 ReAct。绑定不增加工具执行框架，也不提前启动 LLM。

## 构建与接口

在仓库根目录执行（Bash，Rust 工具链）：

```sh
cargo build --locked -p openjiuwen-capi --features duplex_agent,react_agent
```

默认 `full` 已含上述 feature。Matcher 随 `duplex_agent`，两个请求上下文入口与轮次提交随 `react_agent`；L0 不会自动增加 Duplex。没有新增第三方依赖。

头文件为 `openjiuwen/matcher.h`、C++ 包装 `openjiuwen/Matcher.hpp`。CMake shim 设置 `JIUWEN_SHIM_MATCHER=ON`；OHOS 脚本设置 `SHIM_MATCHER=1`，并确保 C API 构建开启 `duplex_agent`（默认 full 已开启）。库为合入 C API 的单个 `libjiuwen_core.z.so`；OHOS 消费者通过导出的 C++ 包装访问，C ABI 保持隐藏。

| C API | 对应能力 |
|---|---|
| `openjiuwen_matcher_registry_new/register/remove/clear/list/free` | 注册表生命周期、注册信息和移除 |
| `openjiuwen_matcher_run_with_priority_wait` | 原生 Runner 优先级匹配 |
| `openjiuwen_matcher_build_tool_calls` | 获胜 matcher 的工具调用构造回调 |
| `openjiuwen_matcher_build_assistant_message` | 自定义消息回调或 TaskMatcher 默认实现 |
| `openjiuwen_react_agent_invoke_with_context` | 本轮非流式 few-shot |
| `openjiuwen_react_agent_stream_with_context` | 本轮流式 few-shot，复用原 poll/cancel/free |
| `openjiuwen_react_agent_commit_external_turn` | 保存 Host 已执行的工具轮次，不执行工具或模型 |

C++ `jiuwen::MatcherRegistry` 提供 Register/Remove/Clear/List/RunWithPriorityWait/BuildToolCalls/BuildAssistantMessage/LastError，析构释放句柄，不可复制。`jiuwen::Agent` 增加非虚函数 `InvokeWithContext(request,filter,callback,messagesJson)` 和 `CommitExternalTurn(sessionId,turnJson)`，旧方法和对象布局保持兼容。包装对象由 Host 串行调用。

## 回调与 JSON

`openjiuwen_task_matcher_callbacks`：struct_size、userdata、match_query、build_tool_calls、build_assistant_message、destroy。前两个业务回调必需，消息回调可为空。注册的 id/priority 对应原 getter，优先级数值越小越优先，同级按注册顺序选择。

`match_query` 输入：

```json
{"query":"把音量调到20","context":{"session_id":"conversation-1","history_messages":[],"history_queries":[],"extra":{}}}
```

Host 运行入口传入 context 对象，session_id 必需，extra 可选；首版不自动读取 Agent 历史。若 Host 显式传 history_messages，绑定会派生 history_queries，供回调只读使用。

回调返回原 MatchResult 字段；未命中只需 `{"matched":false}`。命中要求 task_type 和对象 params，或非 null preset_answer。matcher_id、priority、完成时间由 Rust 确定，不能由回调伪造注册身份。示例：

```json
{"matched":true,"task_type":"tv_tool_direct","params":{"value":20}}
```

Runner 返回 matched/matcher_id/priority/task_type/params/preset_answer/complete_time_ms；未命中返回 matched=false。命中额外携带 registration_id，用来拒绝在匹配后已移除/替换的注册项。Host 应原样传递结果给后续构造入口；此字段是过期检测，不是安全令牌。

`build_tool_calls` 输入 `{result,context,task}`，task 需要 session_id/task_id/task_type，与 context/result 一致。返回数组：

```json
[{"id":"call-1","name":"set_volume","arguments":{"value":20}}]
```

接受 arguments 对象，输出统一为 Core ToolCall 的 JSON 字符串形式（`"arguments":"{\"value\":20}"`），并校验非空且唯一的调用 ID、function 类型、非空工具名和对象参数。此接口不调用工具。

`build_assistant_message` 输入 `{result,tool_calls}`，返回 BaseMessage。未设置回调时使用原生默认实现。自定义消息必须是 assistant，携带与输入一致的 tool_calls。preset_answer 是预设回答，不代表设备执行成功。

## 三条 Host 路径

这些 task_type 是 Host 约定，不增加 Core 枚举：

1. matched=false：正常调用已有 Agent Invoke/Stream。
2. tv_tool_direct：BuildToolCalls → BuildAssistantMessage → Host 校验/授权 → 已有业务工具执行 → 根据真实回执构造回复 → CommitExternalTurn → 返回前端。
3. tv_react_context：params.messages 中放 user/assistant few-shot 对，调用 InvokeWithContext。此路径不由 matcher 执行工具；ReAct 正常决定工具调用。

未识别的命中 task_type 应报错，避免静默误路由。Host 执行多工具前应先校验并授权整批请求，执行入口只能有一个，避免同一工具再被任务调度器执行。

few-shot 是纯文本 user/assistant 对；拒绝 system、未配对角色和工具调用。它在本轮**每次**模型调用的系统消息之后、真实历史之前注入，不改写用户 query，不保存到历史。下轮和其他请求不携带该 few-shot。已有 Prompt Hook 仍能在此之后处理模型输入。

外部提交格式：

```json
{"request_id":"request-1","messages":[
  {"role":"user","content":"把音量调到20"},
  {"role":"assistant","tool_calls":[{"id":"call-1","name":"set_volume","arguments":"{\"value\":20}"}]},
  {"role":"tool","tool_call_id":"call-1","name":"set_volume","content":"实际工具回执"},
  {"role":"assistant","content":"根据实际回执生成的回复"}
]}
```

工具回执必须按调用顺序逐一配对。返回 `{"committed":true}`；当前保留历史内相同 request_id 与相同消息返回 false，不重复追加；内容不同报错。下轮普通 ReAct 从同一 Agent/session 的 ContextEngine/checkpointer 恢复。此入口仅支持“工具直达后结束”；执行工具后立即进入同轮 ReAct 不在首版范围。

Host 必须在设备操作**之前**去重和授权，提交幂等不等于工具执行幂等。保存失败返回错误，不应重放设备操作；存储错误可能有不确定写入。历史压缩/删除后不保证仍可去重。持久化完全沿用已有 checkpointer，绑定不安装新的板端存储。

## 生命周期、线程与错误

回调遵循已有 tool callback ABI，通过 `openjiuwen_owned_json_clone` 分配输出；由 Rust 释放，不得传 malloc/new buffer。输入 view 只在回调期间有效。回调和 userdata 必须线程安全，可被并发调用，不可抛异常跨越 C ABI。注册成功才接管 userdata，失败由 Host 释放；移除、替换、free 后，最后一个在途快照结束才调用一次 destroy。

Runner 启动全部 matcher，按优先级等待结果；matcher 应只读、无设备副作用。运行中的阻塞回调无法强行终止，低优先级回调可能在 Run 返回后仍运行。此版不增加超时/强制取消接口。同步 C API 应放在 Host worker，不可从 Tokio 执行线程重入阻塞入口。registry free 不可与该句柄 API 调用并发；其余注册操作使用快照。

非法输入返回 INVALID_ARGUMENT/INVALID_JSON，缺失或过期 matcher 返回 NOT_FOUND，观察到的回调错误返回 CALLBACK_ERROR，不伪装成普通未命中。外部提交的 Core 校验/保存错误返回 INTERNAL_ERROR；活跃 Agent 上提交返回明确的 agent is running 错误，避免回调重入死锁。所有 error/output 均需调用已有 free API 释放。

## 验证范围

宿主测试覆盖优先级、回调构造、注册替换检测、userdata 所有权、外部工具轮次与后续会话、逐次模型输入的 few-shot 和下轮隔离。TV 示例在 AgentManager 的工作线程前置匹配，使用已有 SendRequestTool/MockHome；模型替身仅为确定性验证，不作为真实模型或设备控制验收。OHOS ARM64 编译链接证据与宿主运行证据分别记录。
