# check.md 复核及公开 C++ 接口实现审计

检查日期：2026-10-14。

新工程：`D:\code\jiuwen\jiuwen_core\tv_adapter\jiuwen-core`。原 C++ 基准：`D:\code\jiuwen\hiagent\jiuwen-hiagent\jiuwen_core`。

本次检查的是**当前工作区代码，包含已有未提交修改和新增文件**，不是仅检查 Git HEAD。新工程 HEAD 为 `caad9f0dc9f3e104c1c8afed95d42e975680b130`；原版所在仓库 HEAD 为 `1b68ea0644126cf1c2d175f2bc8c3b044be51b6b`。本次未修改产品源码及公开头文件；验证程序、构建和日志位于 `target/cpp-api-audit/`。

## 1. 结论

**优化已修复一批实际缺陷，但 check.md 的问题尚未全部消除，当前仍不能认定能够完整替换原 C++ 版。**

- 已确认修复：工具回调借用对象的生命周期漏洞；通过 `Agent::InvokeWorkflow` 直接调用组件时的追问、事件包装及响应回填；工具参数 tuple 顺序；宿主模型首轮增量流；PromptHook 测试作用域隔离。OHOS 主脚本已补 ArkTS 源文件、宏及 NAPI 链接选项。
- 部分修复：MCP 旧配置、子 Agent 委派、子工作流、Skill。部分入口已经接通，但配置语义、输入输出绑定或运行期行为仍存在差距。
- 明确未实现：`Component::RemoteExecute`、`ResourceManager::RegisterDB`、`Agent::DeleteMemory` 的实际删除行为。**不能把 DeleteMemory 改判为“无需删除的架构差异”**：Rust ReActAgent 内的 ContextEngine 实际会按 sessionId 保留历史。
- 本次新增复现：宿主模型同一会话第二轮调用失败；宿主模型配置丢失；子图输入映射、上下文和输出引用不正确；`AgentConfig.skillDirs` 不生效；禁用 Skill 后既有 Agent 仍向模型暴露该工具；直接运行的工作流不能通过 `Agent::Cancel` 取消。

对“公开 C++ 接口是否都已经实现”，需要分两个层次回答：

1. **声明/定义层面**：对新工程交付的 17 个旧版业务头文件，未发现应由库提供的非纯虚函数只有声明而没有定义；内联函数、模板及宿主应实现的纯虚接口也已分类核对。ArkTS 两个公开函数能编译成 OHOS 目标文件。新增 `openjiuwen.hpp` 使用的 C 函数也均能找到 Rust 定义。
2. **功能/兼容层面**：**没有全部实现**。存在占位实现、未消费配置和未打通的执行路径。“函数能链接”不能等同于“能够替换原接口”。

## 2. 范围和本次验证

### 2.1 公开头文件范围

以 `crates/openjiuwen-capi/include/` 的交付面为主：11 个顶层旧业务头文件，加 `PromptHook.h`、`llm/Message.h` 和 `common/trace/` 下 4 个头文件，共 **17 个**。`nlohmann/json.hpp` 是第三方依赖，不作为 jiuwen 业务接口计数。

原版对应位置为 `src/include/`、`src/common/hook/PromptHook.h`、`src/llm/Message.h`、`src/common/trace/`。另外检查新 C++ 包装头 `capi_include/openjiuwen/openjiuwen.hpp` 及它依赖的 C API。

原版 BUILD.gn 同时公开了 `src` 和 `src/include` 搜索路径。因此本报告的“未发现缺定义”**仅适用于上述交付头文件集合**，不表示原版所有内部类、模块头文件均已移植。

去掉注释、空白和 include guard 差异后，新旧 17 个业务头文件的比较结果：

- 14 个头文件的代码 token 一致。
- `ArktsWrapper.h`：修正原版无条件表达式的 `#elif` 为 `#else`，以及构造参数命名；公开函数签名保持。
- `llm/Message.h`：调整 BaseModel 和 JSON 的包含路径；业务接口保持。
- `ResourceManager.h`：新增 `SkillListItem`、`ListSkills()`、`SetSkillEnabled()`，原有接口保留。

### 2.2 实际执行结果

| 验证 | 本次结果 | 能证明的范围 |
|---|---|---|
| `cargo test -p openjiuwen-capi --offline` | **60/60 通过**，默认并行 | 包括取消唤醒、Tokio worker 内组件等待、宿主增量流及 PromptHook 隔离用例；有既有编译 warning |
| `cargo build -p openjiuwen-capi --release --offline` | **通过** | 当前 Rust CAPI release 静态库可构建 |
| Windows C++ Release 构建 | **通过**，生成 `jiuwen_core.z.dll` | 在独立构建目录引用工程原 CMake target，编译全部 10 个 C++ 源文件并链接当前 Rust 静态库 |
| Windows CTest | **1/1 通过**；selftest 日志含 **38 条 PASS** | 工程现有自测通过；不代表全部公开行为已覆盖 |
| 本次 C++ 专项程序 | 完成；结果见第 4 节 | 只通过公开旧版头文件及 DLL 调用，含正向验证和缺陷复现 |
| OHOS C++ 交叉编译 | **10/10 源文件编译为 `.o` 成功** | 本机 DevEco SDK、`--target=aarch64-linux-ohos`、`-DPLATFORM_CODE=1`；包括真实 ArkTS 分支 |
| ArkTS 业务符号 | `.o` 中存在 `registerArkts`、`invoke` 定义 | 目标文件级定义确认，未替代最终动态库链接验证 |
| 新 C++ 包装头及 C API | `openjiuwen.hpp` 语法编译通过；**73 个 C 函数声明均找到 Rust 定义**；包装头调用的 35 个 C 函数均有定义 | C API 名称级声明/定义匹配；不等于逐接口运行验证 |
| OHOS 最终 `.so` 链接、加载及 tvservice 真机联调 | **本次未执行** | 不给出已通过结论 |

Windows 本次使用独立 CMake 构建目录，没有直接运行会删除原 `build-windows` 目录的 `build-windows.ps1` 全流程。复用了其工具链环境初始化，避免影响已有构建目录。

## 3. check.md 逐项复核

原 check.md 有 8 个编号问题，另有 PromptHook 测试隔离及报告/占位实现的附加结论。下表全部覆盖。

| 原问题 | 本次判断 | 当前证据及限制 |
|---|---|---|
| 1. C++ 工具回调取消后悬空指针 | **原问题已修复** | `callback_tool.rs:77` 的 ChannelSlot 持有 session 字符串、sender、Arc 状态；`run_blocking_with_channel:212` 不再把借用的 channel 变为跨线程裸指针。`InvokeGuard:167` 取消 broker 等待。`cancelled_dispatch_resolves_the_wait_as_cancelled` 本次通过。未运行 sanitizer，结论针对原指出的生命周期问题。 |
| 2. Component::WaitForUserInput 三处断点 | **直接 InvokeWorkflow 路径已修复；其他路径仍有限制** | 等待转到独立 OS 线程；`lib.rs` 输出旧协议包装；`component_bridge.cpp:235` 登记待回填请求。专项实测收到 `type=interaction`、`inputType="0"`，Submit 返回 0，组件拿到 `accepted`。作为 Agent 工具执行的工作流仍没有会话和流上下文，见 4.7；直接工作流取消仍失败，见 4.6。 |
| 3. 工具参数类型/描述颠倒 | **已修复** | `tool_bridge.cpp` 与 `registry.cpp` 现在按名称、描述、类型、必填取值。输入 `("id","target control ID","string",true)`，schema 的 type 为 `string`、description 为原描述。现有自测也已修正。 |
| 4. MCP 不识别旧配置 | **部分修复** | `registry.cpp:767` 已识别 `toolServers`，转换多服务器及 headers/启用状态；旧格式 inactive 用例返回成功。但 timeout、sslKey 被丢弃，客户端证书被映射到 CA 字段，见 4.5。本次未连接实际 MCP 服务。 |
| 5. 宿主模型无增量流 | **原增量流问题已修复；宿主模型整体仍不兼容** | `ModelStreamTrampoline:596` 向 `BaseModel::Invoke` 传真实回调；Rust HostStream 分段转发。专项首轮实际收到 `first`、`second` 两段且没有重复。但第二轮 JSON 空值转换失败、配置丢失，见 4.1、4.2。 |
| 6. 子 Agent 不转发交互/取消 | **已补实现，完整兼容仍待验证** | `registry.cpp` 的 EmitSubAgentChunk、AgentExecuteTrampoline 转发 assistant/interaction；`agent_bridge.cpp:123` 起登记子委派，CancelSessionDelegations 传递取消；Rust 委派走拥有独立通道的 blocking 调用。现有 delegate 转发单测通过。转发仅覆盖 assistant 增量和 interaction，其他事件被过滤；本次没有完成父子 Agent 的真实 UI 追问/取消端到端验证，不能写成全事件等价转发。 |
| 7. OHOS 漏编 ArkTS | **WSL 主脚本问题已修复；GN 备选路径仍不完整** | `wsl-shim-ohos.sh:81/87/95` 已补 PLATFORM_CODE、arkts_bridge.cpp、ace_napi.z；本次真实 OHOS 分支编译通过。`cpp/BUILD.gn` 仅补源文件，仍未明确设置 PLATFORM_CODE=1 或 NAPI 依赖，见 4.9。最终链接/真机未测。 |
| 8a. 子工作流没有执行节点 | **仅修复节点类型，功能仍有缺陷** | `component_bridge.cpp:827` 已转 `type=workflow`。但跳过普通组件 trampoline 后未建立子图 C++ RunState、未处理 composite 输入及父节点输出登记。专项复现子图收到父输入、上下文仍为父图、`${sub.value}` 得到空值，见 4.3。 |
| 8b. Skill 未自动挂接 | **部分修复** | `Agent::AddTools:674` 已合并全局已注册的启用 Skill。显式 RegisterSkill 后，新 Agent 能收到工具；但原版构造时处理 `AgentConfig.skillDirs` 的路径仍缺失，运行期禁用也不更新既有 Agent 工具集合，见 4.4。 |
| 附加：PromptHook 并行测试串扰 | **本次未再复现，测试隔离已修复** | `prompt_hook.rs:425` 起为测试轮次绑定独立 task scope；本次默认并行 60/60，通过原来失败的两个用例。这个结果不扩大为所有生产并发场景已验证。 |
| 附加：报告过度乐观；RemoteExecute/RegisterDB/DeleteMemory | **问题仍存在，DeleteMemory 的修复说明不成立** | RemoteExecute 固定失败，RegisterDB 丢弃入参返回成功，DeleteMemory 只打日志。现有差距报告虽增加“代码实现不等于兼容”的说明，仍将子图/Skill 写为已闭环，将 DeleteMemory 写为架构差异；这些与本次代码及实测不符。 |

## 4. 仍需处理的接口问题

### 4.1 高：宿主模型在历史消息含 null 时失败

位置：[registry.cpp](../crates/openjiuwen-capi/cpp/src/registry.cpp)，`JsonToBaseMessage` 第 326 行。

```cpp
message->reasonContent = item.value("reasoning_content", std::string());
```

Rust `BaseMessage.reasoning_content` 是 `Option<String>`，空值会序列化成 `null`（`openjiuwen-core/src/models/message.rs:23`）。nlohmann 的 `value(key, default)` 仅在 key 不存在时用默认值，遇到 null 不会自动变成空字符串。因此历史 assistant 消息进入此桥时抛出 `type_error.302`。

公开接口复现：注册一个返回普通 AIMessage 的宿主模型，同一 Agent、同一 sessionId 连续 Invoke。第一次成功，第二次返回 **13101**，日志为 `type must be string, but is null`。这也会影响出现历史 assistant 消息的后续工具推理轮次。

建议按字段类型显式处理 null，并检查同一转换函数内其他 nullable 字段；回归应覆盖多轮会话和 tool-call 历史，不能只有首轮模型调用。

### 4.2 高：RegisterModel 路径丢失宿主 ModelConfig

位置：`model_provider.rs` 的 `HostModelFactory::create:433`、`HostModelClient::build_request:108`；`registry.cpp` 的 `ParseModelRequest:408`。

Rust 工厂忽略 `_model_config`；请求只保留模型名、apiKey、baseUrl、messages 和 tools。C++ 侧重新构建 ModelConfig 时，conf 只填入 `model`。

实测原配置包含 `temperature=0.25` 和 `custom_option="keep-me"`，宿主 creator 实际收到的 conf keys 只有 `["model"]`。所以“Agent EnsureAgent 中把 conf 写入 model_config_obj”并不能证明自定义模型收到了这些配置。

建议跨桥保留完整模型请求配置及原接口必要字段；同时检查 apiKey/apiBase 的内置 HTTP 规范化是否适用于宿主模型契约。

### 4.3 高：子工作流输入、上下文和输出引用错误

位置：`component_bridge.cpp:827` 的子图分支、`:676` 的 ComponentRunTrampoline；`workflow.rs:755` 的 NodeKind::Workflow；`workflow_bridge.cpp:177` 的 RunWorkflowShim。

普通 C++ 节点忽略 Rust 回调传入的 input，按线程内 `CurrentRun()` 解析绑定并写 `nodeOutputs`。子图路径直接在 Rust 递归 `run_plan`，没有创建对应子图的 C++ RunState，也没有把子图结果登记成父节点的输出。

公开接口用例：父图输入为 `value="parent-original"`；composite 节点输入明确设置为 `value="mapped-child"`；子图 leaf 读取 `${user.inputs.value}`；父图 after 读取 `${sub.value}`。

| 观察项 | 预期 | 实测 |
|---|---|---|
| 子图 leaf 输入 | `mapped-child` | `parent-original` |
| 子图 RuntimeContext.workflowConfig.id | `child` | `parent` |
| 父图 after 的 `${sub.value}` | 子图结果 | null，测试打印为 `<not-string>` |
| 外层返回状态 | 应反映正确结果或绑定失败 | SUCCESS，掩盖了数据错误 |

原版 `workflow/builtin_components/SubWorkflowComponent.cpp:40` 复制并设置子图上下文，`:78` 调用 ProcessInputs，`:87` 调用 ProcessOutputs。仅改 Rust 节点类型尚未实现这套语义；还应检查子图复用时组件实例及节点 ID 隔离。

### 4.4 中：Skill 原用法和运行期禁用未闭环

位置：`agent_bridge.cpp:381`、`:674`；`registry.cpp:864`、`:909`；`skill.rs:513`、`:569`。

1. **AgentConfig.skillDirs 未消费。** 原版 `controller/AgentController.cpp:44` 在构造时初始化这些目录；新 Agent 构造只保存配置。实测仅配置 skillDirs 再 AddTools，模型收到的工具中没有该 Skill。显式调用 `ResourceManager::RegisterSkill` 后，新 Agent 的 AddTools 才成功合并 `skill_auditdemo`。
2. **禁用不会移除既有 Agent 的工具定义。** 注册、挂接后调用 `SetSkillEnabled("auditdemo", false)`，同一 Agent 换一个新 sessionId 再 Invoke，模型仍收到 `skill_auditdemo`。实现只更改 Skill 状态/读取行为，没有更新 Agent 已保存的工具集合。这不满足新公开头文件中“是否出现在大模型可选工具列表中”的说明。

建议补齐配置初始化路径，并明确、实现运行期启用/禁用对既有 Agent 的生效方式。

### 4.5 中：MCP 旧配置仅部分兼容

位置：`registry.cpp:489` 起的 LegacyServerToMcpConfig；`openjiuwen-core/src/tools/mcp/mcp_server_config.rs:46`。

- timeout 没有转换/应用，原版以秒控制连接和调用等待。
- sslKey 被明确丢弃，无法保留原客户端证书认证语义。
- 原版 sslCAInfo 是 CA，sslCert/sslKey 是客户端证书/私钥；当前优先将 sslCert 写入内核 `ssl_cert`，而后者定义为 CA PEM 路径。二者含义不相同。

原版依据：`tool_engine/tool_client/config/ConfigParser.cpp:181`、`tool_engine/tool_client/mcp_client/McpSSE.cpp:159` 起。旧格式 inactive 用例通过仅证明结构转换/跳过路径可用；不证明活动服务、超时和 TLS 行为一致。

### 4.6 高：Agent::Cancel 无法取消直接 InvokeWorkflow 的运行

位置：`agent_bridge.cpp:579` 的 InvokeWorkflow、`:646` 的 Cancel；`workflow_bridge.cpp:177` 的 RunWorkflowShim。

InvokeWorkflow 直接调用 `openjiuwen_workflow_run`，未登记到 ReAct 的 active_runs。Cancel 查找的则是 ReAct Agent 运行记录，不能命中这个工作流。

实测在组件追问事件回调中调用 `Cancel(sessionId, requestId)`，返回 **13102**；组件仍等满 1000ms，收到 `responseType=1`（TIMEOUT），而不是 CANCELLED；外层 InvokeWorkflow 最后返回 SUCCESS。本次组件按设计原样回传 UserResponse，因此这里的 SUCCESS 是“取消未作用到工作流”的观察，不是组件把取消响应转换成了成功。

建议统一工作流任务登记/取消路径，并唤醒组件交互等待、调用组件取消回调。

### 4.7 中：工作流作为 Agent 工具执行时，组件流/交互上下文仍缺失

位置：`registry.cpp:181` 的 WorkflowToolInvokeTrampoline，尤其第 214 行：

```cpp
RunWorkflowShim(workflow, userInputs, "", "", "");
```

这里没有传 agentId、sessionId、streamEmitter 或 controller。因此 AddWorkflows/工作流工具触发的组件调用仍无法满足 WaitForUserInput 的上下文条件，StreamOutput 也没有回调终点。**本次直接 InvokeWorkflow 的交互复测通过不能覆盖这条入口。** 此项为静态执行链确认，未另做模型触发工作流的端到端测试。

### 4.8 高：DeleteMemory 是假成功，且“没有记忆可删”依据错误

位置：`agent_bridge.cpp:826`。

实现不执行删除，仅记录日志后返回 SUCCESS。虽然 CAPI 每次创建新的 Session 对象，但 Agent 内的 ReActAgent 和 ContextEngine 被复用：

- `openjiuwen-core/src/single_agent/react_agent.rs:87` 持有 ContextEngine，`:1309` 恢复上下文，`:1557` 更新上下文。
- `openjiuwen-core/src/context/context_engine.rs:164` 持有按 sessionId 索引的 contexts；`:254` 的 recover_context 读取缓存；`:421` 已有 clear_context。
- `openjiuwen-capi/src/agent.rs:507` 锁定并复用 agent_ref 中的 Agent。

实测首轮 Invoke 后执行 `DeleteMemory(sessionId, SHORT_TERM, ALL)` 返回 0，再调用同一会话，仍进入历史 assistant 转换错误；与内存 contexts 未清理的代码证据一致。空 sessionId 的 LONG_TERM 删除同样返回 0，连原版参数校验也未保留。

应将其恢复为“未实现/假成功”跟踪项，并真正连接短期上下文清理及长期记忆删除；无对应长期存储能力时，应给出明确不支持的结果。

### 4.9 中：OHOS GN 备选构建缺少 ArkTS 启用条件

位置：`cpp/BUILD.gn:25` 起。

WSL 主脚本已经修复，且本次以 `-DPLATFORM_CODE=1` 编译全部 C++ 源文件成功。GN 文件只补了 arkts_bridge.cpp，没有显式定义该宏，也没有 NAPI external_deps/链接配置；独立使用此目标时不能由文件本身保证 ArkTS 实现被编入并正确链接。若消费方上层另行注入，仍需由实际构建证明。

本次没有重新交付 OHOS `.so`，因此不推断设备上已有二进制包含这些修复。

### 4.10 其他公开契约差距

以下有明确代码依据，但本次没有为每项增加专项运行用例：

| 接口/配置 | 当前行为及影响 |
|---|---|
| `Component::RemoteExecute` | `component_bridge.cpp:114` 固定 `code=-1`，消息说明未接通远程执行。原云侧路径不能使用。 |
| `ResourceManager::RegisterDB` | `registry.cpp:1031` 丢弃名称和 creator，恒返回 SUCCESS；自定义 DB 不会被注册。 |
| `AgentConfig.promptTemplates`、`mode`、`contextEngineConfig`、`useToolSelector/toolSelectorConfig`、`switchConfig`、`modelRouterConfig` | 当前 agent_bridge 的配置转换未读取这些字段。声明/布局保留，但不能认定相应提示词、模式、上下文、工具选择及模型路由语义实现。 |
| `ComponentConfig.configs.exceptionConfig` | 注册与执行桥未转换 timeout/retry/defaultOutputs/异常分支设置，不能据结构体存在认定异常处理生效。 |
| `Component::NotifyTimeout/NotifyCancel/ProcessStreamInput/GetStreamFilter` | 基类均有定义；但 C++ 组件注册只设置 run/destroy 回调，未把这些宿主覆写方法接入对应调度路径。原版部分基类默认体本来也是空实现，不能把所有空基类函数都误报为新增缺陷；问题在执行桥。 |
| `StreamFilter.filterMap` | 当前 Invoke/InvokeWorkflow 桥未执行该过滤，只使用 mode 标注部分输出；不是原模式/headers 过滤语义的完整实现。 |
| `WorkflowRequest.runOnCloud/workflowVersion` | 直接 InvokeWorkflow 不使用这些字段；远程/按版本执行语义未对齐。 |
| `ClearPromptHooks/RegisterPromptHook` 对既有 Agent | 全局表可修改，但 Agent 使用 EnsureAgent 时的 hook 快照；已有 Agent 不同步更新。属于已记录的兼容限制。 |
| `Workflow(const std::string& IRJson)` | 有定义，但接收 Rust builder 的 card/nodes 格式。原基准 `workflow/interface/WorkflowImpl.cpp:21` 的 IR 构造本身为空；因此不把原版尚未工作的完整 IR 导入能力计成新增回退，也不能宣传为已兼容原云侧 IR。 |

## 5. 公开 C++ 头文件逐个结论

“定义齐备”只评价声明是否有函数体。下表明确区分纯数据类型、宿主扩展接口、库函数和未完成行为。

| 头文件 | 对外接口范围/实现位置 | 审计结论 |
|---|---|---|
| `Agent.h` | 构造、Invoke、InvokeWorkflow、Cancel、AddTools、AddWorkflows、AddAgents、SubmitUserInputResponse、DeleteMemory → `agent_bridge.cpp` | 定义齐备；DeleteMemory 未实现；工作流取消、工作流工具交互、模型及配置问题使整体仅部分兼容。 |
| `AgentStruct.h` | AgentConfig/ModelConfig/Request/Response、交互/流结构和枚举 | 数据声明齐备且与原版 token 一致；部分字段未消费，不能列作“功能全部实现”。 |
| `AnyValue.h` | 构造/析构、赋值、type/typeName → `anyvalue.cpp`；get/get_ptr、判断与容器模板为头内实现 | 未发现缺定义；现有自测覆盖基础值类型。未穷举全部容器/异常行为。 |
| `ArktsWrapper.h` | registerArkts、invoke → `arkts_bridge.cpp`；CallbackContext 头内实现 | 有真实 NAPI 实现；两个函数已在 OHOS `.o` 中确认。仅在 PLATFORM_CODE=1 下存在；最终链接/真机待验证。 |
| `BaseDB.h` | 构造/析构内联；Init/CreateTable/Add/Update/Delete/Query 为纯虚 | 纯虚函数由宿主实现，不应计为库缺定义；但 RegisterDB 无接线，宿主 DB 当前不能通过此注册面被使用。 |
| `BaseModel.h` | BaseMessage/SystemMessage/UserMessage/ToolCallMessage/ToolResultMessage 构造 → `message.cpp`；其余内联；BaseModel::Invoke 纯虚 | 声明/定义齐备；宿主 Invoke 的桥有流式实现，但存在第二轮失败与配置丢失。 |
| `Component.h` | Run、NotifyTimeout、NotifyCancel、ProcessStreamInput、GetStreamFilter、GetConfig、WaitForUserInput、RemoteExecute、StreamOutput、RecordAdditionalInfo → `component_bridge.cpp` | 定义齐备；RemoteExecute 为桩；直接工作流交互已通，流/取消/异常处理链路部分实现。 |
| `ErrorCode.h` | 错误码枚举 | 无需独立实现；枚举保持。不代表所有调用点已保留原错误语义。 |
| `ResourceManager.h` | GetInstance；RegisterTool/MCPServer/Intent/Skill/Component/Workflow/Agent/Model/DB；ListSkills、SetSkillEnabled；注册辅助模板 → `registry.cpp` / 头内 | 定义齐备；RegisterDB 为桩；MCP、模型、Skill 等只能列为部分兼容；Intent 在非 OHOS 返回降级文本，OHOS 业务调用待真机验证。 |
| `Tool.h` | createToolInfo、getToolName/getDescription/getToolInfo、SetAgentId/GetAgentId、WaitForUserInput → `tool_bridge.cpp`；invoke 纯虚 | 未发现缺定义；tuple 修复及交互单测通过；invoke 由宿主实现。 |
| `Workflow.h` | 两个构造、AddComponent/AddConnect/AddConditionConnect/AddSubWorkflow、GetWorkflowImpl/GetWorkflowConfig → `workflow_bridge.cpp` | 定义齐备；普通图基础自测通过，子图数据与上下文仍错误；IR 格式需区分。 |
| `PromptHook.h` | Register/Get/ClearPromptHooks → `prompt_hook_bridge.cpp`；BuildExtraMessages 纯虚 | 未发现缺定义；本轮并行测试通过；对既有 Agent 的快照限制仍在。 |
| `llm/Message.h` | Parameters/Function/AIMessageChunk 及内联合并 | 头内实现齐备；与原版主要差别是 include 路径。 |
| `common/trace/BaseTrace.h` | OnStart/OnEnd/DurationMs → `trace_bridge.cpp`；TraceName/Print/ToSpanView 纯虚，其余默认方法内联 | 未发现缺定义；宿主必须实现其 trace 子类。 |
| `common/trace/SpanView.h` | SpanView 数据结构 | 无需独立实现；与原版 token 一致。 |
| `common/trace/TraceType.h` | trace 类型枚举 | 无需独立实现；与原版 token 一致。 |
| `common/trace/TaskTraceManager.h` | Instance、EndTrace、Push、Cache/FlushCachedTrace、GetTaskTraces、Print/ClearTask、Register/GetFlushers、ListTaskIds、GetTaskTracesAsSpanViews、RecordExternalSpan、FlushToSidecar、SummarizeTask → `trace_bridge.cpp`；Begin/GetRunningTrace 模板在头内 | 未发现默认 trace 开启配置下的缺定义；现有自测及 OHOS 目标文件包含这些实现。本次未单独构建 JIUWEN_DISABLE_TRACE 配置或验证全部统计口径。 |
| 附加：`capi_include/openjiuwen/openjiuwen.hpp` | Runtime/ResourceManager/Workflow/TaskTraceManager/Stream/Agent 等 RAII 包装，均在头内调用 C API | 语法编译通过；35 个 C 被调用函数均有 Rust 定义。它是新接口，不是旧 `jiuwen::` ABI 的替代声明。 |

## 6. 可复查证据与后续顺序

本次生成的本地材料：

- `target/cpp-api-audit/compare_headers.py`、`header-summary.txt`、`header-diff.txt`：17 个新旧业务头文件比较。
- `target/cpp-api-audit/api_probe.cpp`、`CMakeLists.txt`、`build.ps1`、`probe.log`：公开 C++ 接口专项程序、构建及实测。
- `target/cpp-api-audit/cargo-release.log`、`windows-build.log`：当前构建日志。
- `target/cpp-api-audit/build/shim/Testing/Temporary/LastTest.log`：CTest/selftest 结果。
- `target/cpp-api-audit/*.ohos.o`、`*.ohos.log`、`ohos-symbols.txt`：10 个源文件的 OHOS 编译及定义符号。
- `target/cpp-api-audit/check_capi.py`：C 声明和 Rust 定义名称核对。

专项程序是观察/复现程序，**进程 exit 0 不代表兼容检查全部通过**；应读取以下结果。本报告保留关键输出，即使清理 target 仍可查看结论依据：

```text
MODEL: callback=true; configKeys=[model]; deltas=[first, second]; status=0
MODEL_REPEAT: status=13101; host model stream callback failed
MODEL_AFTER_DELETE: delete=0; status=13101
SKILL_EXPLICIT: register=0; status=0; tools=[InteractionTool, skill_auditdemo]
SKILL_DISABLED: status=0; tools=[InteractionTool, skill_auditdemo]
MCP_INACTIVE: 0
INTERACTION: submit=0; status=0; reply=accepted; responseType=0
WORKFLOW_CANCEL: cancel=13102; outer status=0; responseType=1 (TIMEOUT)
SUBWORKFLOW: leaf.value=parent-original; leaf.workflow_id=parent;
             after.value=<not-string>; outer status=0
REGISTER_DB_EMPTY: 0
DELETE_MEMORY_EMPTY: 0
```

建议先修复宿主模型多轮/配置、子图绑定、DeleteMemory 和工作流取消，再补齐 Skill、MCP、工作流工具上下文；随后进行 OHOS 最终链接和 tvservice 端到端验证。RemoteExecute/RegisterDB 及未消费的公开配置应明确为不支持或安排实现，不能继续以成功返回或“接口已有函数体”作为兼容完成依据。
