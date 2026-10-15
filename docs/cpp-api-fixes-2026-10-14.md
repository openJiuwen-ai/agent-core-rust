# C++ 公开接口缺陷修复与验证记录

日期：2026-10-14。

工作区：`D:\code\jiuwen\jiuwen_core\tv_adapter\jiuwen-core`。

原 C++ 参考：`D:\code\jiuwen\hiagent\jiuwen-hiagent\jiuwen_core`。

本次在已有未提交修改上继续修复，没有提交 Git，也没有替换设备上的库。修复前证据保留在 [复核报告](check-review-and-cpp-api-audit-2026-10-14.md)。

## 1. 本轮结果

已修复复核中确认的模型多轮、模型配置、子工作流绑定、工作流取消、工作流工具追问、记忆假删除、Skill 开关及 MCP 配置丢失问题，并补上 DB 注册和公开组件覆写方法的调度接线。

按照用户确认，`RemoteExecute` 与原工程的空实现保持一致：有效 context 返回默认空成功结果，空 context 返回错误，不增加自定义远程协议。`WorkflowRequest.runOnCloud` 同样保持原 `WorkflowRemoteExecute` 的空结果行为，避免误执行本地图。

**本轮通过的回归能够证明下表中的行为，不代表原 C++ 引擎所有内部策略和配置已经逐项复刻。高级配置差异与未执行的设备验证见第 4 节。**

## 2. 修复明细

| 问题或公开接口 | 本轮实现 | 验证 |
|---|---|---|
| 宿主模型第二轮遇到 null 失败 | `reasoning_content`、工具调用相关可空字段按类型读取；reasoning 内容能够回传 | 同一会话连续 Invoke，通过 |
| 宿主 ModelConfig 丢失 | Rust HostModelClient 保留请求配置并传给 C++；宿主收到原 apiKey、apiBase、formatType 及自定义 conf | 温度、自定义配置、地址和凭据格式回归通过 |
| 模型及宿主工具流尾部丢失 | 等待宿主回调结束后排空仍在通道中的事件 | 双增量 C++ 用例、工作线程连续发送 512 条的 Rust 用例通过 |
| PromptHook 只在建 Agent 时取快照 | 每次模型调用读取当前全局 hook；传入当前 requestId；hook 消息不写入历史 | 已有 Agent 注册/清理 hook、请求 ID、历史不污染，通过 |
| `AgentConfig.skillDirs` 未使用 | 构造时注册目录，Invoke 时同步启用的 Skill 工具 | 只配置 skillDirs 即可向模型暴露 Skill，通过 |
| Skill 禁用后仍出现在模型工具列表 | 移除已有 Agent 中禁用的工具；动态 hook 过滤本轮后续请求的工具列表；重新启用可恢复 | 同一 Agent 禁用/恢复，通过 |
| 子工作流输入、上下文和父节点输出错误 | composite 经 C++ trampoline 解析输入；子图创建独立实例、RuntimeContext 和执行线程，结束后写回父节点输出 | 两个并发父图的不同输入、子图 workflowId、`${sub.value}` 引用，通过 |
| 并发工作流可能共享错误的 TLS 上下文 | 每次 CAPI 工作流执行创建独立 current-thread executor，不再共用 executor | 并发嵌套 C++ 回归和 Rust 调用线程测试，通过 |
| `Agent::Cancel` 无法取消直接工作流 | 按 agent/session/request 登记执行；唤醒交互等待、调用 NotifyCancel、阻止后续节点、返回 CANCELLED | 在追问回调中立即 Cancel，通过 |
| 工作流作为 Agent 工具缺少流和会话 | 增加持有所有权的 C 通道句柄；携带 session/agent、流事件和取消状态；禁止借用 Session 跨线程 | 模型选择工作流工具、追问回填、父取消通知组件，通过 |
| 子 Agent 流及追问转发 | 转发子事件的 modes、headers、payload；不转发子终止标记；保持子交互的回填路由 | 父 Agent → 子 Agent → 工作流组件追问 → 用户回填，通过 |
| `DeleteMemory(SHORT_TERM)` 假成功 | 同时清除 ContextEngine 缓存与默认 checkpoint；清理失败传播错误 | 删除后同会话仅剩新输入，其他会话历史仍保留，通过 |
| `RegisterDB` 丢弃 creator | 校验并按 provider 保存宿主工厂，在长期删除路径调用 creator/Init/Delete | 注册参数校验及宿主工厂调用，通过 |
| `DeleteMemory(LONG_TERM, ALL)` | 使用配置的 RDB/VDB；按原版删除 embeddings、user_profile、heap，保留原 agent/user/conversation 条件 | 表名、条件、初始化次数、删除失败返回码，通过 |
| 组件 exceptionConfig 未使用 | 执行 retryTime、timeout、RETURN_DEFAULT；EXCEPTION_BRANCH 输出原版 isSuccess/errorBody 供后续条件节点判断 | 抛异常重试三次、默认输出、宿主超时通知与失败返回，通过；异常分支字段接线为代码核对 |
| `NotifyCancel/NotifyTimeout` 覆写未被调用 | 调度过程调用宿主覆写，通知时不持有组件 Run 的锁 | 取消和超时用例通过 |
| `GetStreamFilter/ProcessStreamInput` 覆写未接入 | 运行前建立组件订阅，按 mode/headers 同步分发；避免流递归投给当前处理者 | 上游宿主工作线程发流、下游组件接收，通过 |
| `StreamFilter.filterMap` 未执行 | Agent 和直接工作流输出使用真实 modes 和 headers 过滤；内部订阅不受外部过滤影响 | componentId 匹配/不匹配、内部订阅保留，通过 |
| 工作流版本忽略 | 检查请求版本和 composite reference.version，不匹配返回错误 | 代码核对 |
| MCP timeout、sslKey 丢失及证书语义错误 | CA 与客户端证书/私钥分别传递；reqwest 两个版本均配置 mTLS identity；连接及 RPC 应用配置超时 | 畸形配置 C++ 回归；缺失证书配对校验；本地 HTTP 真实等待超时，通过 |
| GN 不保证启用 ArkTS | 添加 PLATFORM_CODE=1 和 napi:ace_napi 依赖 | 使用 DevEco SDK 编译真实 ArkTS 分支，通过；未运行完整 GN 构建树 |
| 宿主回调期间修改正在执行的 Agent 可能死锁 | 工具修改和记忆清理使用 try_lock，失败显式返回；SubmitUserInputResponse 直接进入交互 broker | 同步追问回填通过；锁路径代码核对 |

## 3. 公开头文件与构建验证

旧业务公开头文件仍以 `crates/openjiuwen-capi/include/` 的 17 个头文件为交付范围。本轮没有修改其已有函数签名。

- `Agent.h`、`Component.h`、`Workflow.h`、`ResourceManager.h`：本轮补充行为接线，见上表。
- `BaseModel.h`：纯虚 Invoke 由宿主实现，本轮修复向它传递配置和消息的桥。
- `BaseDB.h`：Init/CreateTable/Add/Update/Delete/Query 仍由宿主实现；本轮补充注册和长期删除调用，不生成宿主数据库实现。
- `PromptHook.h`：注册/清理对已有 Agent 生效。
- `AnyValue.h`、`Tool.h`、`ArktsWrapper.h`、trace 头文件及其余结构体头文件：沿用已有实现，未增加新的缺失函数；基础自测与 C++ 全量编译覆盖相关链接面。

| 检查 | 结果 |
|---|---|
| `cargo test -p openjiuwen-capi --offline` | 61/61 通过 |
| `cargo test -p openjiuwen-core --lib mcp_transport_http_client_support --offline` | 5/5 通过，包括新增证书配对及 HTTP 等待超时用例 |
| Rust CAPI release 构建 | 通过 |
| Windows C++ Release 构建 | 通过，生成 `jiuwen_core.z.dll` |
| Windows CTest | 2/2 通过：原 selftest 38 项、新 api_regression 29 项，共 67 项断言通过 |
| OHOS C++ 目标编译 | 10/10 源文件通过，包含 PLATFORM_CODE=1 的 ArkTS 实现 |
| C API 名称核对 | 82 个声明均找到 Rust 定义；C++ RAII 包装头调用的 35 个 C 函数均有定义 |
| `git diff --check` | 通过；工具输出存在仓库既有换行转换提示 |

新增的正式回归：[api_regression.cpp](../crates/openjiuwen-capi/cpp/tools/api_regression.cpp)，已加入生产 [CMakeLists.txt](../crates/openjiuwen-capi/cpp/CMakeLists.txt) 的 CTest。

构建与详细日志保留在 `target/cpp-api-audit/`，该目录不作为提交内容。主要文件：`fix-rust-test.log`、`fix-mcp-test.log`、`fix-cargo-release.log`、`fix-windows-build.log`、`build/shim/Testing/Temporary/LastTest.log`、`*.fix.ohos.log`。

## 4. 兼容边界

1. **原工程的远程空实现保持不变。** RemoteExecute 和 runOnCloud 的成功空结果不能解释为已调用远程服务。原字符串 IR 构造本身也没有完整实现，本轮不扩展云侧 IR 协议。
2. **本轮没有迁移全部高级配置策略。** `AgentType::PLAN_EXECUTE` 对应的原规划器、工具分层选择（useToolSelector/toolSelectorConfig）、switchConfig 的反思/总结策略、modelRouterConfig 的模型路由，以及 contextEngineConfig 的完整持久存储/语义检索流程，仍不应视为已兼容。现有 Invoke 主执行器为 ReAct；本轮接入了 system prompt、Skill 目录及用于公开删除方法的 DB 配置。若验收包含上述高级配置的完整行为，目前仍不能认定可以等价替换整个原 C++ 工程。
3. **组件取消与超时采用通知协作。** 已接入 NotifyCancel/NotifyTimeout，并在返回时判定任务状态；宿主 Run 必须响应通知并退出。不会强杀 C++ 线程或分离仍持有运行态的线程。宿主自行创建的流工作线程应在 Run 返回前 join。
4. **长期删除须配置宿主 DB。** 需要 RDB 和 VDB provider；未配置、工厂返回空、Init/Delete 失败都会返回 DELETE_MEMORY_FAILED。旧公开签名没有提供单条 ID、批量 ID 或条件，因此本轮不虚构 LONG_TERM 的 SINGLE/BATCH/CONDITIONAL 删除规则；这些模式返回 INVALID_PARAM。ALL 的用户级与会话级删除范围沿用原版。
5. **MCP 尚未做外部服务端互通。** 已验证配置、证书配对及 HTTP 超时；未用真实服务完成 TLS 双向认证、旧 SSE 服务和 streamable-http 的全链路验收。
6. **未执行 OHOS 最终链接、加载和设备联调。** 本轮的 OHOS 结果是目标文件编译通过，不代表已有设备二进制包含本轮改动。GN 的 part_name/subsystem 与依赖仍需消费方构建树验证。

旧差距报告中“DeleteMemory 是无记忆可删的架构差异”的结论已经撤销；缓存和 checkpoint 都确实存在，现已通过公开接口回归验证实际清理。
