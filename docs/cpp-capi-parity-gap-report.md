# jiuwen-core 对原 C++ 版功能差距与接口实现状态排查报告

> 历史报告：本报告中“DeleteMemory 无记忆可删”“子图/Skill 已完全闭环”等结论已被 2026-10-14 复核推翻，不能作为当前实现依据。当前结果见 [修复记录](cpp-api-fixes-2026-10-14.md)，修复前证据见 [复核报告](check-review-and-cpp-api-audit-2026-10-14.md)。


- 排查日期：2026-10-12（初版）；同日 P0/P1 补齐落地后**重审更新**（§2.2 逐条核对实现现状）；同日**第二轮补齐**（组件交互/流输出/MCP/子工作流，§2.2 再次更新）；同日**第三轮补齐**（宿主模型/意图/子智能体注入——原"需内核先动"组，§2.2/§2.4/§4.1 再审）；2026-10-13 **第四轮**（check.md 人工复核发现 10 项问题，全部修复后重审，§2.2 口径修正）
- 排查对象：本仓（tv_adapter/jiuwen-core，下称"新工程"）
- 对照基准：`D:\code\jiuwen\hiagent\jiuwen-hiagent\jiuwen_core`（原 C++ 版，下称"原版"）
- 用途：为后续补充优化提供清单与排期依据
- 重审基线：P0×3 + P1×3 全部实施并通过验证（capi 单测 47/47、build-windows.ps1 全 TU 编译 + 26 项自测）；第二轮补齐后 capi 单测 49/49；第三轮补齐（内核 `ModelClientFactory` SPI + capi 三注入面 + shim 三 trampoline）后 capi 单测 **54/54**、build-windows.ps1 复验通过、shim 自测 **37/37**（含宿主模型全链路闭环）；**第四轮（2026-10-13）后 capi 单测 60/60（并行/串行双跑通过）、build-windows.ps1 复验通过、shim 自测 37/37**

## 0. 总体结论

新工程**不是对原版的逐类移植**：

1. 内核基准是 Java `com.openjiuwen.core`（见 `openspec/specs/core-rust-sink/spec.md`），原 C++ 的能力只有 Java/Python 同源具备的部分才会出现在 Rust 内核里；
2. 旧 `jiuwen::`/`common::` C++ ABI 由 `crates/openjiuwen-capi/cpp`（shim 层，10 个 .cpp）维持，转发到 Rust 内核。

因此"缺失"分三层：

| 层 | 含义 | 处置建议 |
|---|---|---|
| 内核真缺 | Rust 内核没有对应能力 | 按 tvservice 诉求排期补 |
| shim 桩化 | 内核有能力，但旧 ABI 调用方拿不到 | shim 接线，工作量小 |
| 有意裁剪 | 文档明确"当前未用，待排期" | 保持跟踪 |

## 1. 功能模块对比（原版 src/ 20 个模块）

### 1.1 汇总表

| # | 原版模块 | 状态 | 新工程对应 | 主要差距 |
|---|---|---|---|---|
| 1 | agent_ir（WorkflowIRBuilder） | ❌ 完全缺失 | 无 | 云侧工作流 IR 构建整链未迁移 |
| 2 | cloud_edge_collab | ❌ 完全缺失（桩） | cpp/README 七：RemoteExecute 返 -1 | 端云协同执行/响应解析全无 |
| 3 | common/converter | ✅ 能力覆盖 | `core/src/common/utils.rs` + serde | 载体差异，无功能缺口 |
| 4 | common/hook（PromptHook） | ✅ 已覆盖 | `capi/src/prompt_hook.rs` + `cpp/prompt_hook_bridge.cpp` | 快照注册折衷（文档化） |
| 5 | common/http | ✅ 能力覆盖 | reqwest + `common/security.rs` | 无 |
| 6 | common/intent | ✅ 已覆盖（重构） | `controller/modules/intent_recognizer.rs` | 提示词模板式解析未 1:1，被 LLM 工具循环式取代 |
| 7 | common/interaction | ✅ 已覆盖 | `session/interaction.rs` + `capi/src/interaction.rs` + shim InteractionTool | Tool 面与 Component 面均已接通（✅ 2026-10-12 第二轮：`openjiuwen_interaction_wait`） |
| 8 | common/router（MF/ModelRouter） | ❌ 完全缺失 | 仅 `capi/include/AgentStruct.h` 存结构体 | 模型池路由/难度感知/fallback 链全无 |
| 9 | common/stream | 🟠 部分覆盖 | `session/stream*.rs`、`graph/stream_*`、`common/message_queue` | xiaoyi 调试树、StreamMode 多模式过滤 API |
| 10 | common/threadpool | ✅ 能力覆盖 | tokio + `graph/pregel/task.rs` | 无 |
| 11 | common/trace | ✅ 大部分覆盖 | `session/tracer/` + `capi/src/trace.rs` + `trace_bridge.cpp` | token 统计已补齐（✅ 2026-10-12，llm_usage chunk 账本） |
| 12 | common/uuid | ✅ 能力覆盖 | uuid crate | 无 |
| 13 | common/validator | ✅ 能力覆盖（异构） | serde + `common/schema.rs` | 功能等价，无 1:1 类 |
| 14 | context_engine | 🟠 部分覆盖（重构） | `context/` + `memory/` 三引擎 + `store/` | 变量 KV、IntentHeap/画像 embedding 召回、意图总结/对话状态 |
| 15 | controller | 🟡 大部分覆盖（重构） | `controller/` + `duplexagent/` + `single_agent/` + `multi_agent/` | plan-execute、WorkflowTask、Summary、CallSkill、HistoryMsgDecoder |
| 16 | llm | 🟡 大部分覆盖 | `models/model_clients/` + message_chunk/chunk/merge_utils | Xiaoyi 专用客户端；GLM/DeepSeek 差异格式分支 |
| 17 | resource_manager | ✅ 大部分覆盖 | `runner/resource.rs` + `capi/registry.rs` + `capi/skill.rs` + shim `registry.cpp` | skill×3、MCP、RegisterModel/Intent/Agent 均已实现（✅ 2026-10-12 三轮）；仍桩：RegisterDB |
| 18 | skill | ✅ 已覆盖（capi 层） | `capi/src/skill.rs`（SkillLoader + DynamicSkillTool 语义移植）+ shim 转发 | 工具化闭环、启用开关、资源路径校验、MergeSkillTools 自动挂接（✅ 2026-10-13 第四轮，check.md P8b）；沙箱热同步/Validator 仍缺 |
| 19 | tool_engine | 🟠 部分覆盖（超集+缺口） | `tools/mcp/`（sse/stdio/streamable/openapi/task）+ `tools/tool_info.rs` | ToollerySelector、McpSystemClient、IntentCustomClient |
| 20 | workflow/DAGEngine | ✅ 已覆盖（重构） | `graph/pregel/` + `workflow/engine.rs` + `workflow/components/` | 无 C++ DAG 原语 1:1（架构替换）；`AddSubWorkflow` 已实现（✅ 2026-10-12 第二轮）；jiuwen.workflowComposite → type=workflow 子图节点转换已补（✅ 2026-10-13 第四轮，check.md P8a） |

### 1.2 六大真缺口（按业务影响排序）

1. **模型路由/故障转移**（common/router）：MF 权重矩阵路由、难度感知（LambdaDifficulty）、聊天分类器、候选模型池 + fallback 链全无。新工程一个 agent 只配一个 model client。`ModelRouterConfig`/`RouterType` 结构体在 `capi/include/AgentStruct.h` 保留但零消费（`agent_bridge.cpp` 不读取 `modelRouterConfig`/`switchConfig.modelRoute`）。
2. **ToollerySelector 工具语义选择**（tool_engine/tool_selector）：无 embedding 语义选工具能力（仅有 TaggedRegistry 的 tag 匹配与 `plugin/builtin.rs` 的 BuiltinToolSearch）。`ToolSelectorConfig.useToollery` 零消费。
3. ~~**skill 动态工具化闭环**~~（**✅ 2026-10-12 已完成，capi 层实现**）：`capi/src/skill.rs` 精确移植原版 SkillLoader/DynamicSkillTool 语义（目录扫描上限 1000/同名 keep-first/frontmatter 解析/资源路径校验/`skill_<name>` 工具注册/disabled 只翻集合不移工具），shim 三桩（RegisterSkill/ListSkills/SetSkillEnabled）已转发激活。**未按 §3.1 预判走内核层**——`single_agent/skills.rs` 未动。仍缺：沙箱热同步（SyncSandboxSkills）、SkillValidator、PythonConfig/NodeConfig。
4. **plan-execute 任务模式 + Summary 结果总结**（controller/task）：`AgentType::PLAN_EXECUTE` 枚举保留但内核无实现路径（grep 零命中）；任务完成后用 LLM 总结结果给用户（Summary.h 的 GenerateSummary/GenerateCommand）无对应。另缺 handler/CallSkill、utils 的 HistoryMsgDecoder/DuplicateDetectUtils。
5. **端云协同 + 云侧工作流 IR**（cloud_edge_collab + agent_ir）：`RemoteExecute`/`WorkflowRemoteExecute`/三类响应解析整块缺失；从云端 flowId/WorkflowCloud 列表构建工作流 IR 的适配层未迁移。shim 有意桩化，README 注明"tvservice 当前未用"。
6. **C++ 特有上下文能力**（context_engine）：IntentHeap/用户画像 embedding 检索（GetRelevantRequestIdsByEmbedding）、上下文变量 KV（AddVariables/GetVariables）、GetUserIntentSummary/GetConversationStatus。

### 1.3 反向超集（新工程有、原版无，不计入缺口）

a2a 协议栈、multi_agent（handoff/hierarchical 团队）、memory 三引擎（lite/graph/long_term/dreaming）、store 体系（sqlite/kv/vector/embedding/reranker）、models/generation（图像/音频/视频生成）、plugin 运行时、三语言绑定（jni/napi/py）、openjiuwen-harness（coding agent 框架）、MCP stdio/streamable-http/openapi/playwright 客户端。

## 2. 公开头文件接口实现审计（capi/include/ → cpp/src/）

16 个头文件（vendor 的 nlohmann/json.hpp 除外）逐一与 `cpp/src/` 10 个实现文件 + `shim_selftest.cpp` 交叉核对。

### 2.1 完整实现的头文件（10 个）

AgentStruct.h、AnyValue.h（~34 接口，anyvalue.cpp）、BaseDB.h（纯虚由消费方实现）、BaseModel.h（message.cpp）、ErrorCode.h、PromptHook.h（prompt_hook_bridge.cpp）、common/trace/BaseTrace.h、SpanView.h、TraceType.h、llm/Message.h。

其中经 shim_selftest 37 项断言覆盖：AnyValue 全家族、消息角色族、ToolInfo::createToolInfo、RegisterTool/Component/Workflow、Agent::InvokeWorkflow/AddTools、PromptHook 三函数、trace 导出链路、Workflow 建图三接口、宿主模型全链路（RegisterModel → `conf["model_provider"]` → 宿主 `BaseModel::Invoke` → 流式回传）、RegisterIntent / RegisterAgent / AddAgents 错误码。

**附注（check.md P3，2026-10-13 修复）**：`ToolInfo::createToolInfo` 的参数 tuple 顺序曾为（名称、类型、描述、必填）——与原版及 tvservice 的（名称、描述、类型、必填）颠倒，生成的 schema `"type"` 字段填了描述文本；且旧自测用了同样的颠倒顺序故未暴露。第四轮已修正（tool_bridge.cpp / registry.cpp 两处 + selftest 断言改为能暴露回归的正序用例）。

### 2.2 未实现/存疑接口（6 个头文件，20 条接口；2026-10-12 三轮补齐后重审）

分类口径：a = 有声明无实现体；b = 有实现但假成功/固定返回/占位；c = 部分实现带未完成标记。
重审结论（按接口计，ArktsWrapper 为 2 条，2026-10-13 第四轮后）：**17 条已实现/对齐、1 条架构差异改判（DeleteMemory）、2 条维持桩（RemoteExecute、RegisterDB）**。

**口径修正（check.md 第 10 条，2026-10-13）**："已实现/对齐"指代码落地且通过 capi 单测/shim 自测，**不等于已完成兼容验证**。第三轮曾据单测判"已实现"的组件交互（WaitForUserInput 三缺陷：block_on 嵌套 / 事件缺 tvservice 包装 / 回填 13001）、MCP 旧配置（toolServers 返回 11001）、工具参数顺序（描述/类型颠倒）、宿主模型增量流（单 chunk 降级）、子 Agent 交互与取消（不转发），经 check.md 黑盒复测均为实际缺陷——已于第四轮全部修复（见下表各行标注）。此后结论一律区分"已实现（代码+单测）"与"已完成兼容验证"；**真机/tvservice 端到端验证仍未做**。

| 头文件 | 桩接口 | 位置 | 状态（2026-10-13 第四轮重审） |
|---|---|---|---|
| ArktsWrapper.h | `registerArkts` / `invoke` | ArktsWrapper.h:57/59 → arkts_bridge.cpp | **✅ 已实现（第三轮）**：`arkts_bridge.cpp` NAPI 移植（376 行），`invoke("intentExecute", payload)` 支撑 RegisterIntent 桥；非 OHOS 宿主机验证路径保持哑分支。第四轮补 OHOS 构建脚本缺口（wsl-shim-ohos.sh 漏编 arkts_bridge.cpp / 未启用 PLATFORM_CODE=1，check.md P7）——已补源文件 + 宏 + `-lace_napi.z`，**NAPI 交叉编译与真机验证待 WSL 构建机** |
| Agent.h | `AddAgents(vector<string>)` | Agent.h:71 → agent_bridge.cpp:596 | **✅ 已实现（第三轮）**：逐名查注册表（未注册 → GET_AGENT_INFO_FAILED、空/名字空 → AGENT_NAME_IS_EMPTY，对齐原版 AgentController.cpp:351-377）+ `EnsureAgent` + 委派工具挂接（`openjiuwen_react_agent_add_registered_tool`，工具名 = 智能体名）。第四轮补 AddTools 的 MergeSkillTools 合并（check.md P8b） |
| Agent.h | `DeleteMemory(...)` | Agent.h:86 → agent_bridge.cpp:681 | **✅ 改判架构差异（第三轮）**：原版拆 SHORT_TERM→DeleteConversation / LONG_TERM→contextEngine 删除两路；capi 会话即建即毁、无持久记忆面 → 幂等 SUCCESS + INFO 日志（消费方自管记忆），非存根。check.md 确认现状：仍是记录日志并返回成功（架构差异，保持） |
| Component.h | `WaitForUserInput(...)` | Component.h:176 → component_bridge.cpp:61 | **✅ 已实现（第二轮；第四轮修复三缺陷，check.md P2）**：经 C ABI `openjiuwen_interaction_wait` 接通 InteractionBroker；第四轮修复——(a) 等待改专用 OS 线程 `block_on`（原在 Tokio 上下文内嵌套 block_on 报错）；(b) 事件补 `{"type":"interaction","data":...}` tvservice 包装；(c) `InteractionEmitTrampoline` 登记 PendingInteractions（scope 携带 controller，InvokeWorkflow 传入），`SubmitUserInputResponse` 据表路由（原返回 13001 unknown requestId）；无流回调上下文时显式 ERROR |
| Component.h | `RemoteExecute(...)` | Component.h:191 → component_bridge.cpp:113 | b：恒返 -1。端云协同未下沉（维持桩） |
| Component.h | `StreamOutput(...)` | Component.h:201 → component_bridge.cpp:129 | **✅ 已实现（第二轮）**：读组件流作用域（InvokeWorkflow 流回调）投递 StreamData；无回调时丢弃 + 一次性 WARN |
| Component.h | `RecordAdditionalInfo(...)` | Component.h:208 → component_bridge.cpp:153 | **✅ 对齐原版（改判）**：原版本体即 no-op（Component.cpp:153-164 两路都 return true）；shim 同语义，非 DEBUG_OFF 时多打一条 debug 日志 |
| Component.h | `ProcessStreamInput(...)` | Component.h:151 → component_bridge.cpp:40 | **✅ 对齐原版（改判）**：基类默认体语义一致（旧内核投流队列需引擎流总线驱动，capi 引擎单次输入执行无数据源，空处理等价）；子类覆写不受影响 |
| ResourceManager.h | `RegisterMCPServer` | ResourceManager.h:72 → registry.cpp:552 | **✅ 已实现（第二轮；第四轮补旧配置兼容，check.md P4）**：`openjiuwen_resource_register_mcp_server` → 内核 `add_mcp_server`；第四轮新增双格式——旧 `{"toolServers":{...}}`（原版 ConfigParser wire）经适配层转换（server_path=url+endpoint、isActive=false 跳过、headers→auth_headers、sslVerify→verify_ssl、sslCert/sslCAInfo→ssl_cert；timeout/sslKey 无内核载体），新格式直传。原旧配置实测返回 11001 missing field server_id，已消除 |
| ResourceManager.h | `RegisterIntent` | ResourceManager.h:79 → registry.cpp:573 | **✅ 已实现（第三轮）**：转发 `openjiuwen_resource_register_intents`；OHOS 上经 `ArktsWrapper().invoke("intentExecute", payload)` 回调宿主 ArkTS（空回复落 "Call intent tool finished"，原版同款）；缺 intentName → INVALID_PARAM（对齐原版） |
| ResourceManager.h | `RegisterSkill` | ResourceManager.h:86 → registry.cpp:595 | **✅ 已实现**：转发 `openjiuwen_skill_register`（capi/src/skill.rs：扫描/keep-first/幂等重注册）。第四轮补 MergeSkillTools：`openjiuwen_skill_enabled_tool_names` + `Agent::AddTools` 自动并入已启用 skill 工具（check.md P8b），配置 skillDirs 即可被 Agent 感知 |
| ResourceManager.h | `ListSkills` | ResourceManager.h:91 → registry.cpp:615 | **✅ 已实现**：转发 `openjiuwen_skill_list`，填 `vector<SkillListItem>` |
| ResourceManager.h | `SetSkillEnabled` | ResourceManager.h:96 → registry.cpp:640 | **✅ 已实现**：转发 `openjiuwen_skill_set_enabled`（接受 `skill_` 前缀） |
| ResourceManager.h | `RegisterAgent` | ResourceManager.h:125 → registry.cpp:698 | **✅ 已实现（第三轮；第四轮补交互/取消转发，check.md P6）**：本地 AgentCreators 登记 + `openjiuwen_resource_register_agent_delegate` 委派工具；名字空 → AGENT_NAME_IS_EMPTY。第四轮：AgentExecuteTrampoline 把子 Agent 流事件（增量/interaction）经 `openjiuwen_tool_emit_stream_chunk` 转发到父会话（对齐原版 CallSubAgent.cpp:43），父 Cancel 经委派登记表定向取消子 Agent（通道关闭亦触发，递归传递孙代）；interaction 登记改 insert-if-absent，子侧路由不被父覆盖 |
| ResourceManager.h | `RegisterModel` | ResourceManager.h:133 → registry.cpp:734 | **✅ 已实现（第三轮；第四轮补增量流，check.md P5）**：`openjiuwen_resource_register_model_provider` → capi `HostModelClient` 实现内核 `ModelClientFactory`；`conf["model_provider"]` 指定注册名即选中。第四轮新增流式入口 `openjiuwen_resource_register_model_provider_stream`（emit 增量回调 + `ModelStreamTrampoline` 把 `BaseModel::Invoke(content, callback)` 的流回调逐 chunk 透传，返回值落收尾 chunk 不重复已流出文本）——宿主模型不再单 chunk 降级（TTS 首音延迟问题） |
| ResourceManager.h | `RegisterDB` | ResourceManager.h:142 → registry.cpp:759 | b：恒返 SUCCESS。上下文引擎 DB 层未下沉（维持桩） |
| Tool.h | `WaitForUserInput(...)` | Tool.h:103 → tool_bridge.cpp:42 | **✅ 已实现（第四轮修复生命周期，check.md P1）**：经 `openjiuwen_tool_wait_for_user_input` 接通 InteractionBroker；TLS 槽只存 owned 数据（session id / 流发送端 / 取消状态），`&dyn ToolSessionChannel` 借用不进 spawn_blocking——修复 Agent 取消后阻塞任务访问已释放 Session 的悬空指针；InvokeGuard 在 future drop 时置取消 + 唤醒 broker 等待 |
| Workflow.h | `AddSubWorkflow(workflowId)` | Workflow.h:68 → workflow_bridge.cpp:155 | **✅ 已实现（第二轮）**：可达性保障——已注册则通过，本地有定义而未注册时兜底补注册，未知 id 显式返回 false。第四轮补 jiuwen.workflowComposite → `type:"workflow"` 子图节点转换（`RegisterWorkflowNode`，ref = configs.fields[reference][id]，check.md P8a）——此前统一生成普通组件节点，子工作流实际不执行 |
| TaskTraceManager.h | `SummarizeTask` token 字段 | TaskTraceManager.h:144 → trace_bridge.cpp:331 | **✅ 已实现**：shim 解析 `llm_usage` chunk 入账本（累加 + 单次 max），SummarizeTask 填充 5 个 token 字段，ClearTask 清账 |

原"最危险的三条"处置结果：**AddSubWorkflow、StreamOutput、RegisterAgent 三条均已真实现**（第二/第三轮）。

**附带观察**：`TaskTraceManager::PrintTaskTree`（trace_bridge.cpp:153）只做平铺打印，未按 parentTraceId 组树，属简化。

### 2.3 README 与代码两处漂移（✅ 2026-10-12 已修正）

1. cpp/README.md 桩清单曾列 `SubmitUserInputResponse` 为存根——实际 `agent_bridge.cpp:631` 已真实转发 `openjiuwen_react_agent_submit_user_input_response`；
2. cpp/README.md 八.1 曾称 `Agent::Invoke` 只回单条 MESSAGE_END——实际 `agent_bridge.cpp:380-433` 已支持 llm_output 分块 + interaction 事件的 PARTIAL_CONTENT 流式回调。

（两项均为交互工具链优化落地后文档未同步；本次已连同桩清单/折衷清单/TODO/单测计数一并修正。）

### 2.4 头文件接口补齐的分层归属（接口级逐条视角）

§3 是功能模块级的分层；本节从**接口补齐**视角逐条回答：把 §2.2 的 20 条未实现接口补齐，各自要动哪一层。判断依据包含对内核与 capi 现状的核查（capi 模块面：agent/agent_delegate/callback_tool/component/intent/interaction/model_provider/prompt_hook/registry/resource/runtime/trace/workflow，共 13 个——第三轮新增 model_provider/intent/agent_delegate 三面；无 memory 面）。

**第一组：仅 shim 接线（capi 导出面已就绪，5 条）**

| 接口 | capi 既有面 | 重审状态（2026-10-12 第二轮后） |
|---|---|---|
| Tool::WaitForUserInput | `capi/src/interaction.rs`（InteractionBroker register/submit/cancel） | **✅ 已完成**（新增 `openjiuwen_tool_wait_for_user_input` + shim 真实现） |
| Component::WaitForUserInput | 同上 | **✅ 已完成（第二轮）**：新增 `openjiuwen_interaction_wait`（emit 回调形态，session 由 RuntimeContext 提供），shim 经组件流作用域接通 |
| Component::StreamOutput | capi agent 流事件面（llm_output 分块 + interaction 事件，`agent_bridge.cpp:380-433` 已在消费） | **✅ 已完成（第二轮）**：InvokeWorkflow 流回调透传为组件流作用域，节点 Run 内直接投递 |
| Workflow::AddSubWorkflow | capi workflow 面的 `type:"workflow"` 子流程节点 + workflow registry | **✅ 已完成（第二轮）**：可达性校验 + 兜底补注册 |
| TaskTraceManager::SummarizeTask token 字段 | token 用量已在流事件面（`llm_usage` chunk） | **✅ 已完成**（shim 账本：累加 + 单次 max，ClearTask 清账） |

**第二组：capi 补薄导出面 + shim 接线（内核能力已有、capi 缺面）**

| 接口 | 内核既有能力 | 重审状态（2026-10-12 第三轮后） |
|---|---|---|
| Agent::AddAgents、ResourceManager::RegisterAgent | ~~`multi_agent/teams/`（SupervisorAgent/hierarchical）~~ | **✅ 已完成（第三轮，归属修正）**：不走 multi_agent 团队，而是 capi 新增 agent 委派面（`openjiuwen_resource_register_agent_delegate`，capi/src/agent_delegate.rs：`AgentDelegateTool` 包装子 agent 工具）+ shim `AgentExecuteTrampoline`（消费方 creator 建子 Agent、独立会话同步 Invoke）；AddAgents 挂委派工具 |
| ResourceManager::RegisterMCPServer | `tools/mcp/mcp_server_config.rs` + `runner/resource.rs` `add_mcp_server` | **✅ 已完成（第二轮）**：新增 `openjiuwen_resource_register_mcp_server` + shim 转发 |
| Component::ProcessStreamInput | 内核会话输入/中断能力（session/interaction） | **改判对齐**：基类默认体与原版语义一致（引擎无流输入数据源时空处理等价），非缺口 |
| Component::RecordAdditionalInfo | trace/span metadata 机制已有 | **改判对齐**：原版本体即 no-op，非缺口 |

**第三组：需动 Rust 内核（或以内核工作为先决；原 10 条，三轮落地后剩 2 条维持）**

| 接口 | 为什么绕不开内核 | 重审状态（2026-10-12 第三轮后） |
|---|---|---|
| Component::RemoteExecute | 端云协同内核全无（见 §3.1） | 维持 |
| RegisterSkill / ListSkills / SetSkillEnabled | ~~以 skill 工具化闭环为先决~~ | **✅ 已完成，归属修正（第一轮）**：未动内核，capi 层新建 `capi/src/skill.rs` 完整移植 SkillLoader/DynamicSkillTool 语义（对内核的依赖仅 ResourceMgr add_tool/remove_tool 既有面） |
| Agent::DeleteMemory | ~~内核删除能力零散~~ | **✅ 改判架构差异（第三轮）**：capi 会话即建即毁、无持久记忆面（消费方自管），幂等 SUCCESS + INFO 日志；若未来内核补统一删除入口（graph 有 `GraphDeleteRequest`、lite 无删除操作）可再升级 |
| ResourceManager::RegisterModel | ~~需内核补"外部模型回调注入"机制~~ | **✅ 已完成（第三轮）**：内核补了最小 seam——`models.rs` 新增 `ModelClientFactory` trait + `register_factory`/`get_factory` 全局注册表（`create_model_client` 按 `client_provider` 精确→大小写不敏感查找），capi `HostModelClient` 实现该 trait（`spawn_blocking` 经 `openjiuwen_json_call_fn` 回调 C++ trampoline）。**依赖方向**：内核只定义 trait/注册点并 `pub use` 再导出，不依赖 capi——无倒挂 |
| ResourceManager::RegisterDB | 同上，外部 DB 注入机制（条件性） | 维持 |
| ResourceManager::RegisterIntent | ~~内核意图识别为内置 toolkits，无外部 intent 配置注入面~~ | **✅ 已完成（第三轮）**：未动内核意图模块，capi `IntentTool`（intent.rs）以回调工具形态注册（`openjiuwen_resource_register_intents`）；执行链 OHOS → `ArktsWrapper().invoke("intentExecute")`（arkts_bridge.cpp NAPI 移植），非 OHOS 返回提示文本（原版同款） |
| ArktsWrapper::registerArkts / invoke | ~~语义为 ArkTS 回调注入，具体分层需先确认 tvservice 使用语义~~ | **✅ 已实现（第三轮）**：`arkts_bridge.cpp` 从原版 NAPI 代码移植（registerArkts 持全局 ArkTs 回调、invoke 组 napi_env 调用），支撑 RegisterIntent |

**对照**：第三组原 10 条中，skill×3 在第一轮落地（capi 层）、ArktsWrapper×2 与 RegisterModel/RegisterIntent/DeleteMemory/AddAgents(RegisterAgent) 在第三轮落地或改判。剩余真缺口：RemoteExecute/RegisterDB，与 §3.1 一致。**本轮验证**：capi 单测 54/54、shim 自测 37/37（宿主模型全链路：`DemoHostModel` 经注册 provider → react 引擎 → trampoline → `BaseModel::Invoke` 收到 `content["messages"]` → AIMessage JSON 回流 → 流式 PARTIAL_CONTENT 回传消费方）。

## 3. 缺口分层归属：哪些补充优化需要动 Rust 内核层

判断口径：以 Rust 内核（crates/openjiuwen-core）是否已具备对应能力为界，把 §1/§2 的缺口分为三层。后续排期时，"需补内核"意味着 Rust 侧功能开发 + 测试（工作量大头）；"接线层"意味着内核不动，改 capi 导出面和/或 cpp shim；"纯 cpp/文档"连 capi 都不动。

### 3.1 需补 Rust 内核层（内核无对应能力）

| 缺口 | 内核现状 | 需补充内容 |
|---|---|---|
| 模型路由/故障转移（common/router） | 无。一个 agent 只配一个 model client | 路由决策、候选模型池、fallback 链；落地 `AgentStruct.h` 中 `ModelRouterConfig` 的语义 |
| ToollerySelector 工具语义选择 | 无 embedding 选工具算法（仅 TaggedRegistry tag 匹配 + 插件搜索） | 语义检索选工具算法；embedding 基础设施内核已有（`store/embedding`），缺的是选择器本身 |
| skill 工具化闭环 | ~~`single_agent/skills.rs` 仅登记元数据~~ | **✅ 2026-10-12 已完成（capi 层，未动内核）**：`capi/src/skill.rs` 承载"技能 → LLM 可调用工具并注入技能 body"桥 + 启用开关；仍缺沙箱热同步、SkillValidator、PythonConfig/NodeConfig |
| plan-execute 任务模式 | `AgentType::PLAN_EXECUTE` 无实现路径 | Planner/PlanExecuteTask 执行器体系 |
| Summary 结果总结 | 无任务级 LLM 总结 | GenerateSummary/GenerateCommand 能力 |
| 端云协同 + 云侧工作流 IR | 无 RemoteExecute/WorkflowRemoteExecute/云侧 IR 构建 | 整块内核能力 + 云协议客户端 |
| C++ 特有上下文能力 | context_engine 无对应 | IntentHeap/用户画像 embedding 召回、上下文变量 KV（AddVariables/GetVariables）、意图总结/对话状态 |
| WorkflowTask（workflow 作为 controller 任务类型） | TaskExecutorRegistry 可扩展但未注册 workflow 执行器 | 内核注册一个 WorkflowTaskExecutor（小改，但属内核层） |
| ~~外部模型/DB 注入面（条件性）~~ | ~~架构上模型按 configure 直连、store 自带~~ | **✅ 2026-10-12 模型面已完成**：内核 `ModelClientFactory` SPI（trait + 全局注册表，`models.rs` pub use 再导出）+ capi `HostModelClient` 注入，`RegisterModel` 真生效（消费方 `conf["model_provider"]` 指定注册名）；DB 面维持（仅当 tvservice 要求 `RegisterDB` 真生效时再补，架构上 store 自带） |
| HistoryMsgDecoder/DuplicateDetectUtils | 零对应 | 若 tvservice 依赖再补 |

### 3.2 capi/shim 接线层（内核能力已有，缺暴露面或转发）

| 缺口 | 内核既有能力 | 待做 | 重审状态（2026-10-12 第三轮后） |
|---|---|---|---|
| Tool/Component::WaitForUserInput | `session/interaction.rs` + `capi/src/interaction.rs`（InteractionBroker） | shim 接线 | **✅ 两面均已完成**（Tool 面走 TLS 通道；Component 面走 `openjiuwen_interaction_wait` emit 回调 + 组件流作用域） |
| Component::StreamOutput 流式输出 | capi 已有流式事件面（`agent_bridge.cpp:380-433` 已消费 llm_output 分块 + interaction 事件） | shim 把事件流接到组件 StreamOutput 投递 | **✅ 已完成**（InvokeWorkflow 流回调 → 组件流作用域 → StreamOutput 直接投递；无回调丢弃 + WARN） |
| Workflow::AddSubWorkflow | 内核已有 workflow 子流程节点（`workflow/components/flow/workflow_comp.rs`） | shim 把旧调用翻译成 capi 节点 `type:"workflow"` 配置 | **✅ 已完成**（可达性校验 + 兜底补注册） |
| RegisterAgent/Agent::AddAgents | ~~`multi_agent/teams/`（SupervisorAgent/hierarchical 委派）~~ | ~~capi 补子 agent 注册/挂载导出面 + shim 打通 AgentCreators 死表~~ | **✅ 已完成（第三轮）**：capi `agent_delegate.rs` 委派工具面（`openjiuwen_resource_register_agent_delegate`）+ shim `AgentExecuteTrampoline` + AddAgents 挂接（错误码对齐原版） |
| RegisterIntent | ~~内核意图识别为内置 toolkits，无外部注入面~~ | ~~需内核注入点 + capi 面~~ | **✅ 已完成（第三轮）**：capi `intent.rs` 回调工具形态（`openjiuwen_resource_register_intents`）+ OHOS `ArktsWrapper().invoke("intentExecute")` 桥 |
| SummarizeTask token 统计 | token 用量已由内核以 `llm_usage` chunk 透传到流事件面 | shim 解析填充 5 个 token 字段 | **✅ 已完成**（llm_usage 账本） |

### 3.3 纯 cpp/文档层（无内核、无 capi 改动）

✅ 2026-10-12 全部完成：README 两处漂移已修正；三个隐性假成功桩已打 WARN 显式化（RegisterAgent/AddSubWorkflow/StreamOutput——RegisterAgent 与 StreamOutput 后续在第二/三轮升级为真实现）；ArktsWrapper.h 先以 cpp 层 stub 处置可链接（`PLATFORM_CODE==1`），第三轮升级为真实现（`arkts_bridge.cpp` NAPI 移植）。

## 4. 补充优化建议（优先级）

| 优先级 | 事项 | 改动层 | 说明 | 预估量级 | 状态 |
|---|---|---|---|---|---|
| P0 | 修正 cpp/README.md 两处漂移 | 纯 cpp/文档 | 消除误导 | 极小 | **✅ 2026-10-12 完成**（含桩清单/折衷/TODO/单测计数同步更新） |
| P0 | 三个隐性假成功桩改为显式失败/警告日志（RegisterAgent、AddSubWorkflow、StreamOutput） | 纯 cpp | 消除排障黑洞；若 tvservice 依赖旧语义需先确认 | 小 | **✅ 2026-10-12 完成** |
| P0 | ArktsWrapper.h 处置：实现 or 头文件加编译期断言/文档声明不支持 | 纯 cpp | 唯一链接期风险点（a 类） | 小 | **✅ 2026-10-12 完成**（先以 cpp 层 stub 处置可链接；第三轮升级为真实现：`arkts_bridge.cpp` NAPI 移植） |
| P1 | 交互旧 API 回路：Tool/Component::WaitForUserInput 接通 InteractionBroker | 接线层 | Rust 内核能力已具备，只差 shim 接线 | 中 | **✅ 2026-10-12 完成**（第一轮 Tool 面；第二轮 Component 面 `openjiuwen_interaction_wait`） |
| P1 | SummarizeTask token 统计补齐 | 接线层 | 内核流事件已有数据，shim 解析填充即可 | 小 | **✅ 2026-10-12 完成**（llm_usage chunk 账本） |
| P1 | skill 工具化闭环 + 激活 RegisterSkill/ListSkills/SetSkillEnabled 桩 | ~~内核层~~ → **capi 层** | 原版核心机制，头文件消费面完整 | 中-大 | **✅ 2026-10-12 完成**（`capi/src/skill.rs` 语义级移植 + shim 转发激活；归属修正：未动内核） |
| P1.5 | 第二轮补齐：Component::StreamOutput/WaitForUserInput（组件流作用域）、Workflow::AddSubWorkflow（可达性保障）、RegisterMCPServer（内核 add_mcp_server 转发） | 接线层 | 对外头文件可接线项全部补齐 | 中 | **✅ 2026-10-12 完成**（新增 `openjiuwen_interaction_wait` / `openjiuwen_resource_register_mcp_server` 两个 C ABI；组件流 thread_local 作用域；RecordAdditionalInfo/ProcessStreamInput 改判对齐原版） |
| P1.7 | 第三轮补齐（原"需内核先动"组）：RegisterModel（内核 `ModelClientFactory` SPI + capi HostModelClient + `conf["model_provider"]` 透传）、RegisterIntent（ArktsWrapper intentExecute 桥）、RegisterAgent + AddAgents（agent 委派工具面）、DeleteMemory（架构差异改判） | 内核 seam + capi + shim | 内核只加 trait/注册点（无倒挂）；capi 实现并注入；错误码对齐原版 | 中 | **✅ 2026-10-12 完成**（capi 54/54、shim 自测 37/37 含宿主模型全链路闭环；内核改动 = `models.rs` trait/注册表 + `pub use` 再导出） |
| P1.9 | 第四轮（check.md 人工复核十项修复）：P1 工具回调悬空指针（所有权通道桥）、P2 组件交互三缺陷（线程/包装/回填路由）、P3 工具参数 tuple 顺序、P4 MCP 旧配置适配层、P5 宿主模型增量流、P6 子 Agent 交互/取消转发、P7 OHOS 构建脚本、P8 workflowComposite + MergeSkillTools、P9 PromptHook 测试隔离、P10 本报告口径修正 | capi + shim | check.md 十项全部确认属实并修复 | 中 | **✅ 2026-10-13 完成**（capi 60/60 并行/串行双跑、build-windows.ps1 + shim 自测 37/37 通过；**未验证**：OHOS 交叉编译/真机（脚本已补，待 WSL 构建机）、tvservice 端到端兼容） |
| P2 | 模型路由（common/router） | **内核层** | 大块新功能，需按 tvservice 诉求排期 | 大 | 待排期 |
| P2 | ToollerySelector 工具选择 | **内核层** | 同上；embedding 设施已有 | 大 | 待排期 |
| P2 | plan-execute 模式 + Summary 结果总结 | **内核层** | 同上 | 大 | 待排期 |
| P3 | 端云协同 + agent_ir | **内核层** | README 已注明 tvservice 当前未用 | 大 | 待排期 |

### 4.1 重审后剩余未实现接口一览（下次排期输入）

20 条中已真实现/对齐 17 条（第一轮 5 + 第二轮 6 含 2 条改判对齐 + 第三轮 6：RegisterModel/RegisterIntent/RegisterAgent/AddAgents 与 ArktsWrapper×2）、架构差异改判 1 条（DeleteMemory）、**剩余维持桩 2 条**：

- **需内核先动**：Component::RemoteExecute（端云协同整块缺失）、RegisterDB（上下文引擎 DB 层未下沉；条件性——仅当 tvservice 要求真生效时排期，架构上 store 自带）
- **架构差异（非桩）**：Agent::DeleteMemory（capi 会话即建即毁、无持久记忆面，幂等成功 + INFO 日志；未来内核若有统一删除入口可再升级）

第三轮落地明细（供回溯）：内核 seam = `models.rs` `ModelClientFactory` trait + `register_factory`/`get_factory` 全局注册表（唯一内核改动，无 capi 依赖倒挂）；capi 新增三注入面（`openjiuwen_resource_register_model_provider` / `register_intents` / `register_agent_delegate`，`model_provider.rs` / `intent.rs` / `agent_delegate.rs`）；shim 三 trampoline（`ModelInvokeTrampoline` wire 对齐原版 LLMComponent、`IntentExecuteTrampoline` 走 ArktsWrapper、`AgentExecuteTrampoline` 独立会话委派）+ `EnsureAgent` 的 `conf["model_provider"]` 透传；`arkts_bridge.cpp` NAPI 移植。验证：capi 单测 54/54、shim 自测 37/37（宿主模型全链路闭环）。

第四轮落地明细（check.md 十项，2026-10-13）：P1 = callback_tool.rs 所有权通道桥（TLS 槽只存 owned 数据，InvokeGuard 取消唤醒）；P2 = 专用 OS 线程等待 + `{"type":"interaction","data":...}` 包装 + PendingInteractions 路由表（scope 携带 controller）；P3 = 工具参数 tuple 修正为（名称、描述、类型、必填）；P4 = RegisterMCPServer 旧 `toolServers` 适配层；P5 = `openjiuwen_resource_register_model_provider_stream` 流式入口（emit 增量 + 收尾 chunk 不重复文本）；P6 = `openjiuwen_tool_emit_stream_chunk` / `openjiuwen_tool_invocation_session` 两个 C ABI + 委派登记表 + interaction insert-if-absent；P7 = wsl-shim-ohos.sh 补 arkts_bridge.cpp / `PLATFORM_CODE=1` / `-lace_napi.z`；P8 = workflowComposite → `type:"workflow"` 节点 + `openjiuwen_skill_enabled_tool_names`（AddTools 合并）；P9 = PromptHook 测试 bind_task_scope 隔离；P10 = §2.2 口径修正。验证：capi 单测 60/60（并行/串行）、build-windows.ps1 + shim 自测 37/37；**未验证**：OHOS 交叉编译/真机（脚本已补，待 WSL 构建机）、tvservice 端到端兼容。
