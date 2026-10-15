检查完成了。这版优化有实质进展，整体分层方向合理，但仍有影响功能和稳定性的问题，暂时不能认定已经兼容替换原 C++ 版本。 本轮没有修改工程源码、公开头文件或文档。

  本次验证结果：

   验证项                                     结果
  ━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━  ━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━
   Windows 编译脚本 build-windows.ps1         通过，生成 jiuwen_core.z.dll
  ─────────────────────────────────────────  ──────────────────────────────────────────
   Windows CTest                              1/1 通过
  ─────────────────────────────────────────  ──────────────────────────────────────────
   cargo test -p openjiuwen-capi --offline    本次并行运行 52/54 通过
  ─────────────────────────────────────────  ──────────────────────────────────────────
   Rust 测试改为单线程运行                    54/54 通过
  ─────────────────────────────────────────  ──────────────────────────────────────────
   公开 C++ 接口专项验证                      复现组件交互、MCP 配置、工具参数三处问题
  ─────────────────────────────────────────  ──────────────────────────────────────────
   OHOS 构建与真机运行                        本轮未验证

  具体问题按影响排序如下。

  1. [高优先级] C++ 工具回调存在取消后的悬空指针风险。
     crates/openjiuwen-capi/src/callback_tool.rs:183 将借用的 ToolSessionChannel 擦除生命周期后，以裸指针传入 spawn_blocking。代码注释认为等待任务完成就能保证借用有效，但 Agent 被取消时，外层异步任务可以结束，
     已经启动的阻塞任务仍会继续执行。之后调用 WaitForUserInput 就可能访问已释放的 Session，导致未定义行为或崩溃。
     这是静态审查确认的生命周期漏洞，未执行崩溃复现。建议传递具有所有权的窄通道对象，例如持有会话标识、流发送端和取消状态的适配器，保留当前 trait 分层。

  2. [高优先级] Component::WaitForUserInput 还没有真正打通。
     通过公开 Agent::InvokeWorkflow 执行组件后，复现了三个独立问题：
      - 工作流已运行在 Tokio 上下文中，等待函数再次 block_on，触发运行时嵌套错误。
      - 发出的事件缺少 tvservice 需要的 {"type":"interaction","data":...} 包装。
      - 没有登记 C++ 侧待处理交互，调用 SubmitUserInputResponse 返回 13001，日志为 unknown requestId。

     位置：crates/openjiuwen-capi/src/callback_tool.rs:363、crates/openjiuwen-capi/cpp/src/component_bridge.cpp:229、crates/openjiuwen-capi/cpp/src/agent_bridge.cpp:631。
     因此组件里的追问、选择仍不可用；需要一起修复执行上下文、事件格式和响应回填路径。

  3. [高优先级，遗留问题] 工具参数的描述和类型仍然颠倒。
     原版本及 tvservice 使用的 tuple 顺序是 名称、描述、类型、必填；当前 crates/openjiuwen-capi/cpp/src/tool_bridge.cpp:104 和 crates/openjiuwen-capi/cpp/src/registry.cpp:99 按“名称、类型、描述、必填”解析。
     实测传入 ("id","target control ID","string",true)，生成的 schema 为 "type":"target control ID"。这可能直接导致模型服务拒绝工具定义，影响 TVGUI 工具调用。现有自测也使用了颠倒后的顺序，因此没有发现问题。

  4. [高优先级] MCP 注册接通了 Rust，但没有兼容旧配置。
     crates/openjiuwen-capi/cpp/src/registry.cpp:563 将旧接口输入直接交给 Rust McpServerConfig 解析。原 C++ 接受 {"toolServers":{...}}，当前要求 server_id 等字段。
     实测旧配置返回 11001，报 missing field server_id。需要在适配层转换配置，并处理多服务器、启用状态、超时、headers 和 SSL 配置的语义。

  5. [高优先级] 宿主自定义模型仍丢失增量流。
     crates/openjiuwen-capi/cpp/src/registry.cpp:449 调用 model->Invoke(content, nullptr)；crates/openjiuwen-capi/src/model_provider.rs:151 再将最终结果包装成一次性流。
     原公开 BaseModel::Invoke 支持流回调，因此通过 RegisterModel 接入的模型仍会退化为整段输出，影响 TTS 首音延迟。这一问题针对新增宿主模型路径，不代表 Rust 内置 HTTP 模型流式输出全部失效。

  6. [高优先级] 子 Agent 委派没有转发交互和取消。
     crates/openjiuwen-capi/cpp/src/registry.cpp:505 使用独立会话，并以空回调调用子 Agent。原版本会向父会话转发子 Agent 的流事件。
     当前子 Agent 的追问无法送达 UI，可能一直等到超时；父任务取消也没有对应的子任务取消传递。RegisterAgent/AddAgents 已接通注册与调用，但还不能视为完整兼容。

  7. [高优先级] OHOS 构建脚本没有纳入新增 ArkTS 实现。
     crates/openjiuwen-capi/cpp/wsl-shim-ohos.sh:82 的源码列表缺少 arkts_bridge.cpp，也没有启用 PLATFORM_CODE=1。新增实现受该宏控制，当前脚本无法把这部分能力编入交付的 .so。
     Windows 构建时该文件的 OHOS 实现不参与编译，所以 Windows 通过不能证明 ArkTS 桥可用。还需补齐并验证 NAPI 编译、链接依赖。

  8. [中优先级] 子工作流和 Skill 仍缺少使用路径。
     crates/openjiuwen-capi/cpp/src/workflow_bridge.cpp:155 的 AddSubWorkflow 实现了引用检查和补注册，但 crates/openjiuwen-capi/cpp/src/component_bridge.cpp:838 仍统一生成普通组件节点，没有把原版
     jiuwen.workflowComposite 转换成 Rust 的子工作流节点。
     Skill 的扫描、注册、列表和开关已有实现，但 crates/openjiuwen-capi/src/skill.rs:18 明确尚未移植 Agent 创建时的 MergeSkillTools。只按原用法配置 skillDirs，不能保证 Agent 自动获得这些工具。

  另一个需要处理的问题是 PromptHook 测试隔离：本次默认并行测试中，injects_message_into_model_call_inputs 和 hooks_are_scoped_per_agent 失败，串行全部通过。测试没有绑定独立任务作用域，共用了待写回数据槽。需要修
  正测试作用域；目前证据不足以直接认定生产 Agent 也存在同样的串扰。

  关于你之前重点关注的 Rust 内核改动：本轮 openjiuwen-core 实际只在 crates/openjiuwen-core/src/models.rs:54 再导出了已有的模型工厂接口，没有新增内核对 CAPI 的依赖。Session → tools 的窄 trait 方向仍然合理。 上
  述主要问题集中在适配层的生命周期、协议转换和执行链路。

  现有差距报告 (docs/cpp-capi-parity-gap-report.md)中“17 条已实现/对齐、只剩两个桩”的判断偏乐观，应将上述接口调整为“部分实现/尚未完成兼容验证”。RemoteExecute、RegisterDB 仍是桩，DeleteMemory 也仍只是记录日志并
  返回成功。