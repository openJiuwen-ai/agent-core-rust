# OpenJiuwen Rust API 文档

## 模块入口

| 使用目标 | 接口文档 |
| --- | --- |
| Agent、配置、执行器和注册表 | [agents](core/agents.README.md)、[agent_registry](core/agents/agent_registry.md) |
| 运行入口和资源注册 | [Runner](core/runner/runner.md)、[ResourceMgr](core/runner/resource_manager/resource_manager.md) |
| 模型、消息和 Prompt | [models](core/models.README.md) |
| 上下文和会话 | [context](core/context.README.md)、[session](core/session.README.md) |
| 任务、事件和调度 | [controller](core/controller.README.md) |
| Tool 与 MCP | [tools](core/tools.README.md) |
| 生命周期回调和记忆 Rail | [rail](core/agents/rail.README.md) |
| 双工 Agent 与远程访问 | [duplexagent](core/duplexagent.README.md) · [SessionEngine / VoiceTurnRuntime / RPC](core/duplexagent/duplexagent.md)、[remote_agent_access](core/remote_agent_access.README.md)、[a2a](core/a2a.README.md) |
| 记忆和存储 | [memory](core/memory.README.md)、[store](core/store.README.md)、[LongTermMemory](core/memory/long_term_memory.md) |
| 多 Agent、Workflow 及其他模块 | [完整模块导航](core.README.md#模块导航) |


以上名称对应原生 Rust。Java/JNI 的类名和生命周期约定见 [Java/JNI API](<OpenJiuwen Rust API (JNI) 文档.md>)，不能直接按 Rust 类型改名。

Rust 端侧适配和语音运行时分别位于 `crates/core/src/duplex_agent/duplex/runtime/` 和 `crates/core/src/duplex_agent/duplex/voice/`，公开入口是 `openjiuwen_core::duplexagent`。[Java 与 Rust 映射清单](../../../architecture/duplex-java-rust.csv)列出了 132 对源文件，包括分布在各 Rust 模块中的 Java `foundation` 对应实现。会话、协议和语音接口见 [双工接入说明](core/duplexagent/duplexagent.md)。

依赖配置、Rustdoc 校验命令和 feature 条件见 [core 总览](core.README.md#使用前提)。


| `序号` | `模块名称` | 外部接口 | `类型` | 中文简要说明 | 定义文件 | `版本` |
| --- | --- | --- | --- | --- | --- | --- |
| 1 | a2a | `openjiuwen_core::a2a::client::a2a_client_spec_mapper::is_terminal_task` | `函数` | 判断终态任务是否成立。 | `crates/core/src/a2a/client/a2a_client_spec_mapper.rs` | 0.1.0 |
| 2 | a2a | `openjiuwen_core::a2a::client::a2a_client_spec_mapper::is_releasable_task` | `函数` | 判断releasable任务是否成立。 | `crates/core/src/a2a/client/a2a_client_spec_mapper.rs` | 0.1.0 |
| 3 | a2a | `openjiuwen_core::a2a::client::a2a_client_spec_mapper::is_input_required_client_event` | `函数` | 判断输入required客户端事件是否成立。 | `crates/core/src/a2a/client/a2a_client_spec_mapper.rs` | 0.1.0 |
| 4 | a2a | `openjiuwen_core::a2a::client::a2a_client_spec_mapper::is_releasable_client_event` | `函数` | 判断releasable客户端事件是否成立。 | `crates/core/src/a2a/client/a2a_client_spec_mapper.rs` | 0.1.0 |
| 5 | a2a | `openjiuwen_core::a2a::client::a2a_client_spec_mapper::is_terminal_client_event` | `函数` | 判断终态客户端事件是否成立。 | `crates/core/src/a2a/client/a2a_client_spec_mapper.rs` | 0.1.0 |
| 6 | a2a | `openjiuwen_core::a2a::client::a2a_client_spec_mapper::extract_task_id` | `函数` | extract任务id。 | `crates/core/src/a2a/client/a2a_client_spec_mapper.rs` | 0.1.0 |
| 7 | a2a | `openjiuwen_core::a2a::client::a2a_client_spec_mapper::extract_task_id_from_map` | `函数` | extract任务idfrommap。 | `crates/core/src/a2a/client/a2a_client_spec_mapper.rs` | 0.1.0 |
| 8 | a2a | `openjiuwen_core::a2a::client::a2a_client_task_support::DEFAULT_GET_TASK_POLL_INTERVAL` | `常量` | default获取任务pollinterval常量。 | `crates/core/src/a2a/client/a2a_client_task_support.rs` | 0.1.0 |
| 9 | a2a | `openjiuwen_core::a2a::client::a2a_client_task_support::MIN_GET_TASK_POLL_INTERVAL` | `常量` | min获取任务pollinterval常量。 | `crates/core/src/a2a/client/a2a_client_task_support.rs` | 0.1.0 |
| 10 | a2a | `openjiuwen_core::a2a::client::a2a_client_task_support::resolve_get_task_poll_interval` | `函数` | resolve获取任务pollinterval。 | `crates/core/src/a2a/client/a2a_client_task_support.rs` | 0.1.0 |
| 11 | a2a | `openjiuwen_core::a2a::client::a2a_client_task_support::HOST_TOOL_CALL_ID_KEY` | `常量` | 兼容旧宿主传入的调用标识，向远程服务发送前必须剔除。 | `crates/core/src/a2a/client/a2a_client_task_support.rs` | 0.1.0 |
| 12 | a2a | `openjiuwen_core::a2a::client::a2a_client_task_support::send_streaming` | `函数` | sendstreaming。 | `crates/core/src/a2a/client/a2a_client_task_support.rs` | 0.1.0 |
| 13 | a2a | `openjiuwen_core::a2a::client::a2a_remote_client::LfA2aClient` | `结构体` | lfa2a客户端结构体。 | `crates/core/src/a2a/client/a2a_remote_client.rs` | 0.1.0 |
| 14 | a2a | `openjiuwen_core::a2a::client::a2a_remote_client::new` | `函数` | 构造一个新实例。 | `crates/core/src/a2a/client/a2a_remote_client.rs` | 0.1.0 |
| 15 | a2a | `openjiuwen_core::a2a::client::discovery::card` | `模块` | 公开子模块。 | `crates/core/src/a2a/client/discovery/mod.rs` | 0.1.0 |
| 16 | a2a | `openjiuwen_core::a2a::client::http::a2a_dynamic_auth_http_client` | `模块` | 公开子模块。 | `crates/core/src/a2a/client/http/mod.rs` | 0.1.0 |
| 17 | a2a | `openjiuwen_core::a2a::client::http::a2a_http_clients` | `模块` | 公开子模块。 | `crates/core/src/a2a/client/http/mod.rs` | 0.1.0 |
| 18 | a2a | `openjiuwen_core::a2a::client::http::a2a_transport_http_client_support` | `模块` | 公开子模块。 | `crates/core/src/a2a/client/http/mod.rs` | 0.1.0 |
| 19 | a2a | `openjiuwen_core::a2a::client::jiuwen_a2a_remote_client_factory::A2aClientConfig` | `结构体` | a2a客户端配置结构体。 | `crates/core/src/a2a/client/mod.rs` | 0.1.0 |
| 20 | a2a | `openjiuwen_core::a2a::client::jiuwen_a2a_remote_client_factory::LfA2aClient` | `结构体` | lfa2a客户端结构体。 | `crates/core/src/a2a/client/a2a_remote_client.rs` | 0.1.0 |
| 21 | a2a | `openjiuwen_core::a2a::client::jiuwen_a2a_remote_client_factory::create_a2a` | `函数` | 创建a2a。 | `crates/core/src/a2a/client/jiuwen_a2a_remote_client_factory.rs` | 0.1.0 |
| 22 | a2a | `openjiuwen_core::a2a::client::merge::a2a_event_result_merger` | `模块` | 公开子模块。 | `crates/core/src/a2a/client/merge/mod.rs` | 0.1.0 |
| 23 | a2a | `openjiuwen_core::a2a::client::merge::a2a_merge_event_walk` | `模块` | 公开子模块。 | `crates/core/src/a2a/client/merge/mod.rs` | 0.1.0 |
| 24 | a2a | `openjiuwen_core::a2a::client::merge::a2a_merge_route_hints` | `模块` | 公开子模块。 | `crates/core/src/a2a/client/merge/mod.rs` | 0.1.0 |
| 25 | a2a | `openjiuwen_core::a2a::client::merge::a2a_merge_tool_gate` | `模块` | 公开子模块。 | `crates/core/src/a2a/client/merge/mod.rs` | 0.1.0 |
| 26 | a2a | `openjiuwen_core::a2a::client::merge::merged_a2a_result` | `模块` | 公开子模块。 | `crates/core/src/a2a/client/merge/mod.rs` | 0.1.0 |
| 27 | a2a | `openjiuwen_core::a2a::client::LfA2aClient` | `结构体` | lfa2a客户端结构体。 | `crates/core/src/a2a/client/a2a_remote_client.rs` | 0.1.0 |
| 28 | a2a | `openjiuwen_core::a2a::client::spec_mapper` | `模块` | specmapper模块。 | `crates/core/src/a2a/client/mod.rs` | 0.1.0 |
| 29 | a2a | `openjiuwen_core::a2a::client::client_stream` | `模块` | 客户端流模块。 | `crates/core/src/a2a/client/mod.rs` | 0.1.0 |
| 30 | a2a | `openjiuwen_core::a2a::client::agent_card_resolver` | `模块` | 智能体卡片resolver模块。 | `crates/core/src/a2a/client/mod.rs` | 0.1.0 |
| 31 | a2a | `openjiuwen_core::a2a::client::event_merger` | `模块` | 事件merger模块。 | `crates/core/src/a2a/client/mod.rs` | 0.1.0 |
| 32 | a2a | `openjiuwen_core::a2a::client::client_event_to_map` | `函数` | 客户端事件tomap。 | `crates/core/src/a2a/client/merge/a2a_event_result_merger.rs` | 0.1.0 |
| 33 | a2a | `openjiuwen_core::a2a::client::merge_events` | `函数` | 合并events。 | `crates/core/src/a2a/client/merge/a2a_event_result_merger.rs` | 0.1.0 |
| 34 | a2a | `openjiuwen_core::a2a::client::merge_raw_events` | `函数` | 合并rawevents。 | `crates/core/src/a2a/client/merge/a2a_event_result_merger.rs` | 0.1.0 |
| 35 | a2a | `openjiuwen_core::a2a::client::DEFAULT_TIMEOUT` | `常量` | defaulttimeout常量。 | `crates/core/src/a2a/common/a2a_constants.rs` | 0.1.0 |
| 36 | a2a | `openjiuwen_core::a2a::client::NO_TIMEOUT` | `常量` | notimeout常量。 | `crates/core/src/a2a/common/a2a_constants.rs` | 0.1.0 |
| 37 | a2a | `openjiuwen_core::a2a::client::A2aClientConfig` | `结构体` | a2a客户端配置结构体。 | `crates/core/src/a2a/client/mod.rs` | 0.1.0 |
| 38 | a2a | `openjiuwen_core::a2a::client::new` | `函数` | 构造一个新实例。 | `crates/core/src/a2a/client/mod.rs` | 0.1.0 |
| 39 | a2a | `openjiuwen_core::a2a::client::A2aEvent` | `枚举` | a2a事件枚举。 | `crates/core/src/a2a/client/mod.rs` | 0.1.0 |
| 40 | a2a | `openjiuwen_core::a2a::client::A2aEventStream` | `类型别名` | Boxed stream of [A2aEvent]s — what [A2aClient::send_streaming] returns. 2026-10-11（C09 门面收窄）：原定义在 a2a/mod.rs 根上，随 A2aEvent 一族 一并迁入本命名空间；对外走 a2a::client::A2aEven | `crates/core/src/a2a/client/mod.rs` | 0.1.0 |
| 41 | a2a | `openjiuwen_core::a2a::client::A2aClient` | `trait` | a2a客户端trait。 | `crates/core/src/a2a/client/mod.rs` | 0.1.0 |
| 42 | a2a | `openjiuwen_core::a2a::client::build_client` | `函数` | 创建客户端。 | `crates/core/src/a2a/client/mod.rs` | 0.1.0 |
| 43 | a2a | `openjiuwen_core::a2a::server::a2a_agent_card_builder::build_card_from_json` | `函数` | 创建卡片fromjson。 | `crates/core/src/a2a/server/a2a_agent_card_builder.rs` | 0.1.0 |
| 44 | a2a | `openjiuwen_core::a2a::server::a2a_agent_card_builder::serve_echo` | `函数` | serveecho。 | `crates/core/src/a2a/server/a2a_agent_card_builder.rs` | 0.1.0 |
| 45 | a2a | `openjiuwen_core::a2a::server::a2a_agent_handler::A2aAgentHandler` | `trait` | a2a智能体处理器trait。 | `crates/core/src/a2a/server/a2a_agent_handler.rs` | 0.1.0 |
| 46 | a2a | `openjiuwen_core::a2a::server::a2a_request_context::A2aRequestContext` | `结构体` | a2a请求上下文结构体。 | `crates/core/src/a2a/server/a2a_request_context.rs` | 0.1.0 |
| 47 | a2a | `openjiuwen_core::a2a::server::a2a_request_context::task_id` | `函数` | 任务id。 | `crates/core/src/a2a/server/a2a_request_context.rs` | 0.1.0 |
| 48 | a2a | `openjiuwen_core::a2a::server::a2a_request_context::Builder` | `结构体` | 构建器结构体。 | `crates/core/src/a2a/server/a2a_request_context.rs` | 0.1.0 |
| 49 | a2a | `openjiuwen_core::a2a::server::a2a_task_execution_registry::RegisteredExecution` | `结构体` | registeredexecution结构体。 | `crates/core/src/a2a/server/a2a_task_execution_registry.rs` | 0.1.0 |
| 50 | a2a | `openjiuwen_core::a2a::server::a2a_task_execution_registry::register` | `函数` | 注册。 | `crates/core/src/a2a/server/a2a_task_execution_registry.rs` | 0.1.0 |
| 51 | a2a | `openjiuwen_core::a2a::server::a2a_task_execution_registry::unregister` | `函数` | unregister。 | `crates/core/src/a2a/server/a2a_task_execution_registry.rs` | 0.1.0 |
| 52 | a2a | `openjiuwen_core::a2a::server::a2a_task_execution_registry::cancel` | `函数` | cancel。 | `crates/core/src/a2a/server/a2a_task_execution_registry.rs` | 0.1.0 |
| 53 | a2a | `openjiuwen_core::a2a::server::lf_axum_server::A2AError` | `模块` | a2a错误模块。 | `crates/core/src/a2a/server/lf_axum_server.rs` | 0.1.0 |
| 54 | a2a | `openjiuwen_core::a2a::server::lf_axum_server::AgentCapabilities` | `模块` | 智能体capabilities模块。 | `crates/core/src/a2a/server/lf_axum_server.rs` | 0.1.0 |
| 55 | a2a | `openjiuwen_core::a2a::server::lf_axum_server::AgentCard` | `结构体` | 智能体卡片结构体。 | `crates/core/src/agent_base/agent_card.rs` | 0.1.0 |
| 56 | a2a | `openjiuwen_core::a2a::server::lf_axum_server::AgentInterface` | `模块` | 智能体interface模块。 | `crates/core/src/a2a/server/lf_axum_server.rs` | 0.1.0 |
| 57 | a2a | `openjiuwen_core::a2a::server::lf_axum_server::AgentProvider` | `模块` | 智能体提供者模块。 | `crates/core/src/a2a/server/lf_axum_server.rs` | 0.1.0 |
| 58 | a2a | `openjiuwen_core::a2a::server::lf_axum_server::AgentSkill` | `模块` | 智能体skill模块。 | `crates/core/src/a2a/server/lf_axum_server.rs` | 0.1.0 |
| 59 | a2a | `openjiuwen_core::a2a::server::lf_axum_server::Artifact` | `结构体` | artifact结构体。 | `crates/core/src/agent_base/agent_card.rs` | 0.1.0 |
| 60 | a2a | `openjiuwen_core::a2a::server::lf_axum_server::Message` | `枚举` | 消息枚举。 | `crates/core/src/graph/pregel/message.rs` | 0.1.0 |
| 61 | a2a | `openjiuwen_core::a2a::server::lf_axum_server::Part` | `结构体` | part结构体。 | `crates/core/src/agent_base/agent_card.rs` | 0.1.0 |
| 62 | a2a | `openjiuwen_core::a2a::server::lf_axum_server::PartContent` | `模块` | partcontent模块。 | `crates/core/src/a2a/server/lf_axum_server.rs` | 0.1.0 |
| 63 | a2a | `openjiuwen_core::a2a::server::lf_axum_server::Role` | `模块` | role模块。 | `crates/core/src/a2a/server/lf_axum_server.rs` | 0.1.0 |
| 64 | a2a | `openjiuwen_core::a2a::server::lf_axum_server::StreamResponse` | `类型别名` | 流响应类型别名。 | `crates/core/src/common/message_queue/message.rs` | 0.1.0 |
| 65 | a2a | `openjiuwen_core::a2a::server::lf_axum_server::Task` | `结构体` | 任务结构体。 | `crates/core/src/controller/task.rs` | 0.1.0 |
| 66 | a2a | `openjiuwen_core::a2a::server::lf_axum_server::TaskArtifactUpdateEvent` | `模块` | 任务artifact更新事件模块。 | `crates/core/src/a2a/server/lf_axum_server.rs` | 0.1.0 |
| 67 | a2a | `openjiuwen_core::a2a::server::lf_axum_server::TaskId` | `模块` | 任务id模块。 | `crates/core/src/a2a/server/lf_axum_server.rs` | 0.1.0 |
| 68 | a2a | `openjiuwen_core::a2a::server::lf_axum_server::TaskState` | `模块` | 任务状态模块。 | `crates/core/src/a2a/server/lf_axum_server.rs` | 0.1.0 |
| 69 | a2a | `openjiuwen_core::a2a::server::lf_axum_server::TaskStatus` | `枚举` | 任务status枚举。 | `crates/core/src/controller/task.rs` | 0.1.0 |
| 70 | a2a | `openjiuwen_core::a2a::server::lf_axum_server::TaskStatusUpdateEvent` | `模块` | 任务status更新事件模块。 | `crates/core/src/a2a/server/lf_axum_server.rs` | 0.1.0 |
| 71 | a2a | `openjiuwen_core::a2a::server::lf_axum_server::TRANSPORT_PROTOCOL_JSONRPC` | `模块` | transportprotocoljsonrpc模块。 | `crates/core/src/a2a/server/lf_axum_server.rs` | 0.1.0 |
| 72 | a2a | `openjiuwen_core::a2a::server::lf_axum_server::AgentExecutor` | `模块` | 智能体执行器模块。 | `crates/core/src/a2a/server/lf_axum_server.rs` | 0.1.0 |
| 73 | a2a | `openjiuwen_core::a2a::server::lf_axum_server::DefaultRequestHandler` | `模块` | default请求处理器模块。 | `crates/core/src/a2a/server/lf_axum_server.rs` | 0.1.0 |
| 74 | a2a | `openjiuwen_core::a2a::server::lf_axum_server::ExecutorContext` | `模块` | 执行器上下文模块。 | `crates/core/src/a2a/server/lf_axum_server.rs` | 0.1.0 |
| 75 | a2a | `openjiuwen_core::a2a::server::lf_axum_server::InMemoryTaskStore` | `模块` | in记忆任务存储模块。 | `crates/core/src/a2a/server/lf_axum_server.rs` | 0.1.0 |
| 76 | a2a | `openjiuwen_core::a2a::server::lf_axum_server::StaticAgentCard` | `模块` | static智能体卡片模块。 | `crates/core/src/a2a/server/lf_axum_server.rs` | 0.1.0 |
| 77 | a2a | `openjiuwen_core::a2a::server::lf_axum_server::build_card_from_json` | `函数` | 创建卡片fromjson。 | `crates/core/src/a2a/server/a2a_agent_card_builder.rs` | 0.1.0 |
| 78 | a2a | `openjiuwen_core::a2a::server::lf_axum_server::serve_echo` | `函数` | serveecho。 | `crates/core/src/a2a/server/a2a_agent_card_builder.rs` | 0.1.0 |
| 79 | a2a | `openjiuwen_core::a2a::server::lf_axum_server::append_aware_executor` | `函数` | 为 A2A 服务处理器包装执行器，使每个 artifact 的首次追加事件可被服务端接收。 | `crates/core/src/a2a/server/lf_axum_server.rs` | 0.1.0 |
| 80 | a2a | `openjiuwen_core::a2a::server::lf_axum_server::serve` | `函数` | serve。 | `crates/core/src/a2a/server/lf_axum_server.rs` | 0.1.0 |
| 81 | a2a | `openjiuwen_core::a2a::server::lf_axum_server::serve_with_shutdown` | `函数` | servewithshutdown。 | `crates/core/src/a2a/server/lf_axum_server.rs` | 0.1.0 |
| 82 | a2a | `openjiuwen_core::a2a::server::lf_axum_server::serve_with_listener` | `函数` | servewithlistener。 | `crates/core/src/a2a/server/lf_axum_server.rs` | 0.1.0 |
| 83 | a2a | `openjiuwen_core::a2a::server::main_event_bus_processor_support::NO_RUST_EVENT_BUS_BRIDGE` | `常量` | norust事件busbridge常量。 | `crates/core/src/a2a/server/main_event_bus_processor_support.rs` | 0.1.0 |
| 84 | a2a | `openjiuwen_core::a2a::server::main_event_bus_processor_support::start` | `函数` | start。 | `crates/core/src/a2a/server/main_event_bus_processor_support.rs` | 0.1.0 |
| 85 | a2a | `openjiuwen_core::a2a::server::main_event_bus_processor_support::stop` | `函数` | stop。 | `crates/core/src/a2a/server/main_event_bus_processor_support.rs` | 0.1.0 |
| 86 | a2a | `openjiuwen_core::a2a::server::openjiuwen_a2a_agent_executor::RustA2aExecutor` | `结构体` | A2A server executor backed by a Rust agent in the registry. 从 ControllerAgent 和 ReActAgent 注册表依次查找智能体。 | `crates/core/src/a2a/server/openjiuwen_a2a_agent_executor.rs` | 0.1.0 |
| 87 | a2a | `openjiuwen_core::a2a::server::openjiuwen_a2a_agent_executor::new` | `函数` | 构造一个新实例。 | `crates/core/src/a2a/server/openjiuwen_a2a_agent_executor.rs` | 0.1.0 |
| 88 | a2a | `openjiuwen_core::a2a::server::openjiuwen_a2a_request_handler::handle_jsonrpc_request` | `函数` | handlejsonrpc请求。 | `crates/core/src/a2a/server/transport/json_rpc_transport_wrapper.rs` | 0.1.0 |
| 89 | a2a | `openjiuwen_core::a2a::server::openjiuwen_a2a_server::serve` | `函数` | serve。 | `crates/core/src/a2a/server/lf_axum_server.rs` | 0.1.0 |
| 90 | a2a | `openjiuwen_core::a2a::server::openjiuwen_a2a_server::handle_jsonrpc_request` | `函数` | handlejsonrpc请求。 | `crates/core/src/a2a/server/transport/json_rpc_transport_wrapper.rs` | 0.1.0 |
| 91 | a2a | `openjiuwen_core::a2a::server::registry::agent_registry_service` | `模块` | 公开子模块。 | `crates/core/src/a2a/server/registry/mod.rs` | 0.1.0 |
| 92 | a2a | `openjiuwen_core::a2a::server::runner_a2a_agent_handler::RunnerA2aAgentHandler` | `结构体` | 按智能体 ID 路由 A2A 请求。 | `crates/core/src/a2a/server/runner_a2a_agent_handler.rs` | 0.1.0 |
| 93 | a2a | `openjiuwen_core::a2a::server::runner_a2a_agent_handler::new` | `函数` | 构造一个新实例。 | `crates/core/src/a2a/server/runner_a2a_agent_handler.rs` | 0.1.0 |
| 94 | a2a | `openjiuwen_core::a2a::server::server_message_convert_util::message_to_wire_map` | `函数` | 消息towiremap。 | `crates/core/src/a2a/server/server_message_convert_util.rs` | 0.1.0 |
| 95 | a2a | `openjiuwen_core::a2a::server::server_message_convert_util::message_to_wire_map_with_fallback` | `函数` | 消息towiremapwithfallback。 | `crates/core/src/a2a/server/server_message_convert_util.rs` | 0.1.0 |
| 96 | a2a | `openjiuwen_core::a2a::server::server_message_convert_util::message_to_inputs` | `函数` | 消息toinputs。 | `crates/core/src/a2a/server/server_message_convert_util.rs` | 0.1.0 |
| 97 | a2a | `openjiuwen_core::a2a::server::stream::openjiuwen_a2a_agent_executor_mapper` | `模块` | 公开子模块。 | `crates/core/src/a2a/server/stream/mod.rs` | 0.1.0 |
| 98 | a2a | `openjiuwen_core::a2a::server::stream::openjiuwen_a2a_agent_executor_settle` | `模块` | 公开子模块。 | `crates/core/src/a2a/server/stream/mod.rs` | 0.1.0 |
| 99 | a2a | `openjiuwen_core::a2a::server::tasks::a2a_task_store` | `模块` | 公开子模块。 | `crates/core/src/a2a/server/tasks/mod.rs` | 0.1.0 |
| 100 | a2a | `openjiuwen_core::a2a::server::tasks::redis_a2a_task_store` | `模块` | 公开子模块。 | `crates/core/src/a2a/server/tasks/mod.rs` | 0.1.0 |
| 101 | a2a | `openjiuwen_core::a2a::server::transport::json_rpc_transport_wrapper` | `模块` | 公开子模块。 | `crates/core/src/a2a/server/transport/mod.rs` | 0.1.0 |
| 102 | a2a | `openjiuwen_core::a2a::server::A2aAgentHandler` | `trait` | a2a智能体处理器trait。 | `crates/core/src/a2a/server/a2a_agent_handler.rs` | 0.1.0 |
| 103 | a2a | `openjiuwen_core::a2a::server::A2aRequestContext` | `结构体` | a2a请求上下文结构体。 | `crates/core/src/a2a/server/a2a_request_context.rs` | 0.1.0 |
| 104 | a2a | `openjiuwen_core::a2a::server::RustA2aExecutor` | `结构体` | A2A server executor backed by a Rust agent in the registry. 从 ControllerAgent 和 ReActAgent 注册表依次查找智能体。 | `crates/core/src/a2a/server/openjiuwen_a2a_agent_executor.rs` | 0.1.0 |
| 105 | a2a | `openjiuwen_core::a2a::server::RedisA2aTaskStore` | `结构体` | redisa2a任务存储结构体。 | `crates/core/src/a2a/server/tasks/redis_a2a_task_store.rs` | 0.1.0 |
| 106 | a2a | `openjiuwen_core::a2a::server::json_rpc_transport_wrapper` | `模块` | jsonrpctransportwrapper模块。 | `crates/core/src/a2a/server/mod.rs` | 0.1.0 |
| 107 | a2a | `openjiuwen_core::a2a::server::build_json_rpc_card_from_json` | `函数` | 创建jsonrpc卡片fromjson。 | `crates/core/src/a2a/common/a2a_sdk_agent_card_factory.rs` | 0.1.0 |
| 108 | a2a | `openjiuwen_core::a2a::client_event_to_map` | `函数` | 客户端事件tomap。 | `crates/core/src/a2a/client/merge/a2a_event_result_merger.rs` | 0.1.0 |
| 109 | a2a | `openjiuwen_core::a2a::merge_events` | `函数` | 合并events。 | `crates/core/src/a2a/client/merge/a2a_event_result_merger.rs` | 0.1.0 |
| 110 | a2a | `openjiuwen_core::a2a::merge_raw_events` | `函数` | 合并rawevents。 | `crates/core/src/a2a/client/merge/a2a_event_result_merger.rs` | 0.1.0 |
| 111 | common | `openjiuwen_core::common::exception::StatusCode` | `枚举` | statuscode枚举。 | `crates/core/src/common/exception.rs` | 0.1.0 |
| 112 | common | `openjiuwen_core::common::exception::code` | `函数` | code。 | `crates/core/src/common/exception.rs` | 0.1.0 |
| 113 | common | `openjiuwen_core::common::exception::ExceptionClass` | `枚举` | exceptionclass枚举。 | `crates/core/src/common/exception.rs` | 0.1.0 |
| 114 | common | `openjiuwen_core::common::exception::BaseError` | `枚举` | base错误枚举。 | `crates/core/src/common/exception.rs` | 0.1.0 |
| 115 | common | `openjiuwen_core::common::exception::status` | `函数` | status。 | `crates/core/src/common/exception.rs` | 0.1.0 |
| 116 | common | `openjiuwen_core::common::exception::format_template` | `函数` | formattemplate。 | `crates/core/src/common/exception.rs` | 0.1.0 |
| 117 | common | `openjiuwen_core::common::exception::render_message` | `函数` | render消息。 | `crates/core/src/common/exception.rs` | 0.1.0 |
| 118 | common | `openjiuwen_core::common::exception::build_error` | `函数` | 创建错误。 | `crates/core/src/common/exception.rs` | 0.1.0 |
| 119 | common | `openjiuwen_core::common::exception::build_error_with_cause` | `函数` | 创建错误withcause。 | `crates/core/src/common/exception.rs` | 0.1.0 |
| 120 | common | `openjiuwen_core::common::exception::build_error_with_kv` | `函数` | 创建错误withkv。 | `crates/core/src/common/exception.rs` | 0.1.0 |
| 121 | common | `openjiuwen_core::common::exception::build_error_full` | `函数` | 创建错误full。 | `crates/core/src/common/exception.rs` | 0.1.0 |
| 122 | common | `openjiuwen_core::common::exception::system_error` | `函数` | system错误。 | `crates/core/src/common/exception.rs` | 0.1.0 |
| 123 | common | `openjiuwen_core::common::exception::validate_error` | `函数` | 校验错误。 | `crates/core/src/common/exception.rs` | 0.1.0 |
| 124 | common | `openjiuwen_core::common::exception::execution_error` | `函数` | execution错误。 | `crates/core/src/common/exception.rs` | 0.1.0 |
| 125 | common | `openjiuwen_core::common::exception::raise_error` | `函数` | raise错误。 | `crates/core/src/common/exception.rs` | 0.1.0 |
| 126 | common | `openjiuwen_core::common::exception::terminate` | `函数` | terminate。 | `crates/core/src/common/exception.rs` | 0.1.0 |
| 127 | common | `openjiuwen_core::common::exception::runner_terminate` | `函数` | 运行器terminate。 | `crates/core/src/common/exception.rs` | 0.1.0 |
| 128 | common | `openjiuwen_core::common::exception::resolve_exception_class` | `函数` | resolveexceptionclass。 | `crates/core/src/common/exception.rs` | 0.1.0 |
| 129 | common | `openjiuwen_core::common::exception::resolve_exception` | `函数` | resolveexception。 | `crates/core/src/common/exception.rs` | 0.1.0 |
| 130 | common | `openjiuwen_core::common::exception::ErrorMessageTemplate` | `结构体` | 错误消息template结构体。 | `crates/core/src/common/exception.rs` | 0.1.0 |
| 131 | common | `openjiuwen_core::common::exception::new` | `函数` | 构造一个新实例。 | `crates/core/src/common/exception.rs` | 0.1.0 |
| 132 | common | `openjiuwen_core::common::exception::StatusCodeTemplate` | `结构体` | statuscodetemplate结构体。 | `crates/core/src/common/exception.rs` | 0.1.0 |
| 133 | common | `openjiuwen_core::common::exception::StatusCodeSpec` | `结构体` | statuscodespec结构体。 | `crates/core/src/common/exception.rs` | 0.1.0 |
| 134 | common | `openjiuwen_core::common::exception::from` | `函数` | from。 | `crates/core/src/common/exception.rs` | 0.1.0 |
| 135 | common | `openjiuwen_core::common::logging::LogLevel` | `枚举` | loglevel枚举。 | `crates/core/src/common/logging.rs` | 0.1.0 |
| 136 | common | `openjiuwen_core::common::logging::to_level_filter` | `函数` | tolevelfilter。 | `crates/core/src/common/logging.rs` | 0.1.0 |
| 137 | common | `openjiuwen_core::common::logging::Logger` | `结构体` | logger结构体。 | `crates/core/src/common/logging.rs` | 0.1.0 |
| 138 | common | `openjiuwen_core::common::logging::new` | `函数` | 构造一个新实例。 | `crates/core/src/common/logging.rs` | 0.1.0 |
| 139 | common | `openjiuwen_core::common::logging::Loggers` | `结构体` | loggers结构体。 | `crates/core/src/common/logging.rs` | 0.1.0 |
| 140 | common | `openjiuwen_core::common::logging::common` | `函数` | common。 | `crates/core/src/common/logging.rs` | 0.1.0 |
| 141 | common | `openjiuwen_core::common::logging::LogManager` | `结构体` | log管理器结构体。 | `crates/core/src/common/logging.rs` | 0.1.0 |
| 142 | common | `openjiuwen_core::common::logging::initialize` | `函数` | initialize。 | `crates/core/src/common/logging.rs` | 0.1.0 |
| 143 | common | `openjiuwen_core::common::logging::init` | `函数` | init。 | `crates/core/src/common/logging.rs` | 0.1.0 |
| 144 | common | `openjiuwen_core::common::schema::BaseCard` | `结构体` | base卡片结构体。 | `crates/core/src/common/schema.rs` | 0.1.0 |
| 145 | common | `openjiuwen_core::common::schema::new` | `函数` | 构造一个新实例。 | `crates/core/src/common/schema.rs` | 0.1.0 |
| 146 | common | `openjiuwen_core::common::schema::ParamType` | `枚举` | param类型枚举。 | `crates/core/src/common/schema.rs` | 0.1.0 |
| 147 | common | `openjiuwen_core::common::schema::Param` | `结构体` | param结构体。 | `crates/core/src/common/schema.rs` | 0.1.0 |
| 148 | common | `openjiuwen_core::common::schema::string` | `函数` | string。 | `crates/core/src/common/schema.rs` | 0.1.0 |
| 149 | common | `openjiuwen_core::common::runner_config::MessageQueueType` | `枚举` | 消息queue类型枚举。 | `crates/core/src/common/runner_config.rs` | 0.1.0 |
| 150 | common | `openjiuwen_core::common::runner_config::as_str` | `函数` | asstr。 | `crates/core/src/common/runner_config.rs` | 0.1.0 |
| 151 | common | `openjiuwen_core::common::TagMatchStrategy` | `枚举` | tagmatchstrategy枚举。 | `crates/core/src/common/tag_match_strategy.rs` | 0.1.0 |
| 152 | context | `openjiuwen_core::context::ContextEngine` | `结构体` | 上下文engine结构体。 | `crates/core/src/context/context_engine.rs` | 0.1.0 |
| 153 | context | `openjiuwen_core::context::ProcessorFactory` | `类型别名` | processor工厂类型别名。 | `crates/core/src/context/context_engine.rs` | 0.1.0 |
| 154 | context | `openjiuwen_core::context::has_processor` | `函数` | 判断是否拥有processor。 | `crates/core/src/context/context_engine.rs` | 0.1.0 |
| 155 | context | `openjiuwen_core::context::register_processor` | `函数` | 注册processor。 | `crates/core/src/context/context_engine.rs` | 0.1.0 |
| 156 | context | `openjiuwen_core::context::ContextEngineConfig` | `结构体` | 上下文engine配置结构体。 | `crates/core/src/context/context_engine_config.rs` | 0.1.0 |
| 157 | context | `openjiuwen_core::context::ModelContext` | `结构体` | 模型上下文结构体。 | `crates/core/src/context/model_context.rs` | 0.1.0 |
| 158 | context | `openjiuwen_core::context::ContextProcessor` | `trait` | 上下文processortrait。 | `crates/core/src/context/processor/base.rs` | 0.1.0 |
| 159 | context | `openjiuwen_core::context::ProcessResult` | `结构体` | process结果结构体。 | `crates/core/src/context/processor/base.rs` | 0.1.0 |
| 160 | context | `openjiuwen_core::context::ProcessorContext` | `trait` | processor上下文trait。 | `crates/core/src/context/processor/base.rs` | 0.1.0 |
| 161 | context | `openjiuwen_core::context::ContextStats` | `结构体` | 上下文stats结构体。 | `crates/core/src/context/schema.rs` | 0.1.0 |
| 162 | context | `openjiuwen_core::context::ContextWindow` | `结构体` | 上下文window结构体。 | `crates/core/src/context/schema.rs` | 0.1.0 |
| 163 | context | `openjiuwen_core::context::ProcessorSpec` | `结构体` | processorspec结构体。 | `crates/core/src/context/schema.rs` | 0.1.0 |
| 164 | context | `openjiuwen_core::context::OffloadCapableContext` | `trait` | offloadcapable上下文trait。 | `crates/core/src/context/schema.rs` | 0.1.0 |
| 165 | context | `openjiuwen_core::context::StatefulContext` | `trait` | stateful上下文trait。 | `crates/core/src/context/schema.rs` | 0.1.0 |
| 166 | context | `openjiuwen_core::context::SessionHistoryLoader` | `trait` | 会话historyloadertrait。 | `crates/core/src/context/session_history_loader.rs` | 0.1.0 |
| 167 | context | `openjiuwen_core::context::TokenCounter` | `trait` | tokencountertrait。 | `crates/core/src/context/token.rs` | 0.1.0 |
| 168 | controller | `openjiuwen_core::controller::{EventHandler` | `模块` | {event处理器模块。 | `crates/core/src/controller/mod.rs` | 0.1.0 |
| 169 | controller | `openjiuwen_core::controller::EventHandlerInput` | `结构体` | 事件处理器输入结构体。 | `crates/core/src/controller/modules/event_handler.rs` | 0.1.0 |
| 170 | controller | `openjiuwen_core::controller::Task` | `结构体` | 任务结构体。 | `crates/core/src/controller/task.rs` | 0.1.0 |
| 171 | controller | `openjiuwen_core::controller::TaskFilter` | `结构体` | 任务filter结构体。 | `crates/core/src/controller/task.rs` | 0.1.0 |
| 172 | controller | `openjiuwen_core::controller::TaskStatus` | `枚举` | 任务status枚举。 | `crates/core/src/controller/task.rs` | 0.1.0 |
| 173 | controller | `openjiuwen_core::controller::ControllerOutput` | `结构体` | controller输出结构体。 | `crates/core/src/controller/schema/controller_output.rs` | 0.1.0 |
| 174 | controller | `openjiuwen_core::controller::ControllerOutputChunk` | `结构体` | controller输出chunk结构体。 | `crates/core/src/controller/schema/controller_output.rs` | 0.1.0 |
| 175 | controller | `openjiuwen_core::controller::ControllerOutputPayload` | `结构体` | controller输出payload结构体。 | `crates/core/src/controller/schema/controller_output.rs` | 0.1.0 |
| 176 | controller | `openjiuwen_core::controller::ControllerOutputConverter` | `结构体` | controller输出converter结构体。 | `crates/core/src/controller/schema/controller_output_converter.rs` | 0.1.0 |
| 177 | controller | `openjiuwen_core::controller::DataFrame` | `枚举` | dataframe枚举。 | `crates/core/src/controller/schema/data_frame.rs` | 0.1.0 |
| 178 | controller | `openjiuwen_core::controller::ControllerEvent` | `枚举` | controller事件枚举。 | `crates/core/src/controller/schema/event.rs` | 0.1.0 |
| 179 | controller | `openjiuwen_core::controller::Event` | `结构体` | 事件结构体。 | `crates/core/src/controller/schema/event.rs` | 0.1.0 |
| 180 | controller | `openjiuwen_core::controller::FollowUpEvent` | `结构体` | followup事件结构体。 | `crates/core/src/controller/schema/event.rs` | 0.1.0 |
| 181 | controller | `openjiuwen_core::controller::InputEvent` | `结构体` | 输入事件结构体。 | `crates/core/src/controller/schema/event.rs` | 0.1.0 |
| 182 | controller | `openjiuwen_core::controller::TaskCompletionEvent` | `结构体` | 任务completion事件结构体。 | `crates/core/src/controller/schema/event.rs` | 0.1.0 |
| 183 | controller | `openjiuwen_core::controller::TaskFailedEvent` | `结构体` | 任务failed事件结构体。 | `crates/core/src/controller/schema/event.rs` | 0.1.0 |
| 184 | controller | `openjiuwen_core::controller::TaskInteractionEvent` | `结构体` | 任务interaction事件结构体。 | `crates/core/src/controller/schema/event.rs` | 0.1.0 |
| 185 | controller | `openjiuwen_core::controller::EventType` | `枚举` | 事件类型枚举。 | `crates/core/src/controller/schema/event_type.rs` | 0.1.0 |
| 186 | controller | `openjiuwen_core::controller::ControllerConfig` | `结构体` | controller配置结构体。 | `crates/core/src/controller/config.rs` | 0.1.0 |
| 187 | duplexagent | `openjiuwen_core::duplexagent::protocol::RpcKind` | `枚举` | 业务方法名不会改变 HTTP 动作，也不能授权读取额外的响应头。需启用 feature：duplex_core + (tools-mcp 或 a2a_remote)。 | `crates/core/src/duplex_agent/protocol/common/duplexagent/sessionadapter/rpc_transport.rs` | 0.1.0 |
| 188 | duplexagent | `openjiuwen_core::duplexagent::protocol::check_status` | `函数` | 解析协议状态。需启用 feature：duplex_core + (tools-mcp 或 a2a_remote)。 | `crates/core/src/duplex_agent/protocol/common/duplexagent/sessionadapter/rpc_transport.rs` | 0.1.0 |
| 189 | duplexagent | `openjiuwen_core::duplexagent::protocol::A2aCallAdapter` | `结构体` | 将会话工具调用转换为一次 A2A 流式委派。需启用 feature：duplex_core + a2a_remote。 | `crates/core/src/duplex_agent/protocol/a2a/duplexagent/sessionadapter/a2a_call_adapter.rs` | 0.1.0 |
| 190 | duplexagent | `openjiuwen_core::duplexagent::protocol::A2aHttp` | `结构体` | 绑定宿主的 HTTP 实现。需启用 feature：duplex_core + a2a_remote。 | `crates/core/src/duplex_agent/protocol/a2a/duplexagent/sessionadapter/a2a_http.rs` | 0.1.0 |
| 191 | duplexagent | `openjiuwen_core::duplexagent::protocol::A2aHttpRequest` | `结构体` | 给宿主 HTTP 实现的完整请求。需启用 feature：duplex_core + a2a_remote。 | `crates/core/src/duplex_agent/protocol/a2a/duplexagent/sessionadapter/a2a_http_request.rs` | 0.1.0 |
| 192 | duplexagent | `openjiuwen_core::duplexagent::protocol::A2aIngressAdapter` | `结构体` | DA 会话的委派回复端口。需启用 feature：duplex_core + a2a_remote。 | `crates/core/src/duplex_agent/protocol/a2a/duplexagent/sessionadapter/a2a_ingress_adapter.rs` | 0.1.0 |
| 193 | duplexagent | `openjiuwen_core::duplexagent::protocol::A2aRoute` | `结构体` | 委派目标。需启用 feature：duplex_core + a2a_remote。 | `crates/core/src/duplex_agent/protocol/a2a/duplexagent/sessionadapter/a2a_call_adapter.rs` | 0.1.0 |
| 194 | duplexagent | `openjiuwen_core::duplexagent::protocol::A2aRpcHandler` | `结构体` | 每个服务注册独享的入站 JSON-RPC 处理器。需启用 feature：duplex_core + a2a_remote。 | `crates/core/src/duplex_agent/protocol/a2a/duplexagent/sessionadapter/a2a_rpc_handler.rs` | 0.1.0 |
| 195 | duplexagent | `openjiuwen_core::duplexagent::protocol::A2aRpcPublisher` | `结构体` | 绑定 RPC 请求标识、任务快照和流接收者。需启用 feature：duplex_core + a2a_remote。 | `crates/core/src/duplex_agent/protocol/a2a/duplexagent/sessionadapter/a2a_rpc_publisher.rs` | 0.1.0 |
| 196 | duplexagent | `openjiuwen_core::duplexagent::protocol::A2aRpcRequest` | `结构体` | 解析结果。需启用 feature：duplex_core + a2a_remote。 | `crates/core/src/duplex_agent/protocol/a2a/duplexagent/sessionadapter/a2a_rpc_request.rs` | 0.1.0 |
| 197 | duplexagent | `openjiuwen_core::duplexagent::protocol::A2aRpcSend` | `结构体` | 已校验的委派内容。需启用 feature：duplex_core + a2a_remote。 | `crates/core/src/duplex_agent/protocol/a2a/duplexagent/sessionadapter/a2a_rpc_send.rs` | 0.1.0 |
| 198 | duplexagent | `openjiuwen_core::duplexagent::protocol::HttpRpcTransport` | `结构体` | 禁用重定向和隐式重试的原生 HTTP 传输。需启用 feature：duplex_core + (tools-mcp 或 a2a_remote)。 | `crates/core/src/duplex_agent/protocol/common/duplexagent/sessionadapter/rpc_transport.rs` | 0.1.0 |
| 199 | duplexagent | `openjiuwen_core::duplexagent::protocol::McpCallAdapter` | `结构体` | MCP 会话端口。需启用 feature：duplex_core + tools-mcp。 | `crates/core/src/duplex_agent/protocol/mcp/duplexagent/sessionadapter/mcp_call_adapter.rs` | 0.1.0 |
| 200 | duplexagent | `openjiuwen_core::duplexagent::protocol::McpCatalog` | `结构体` | 绑定服务器、租户首部和目录过滤条件的快照。需启用 feature：duplex_core + tools-mcp。 | `crates/core/src/duplex_agent/protocol/mcp/duplexagent/sessionadapter/mcp_catalog.rs` | 0.1.0 |
| 201 | duplexagent | `openjiuwen_core::duplexagent::protocol::McpDiscovery` | `结构体` | 按服务端顺序拼接的完整目录以及可复用的无状态协议版本。需启用 feature：duplex_core + tools-mcp。 | `crates/core/src/duplex_agent/protocol/mcp/duplexagent/sessionadapter/mcp_call_adapter.rs` | 0.1.0 |
| 202 | duplexagent | `openjiuwen_core::duplexagent::protocol::McpHttp` | `结构体` | 将宿主 HTTP 处理器绑定到 MCP，工具调用读取原始分块，协商和目录请求读取完整响应。需启用 feature：duplex_core + tools-mcp。 | `crates/core/src/duplex_agent/protocol/mcp/duplexagent/sessionadapter/mcp_http.rs` | 0.1.0 |
| 203 | duplexagent | `openjiuwen_core::duplexagent::protocol::McpPayload` | `结构体` | 在工具最终参数上填充缺省值并校验当前目录的 JSON Schema。需启用 feature：duplex_core + tools-mcp。 | `crates/core/src/duplex_agent/protocol/mcp/duplexagent/sessionadapter/mcp_payload.rs` | 0.1.0 |
| 204 | duplexagent | `openjiuwen_core::duplexagent::protocol::McpResult` | `结构体` | 结构化输出优先。需启用 feature：duplex_core + tools-mcp。 | `crates/core/src/duplex_agent/protocol/mcp/duplexagent/sessionadapter/mcp_result.rs` | 0.1.0 |
| 205 | duplexagent | `openjiuwen_core::duplexagent::protocol::McpRoute` | `结构体` | 一次调用确定的 MCP 目标、工具与请求选项。需启用 feature：duplex_core + tools-mcp。 | `crates/core/src/duplex_agent/protocol/mcp/duplexagent/sessionadapter/mcp_call_adapter.rs` | 0.1.0 |
| 206 | duplexagent | `openjiuwen_core::duplexagent::protocol::McpStop` | `结构体` | 独立停止命令。需启用 feature：duplex_core + tools-mcp。 | `crates/core/src/duplex_agent/protocol/mcp/duplexagent/sessionadapter/mcp_call_adapter.rs` | 0.1.0 |
| 207 | duplexagent | `openjiuwen_core::duplexagent::protocol::McpToolDescriptor` | `结构体` | 一条目录记录。需启用 feature：duplex_core + tools-mcp。 | `crates/core/src/duplex_agent/protocol/mcp/duplexagent/sessionadapter/mcp_tool_descriptor.rs` | 0.1.0 |
| 208 | duplexagent | `openjiuwen_core::duplexagent::protocol::RpcCallbacks` | `结构体` | 宿主 HTTP 推送接口。需启用 feature：duplex_core + (tools-mcp 或 a2a_remote)。 | `crates/core/src/duplex_agent/protocol/common/duplexagent/sessionadapter/rpc_callbacks.rs` | 0.1.0 |
| 209 | duplexagent | `openjiuwen_core::duplexagent::protocol::RpcFailure` | `结构体` | 可供重试决策使用的传输证据。需启用 feature：duplex_core + (tools-mcp 或 a2a_remote)。 | `crates/core/src/duplex_agent/protocol/common/duplexagent/sessionadapter/rpc_transport.rs` | 0.1.0 |
| 210 | duplexagent | `openjiuwen_core::duplexagent::protocol::RpcFrames` | `结构体` | 记录请求送出和响应到达。需启用 feature：duplex_core + (tools-mcp 或 a2a_remote)。 | `crates/core/src/duplex_agent/protocol/common/duplexagent/sessionadapter/rpc_frames.rs` | 0.1.0 |
| 211 | duplexagent | `openjiuwen_core::duplexagent::protocol::RpcHttpResponse` | `结构体` | 宿主 HTTP 回调返回的原始状态、首部和字节正文。需启用 feature：duplex_core + (tools-mcp 或 a2a_remote)。 | `crates/core/src/duplex_agent/protocol/common/duplexagent/sessionadapter/rpc_http_response.rs` | 0.1.0 |
| 212 | duplexagent | `openjiuwen_core::duplexagent::protocol::RpcRequest` | `结构体` | 单次交换的地址、剩余时间和协议参数。需启用 feature：duplex_core + (tools-mcp 或 a2a_remote)。 | `crates/core/src/duplex_agent/protocol/common/duplexagent/sessionadapter/rpc_transport.rs` | 0.1.0 |
| 213 | duplexagent | `openjiuwen_core::duplexagent::protocol::RpcTransport` | `trait` | 可替换的单次传输。需启用 feature：duplex_core + (tools-mcp 或 a2a_remote)。 | `crates/core/src/duplex_agent/protocol/common/duplexagent/sessionadapter/rpc_transport.rs` | 0.1.0 |
| 214 | duplexagent | `openjiuwen_core::duplexagent::protocol::RpcCancel` | `类型别名` | 提前停止接收、预算耗尽或溢出时，释放一次宿主流。需启用 feature：duplex_core + (tools-mcp 或 a2a_remote)。 | `crates/core/src/duplex_agent/protocol/common/duplexagent/sessionadapter/rpc_callbacks.rs` | 0.1.0 |
| 215 | duplexagent | `openjiuwen_core::duplexagent::protocol::RpcResult` | `类型别名` | 远程调用的返回值或带有发送状态的错误。需启用 feature：duplex_core + (tools-mcp 或 a2a_remote)。 | `crates/core/src/duplex_agent/protocol/common/duplexagent/sessionadapter/rpc_transport.rs` | 0.1.0 |
| 216 | duplexagent | `openjiuwen_core::duplexagent::react::ReactRuntimeConfig` | `结构体` | 端侧本地回合的模型、提示词和增量输出选项。需启用 feature：duplex_core。 | `crates/core/src/duplex_agent/duplex/runtime/config.rs` | 0.1.0 |
| 217 | duplexagent | `openjiuwen_core::duplexagent::session::ExecutionClass` | `枚举` | 工具执行类别，控制长短任务之间的抢占。需启用 feature：duplex_core。 | `crates/core/src/duplex_agent/duplex/api/duplexagent/api/session/session_api.rs` | 0.1.0 |
| 218 | duplexagent | `openjiuwen_core::duplexagent::session::FinishScope` | `枚举` | 强制结束的作用范围。需启用 feature：duplex_core。 | `crates/core/src/duplex_agent/duplex/api/duplexagent/api/session/session_api.rs` | 0.1.0 |
| 219 | duplexagent | `openjiuwen_core::duplexagent::session::Match` | `枚举` | 匹配结果。需启用 feature：duplex_core。 | `crates/core/src/duplex_agent/duplex/api/duplexagent/api/session/session_api.rs` | 0.1.0 |
| 220 | duplexagent | `openjiuwen_core::duplexagent::session::PortError` | `枚举` | 跨端口的失败。需启用 feature：duplex_core。 | `crates/core/src/duplex_agent/duplex/api/duplexagent/api/session/session_api.rs` | 0.1.0 |
| 221 | duplexagent | `openjiuwen_core::duplexagent::session::PreparedCall` | `枚举` | 调用前策略可以改写参数或直接提供未发送的本地结果。需启用 feature：duplex_core。 | `crates/core/src/duplex_agent/duplex/api/duplexagent/api/session/session_api.rs` | 0.1.0 |
| 222 | duplexagent | `openjiuwen_core::duplexagent::session::ReportKind` | `枚举` | 工具事实类型。需启用 feature：duplex_core。 | `crates/core/src/duplex_agent/duplex/api/duplexagent/api/session/session_api.rs` | 0.1.0 |
| 223 | duplexagent | `openjiuwen_core::duplexagent::session::SendEvidence` | `枚举` | 工具发送或执行的证据，决定非幂等调用是否允许重试。需启用 feature：duplex_core。 | `crates/core/src/duplex_agent/duplex/api/duplexagent/api/session/session_api.rs` | 0.1.0 |
| 224 | duplexagent | `openjiuwen_core::duplexagent::session::Target` | `枚举` | 取消目标。需启用 feature：duplex_core。 | `crates/core/src/duplex_agent/duplex/api/duplexagent/api/session/session_api.rs` | 0.1.0 |
| 225 | duplexagent | `openjiuwen_core::duplexagent::session::WindowUse` | `枚举` | 读取上下文的用途。需启用 feature：duplex_core。 | `crates/core/src/duplex_agent/duplex/api/duplexagent/api/session/session_api.rs` | 0.1.0 |
| 226 | duplexagent | `openjiuwen_core::duplexagent::session::Agent` | `结构体` | 共享定义和容量池的智能体句柄。需启用 feature：duplex_core。 | `crates/core/src/duplex_agent/duplex/core/duplexagent/sessionloop/agent_runtime.rs` | 0.1.0 |
| 227 | duplexagent | `openjiuwen_core::duplexagent::session::Answer` | `结构体` | 最终答复。需启用 feature：duplex_core。 | `crates/core/src/duplex_agent/duplex/api/duplexagent/api/session/session_api.rs` | 0.1.0 |
| 228 | duplexagent | `openjiuwen_core::duplexagent::session::Bindings` | `结构体` | 组装时固定的宿主端口。需启用 feature：duplex_core。 | `crates/core/src/duplex_agent/duplex/api/duplexagent/api/session/session_api.rs` | 0.1.0 |
| 229 | duplexagent | `openjiuwen_core::duplexagent::session::BoundCall` | `结构体` | 只允许向已绑定调用报告事实。需启用 feature：duplex_core。 | `crates/core/src/duplex_agent/duplex/api/duplexagent/api/session/session_api.rs` | 0.1.0 |
| 230 | duplexagent | `openjiuwen_core::duplexagent::session::Call` | `结构体` | 模型或匹配器给出的工具调用计划。需启用 feature：duplex_core。 | `crates/core/src/duplex_agent/duplex/api/duplexagent/api/session/session_api.rs` | 0.1.0 |
| 231 | duplexagent | `openjiuwen_core::duplexagent::session::Completion` | `结构体` | 轮次结束时传给宿主的只读信息。需启用 feature：duplex_core。 | `crates/core/src/duplex_agent/duplex/api/duplexagent/api/session/session_api.rs` | 0.1.0 |
| 232 | duplexagent | `openjiuwen_core::duplexagent::session::Definition` | `结构体` | 智能体配置。需启用 feature：duplex_core。 | `crates/core/src/duplex_agent/duplex/api/duplexagent/api/session/session_api.rs` | 0.1.0 |
| 233 | duplexagent | `openjiuwen_core::duplexagent::session::Execution` | `结构体` | 已绑定作用域的单次执行。需启用 feature：duplex_core。 | `crates/core/src/duplex_agent/duplex/api/duplexagent/api/session/session_api.rs` | 0.1.0 |
| 234 | duplexagent | `openjiuwen_core::duplexagent::session::Frame` | `结构体` | 从 1 递增的生成帧。需启用 feature：duplex_core。 | `crates/core/src/duplex_agent/duplex/api/duplexagent/api/session/session_api.rs` | 0.1.0 |
| 235 | duplexagent | `openjiuwen_core::duplexagent::session::FrameSink` | `结构体` | 仅绑定到本次模型尝试的回调。需启用 feature：duplex_core。 | `crates/core/src/duplex_agent/duplex/api/duplexagent/api/session/session_api.rs` | 0.1.0 |
| 236 | duplexagent | `openjiuwen_core::duplexagent::session::Handle` | `结构体` | 物理执行句柄。需启用 feature：duplex_core。 | `crates/core/src/duplex_agent/duplex/api/duplexagent/api/session/session_api.rs` | 0.1.0 |
| 237 | duplexagent | `openjiuwen_core::duplexagent::session::Input` | `结构体` | 一次用户请求。需启用 feature：duplex_core。 | `crates/core/src/duplex_agent/duplex/api/duplexagent/api/session/session_api.rs` | 0.1.0 |
| 238 | duplexagent | `openjiuwen_core::duplexagent::session::Live` | `结构体` | 受阶段期限约束的只读存活信号。需启用 feature：duplex_core。 | `crates/core/src/duplex_agent/duplex/api/duplexagent/api/session/session_api.rs` | 0.1.0 |
| 239 | duplexagent | `openjiuwen_core::duplexagent::session::MemoryContext` | `结构体` | 一代会话的内存上下文，无外部存储。需启用 feature：duplex_core。 | `crates/core/src/duplex_agent/duplex/api/duplexagent/api/session/session_api.rs` | 0.1.0 |
| 240 | duplexagent | `openjiuwen_core::duplexagent::session::Message` | `结构体` | 历史行。需启用 feature：duplex_core。 | `crates/core/src/duplex_agent/duplex/api/duplexagent/api/session/session_api.rs` | 0.1.0 |
| 241 | duplexagent | `openjiuwen_core::duplexagent::session::NoHooks` | `结构体` | 默认钩子。需启用 feature：duplex_core。 | `crates/core/src/duplex_agent/duplex/api/duplexagent/api/session/session_api.rs` | 0.1.0 |
| 242 | duplexagent | `openjiuwen_core::duplexagent::session::Policy` | `结构体` | 目录中固定到调用的策略。需启用 feature：duplex_core。 | `crates/core/src/duplex_agent/duplex/api/duplexagent/api/session/session_api.rs` | 0.1.0 |
| 243 | duplexagent | `openjiuwen_core::duplexagent::session::RailChain` | `结构体` | 预编译的钩子订阅链。需启用 feature：duplex_core。 | `crates/core/src/duplex_agent/duplex/api/duplexagent/api/session/session_api.rs` | 0.1.0 |
| 244 | duplexagent | `openjiuwen_core::duplexagent::session::Receipt` | `结构体` | 单项操作回执。需启用 feature：duplex_core。 | `crates/core/src/duplex_agent/duplex/api/duplexagent/api/session/session_api.rs` | 0.1.0 |
| 245 | duplexagent | `openjiuwen_core::duplexagent::session::Reply` | `结构体` | 委派回复。需启用 feature：duplex_core。 | `crates/core/src/duplex_agent/duplex/api/duplexagent/api/session/session_api.rs` | 0.1.0 |
| 246 | duplexagent | `openjiuwen_core::duplexagent::session::Report` | `结构体` | 工具的一条版本化事实。需启用 feature：duplex_core。 | `crates/core/src/duplex_agent/duplex/api/duplexagent/api/session/session_api.rs` | 0.1.0 |
| 247 | duplexagent | `openjiuwen_core::duplexagent::session::RequestReceipt` | `结构体` | 同一输入的接收和终止回执，相同 input_id 共享结果。需启用 feature：duplex_core。 | `crates/core/src/duplex_agent/duplex/api/duplexagent/api/session/session_api.rs` | 0.1.0 |
| 248 | duplexagent | `openjiuwen_core::duplexagent::session::RoundInput` | `结构体` | 冻结后的输入，input 至少包含一个用户行或一批工具行。需启用 feature：duplex_core。 | `crates/core/src/duplex_agent/duplex/api/duplexagent/api/session/session_api.rs` | 0.1.0 |
| 249 | duplexagent | `openjiuwen_core::duplexagent::session::Scope` | `结构体` | 租户、智能体、设备和会话共同确定隔离范围。需启用 feature：duplex_core。 | `crates/core/src/duplex_agent/duplex/api/duplexagent/api/session/session_api.rs` | 0.1.0 |
| 250 | duplexagent | `openjiuwen_core::duplexagent::session::Session` | `结构体` | 绑定单个作用域和代的会话句柄。需启用 feature：duplex_core。 | `crates/core/src/duplex_agent/duplex/core/duplexagent/sessionloop/agent_runtime.rs` | 0.1.0 |
| 251 | duplexagent | `openjiuwen_core::duplexagent::session::SessionEngine` | `结构体` | 双工会话引擎的组装入口。需启用 feature：duplex_core。 | `crates/core/src/duplex_agent/duplex/core/duplexagent/sessionloop/session_engine.rs` | 0.1.0 |
| 252 | duplexagent | `openjiuwen_core::duplexagent::session::Snapshot` | `结构体` | 一代会话载入的历史和环境。需启用 feature：duplex_core。 | `crates/core/src/duplex_agent/duplex/api/duplexagent/api/session/session_api.rs` | 0.1.0 |
| 253 | duplexagent | `openjiuwen_core::duplexagent::session::View` | `结构体` | 某次准备或生成所见的只读快照。需启用 feature：duplex_core。 | `crates/core/src/duplex_agent/duplex/api/duplexagent/api/session/session_api.rs` | 0.1.0 |
| 254 | duplexagent | `openjiuwen_core::duplexagent::session::Write` | `结构体` | 连续版本的一次提交。需启用 feature：duplex_core。 | `crates/core/src/duplex_agent/duplex/api/duplexagent/api/session/session_api.rs` | 0.1.0 |
| 255 | duplexagent | `openjiuwen_core::duplexagent::session::Context` | `trait` | 一代会话独占的上下文端口。需启用 feature：duplex_core。 | `crates/core/src/duplex_agent/duplex/api/duplexagent/api/session/session_api.rs` | 0.1.0 |
| 256 | duplexagent | `openjiuwen_core::duplexagent::session::Hooks` | `trait` | 会话钩子。需启用 feature：duplex_core。 | `crates/core/src/duplex_agent/duplex/api/duplexagent/api/session/session_api.rs` | 0.1.0 |
| 257 | duplexagent | `openjiuwen_core::duplexagent::session::Matcher` | `trait` | 接收只读匹配窗口的前置或竞速匹配器。需启用 feature：duplex_core。 | `crates/core/src/duplex_agent/duplex/api/duplexagent/api/session/session_api.rs` | 0.1.0 |
| 258 | duplexagent | `openjiuwen_core::duplexagent::session::Model` | `trait` | 流式模型端口。需启用 feature：duplex_core。 | `crates/core/src/duplex_agent/duplex/api/duplexagent/api/session/session_api.rs` | 0.1.0 |
| 259 | duplexagent | `openjiuwen_core::duplexagent::session::Output` | `trait` | 按目标有序交付的文本通道。需启用 feature：duplex_core。 | `crates/core/src/duplex_agent/duplex/api/duplexagent/api/session/session_api.rs` | 0.1.0 |
| 260 | duplexagent | `openjiuwen_core::duplexagent::session::Replies` | `trait` | DA 需要的委派回复通道。需启用 feature：duplex_core。 | `crates/core/src/duplex_agent/duplex/api/duplexagent/api/session/session_api.rs` | 0.1.0 |
| 261 | duplexagent | `openjiuwen_core::duplexagent::session::Tools` | `trait` | 提供工具目录、执行及结果投影的宿主端口。需启用 feature：duplex_core。 | `crates/core/src/duplex_agent/duplex/api/duplexagent/api/session/session_api.rs` | 0.1.0 |
| 262 | duplexagent | `openjiuwen_core::duplexagent::session::Attributes` | `类型别名` | 会话属性、引用及持久化分片。需启用 feature：duplex_core。 | `crates/core/src/duplex_agent/duplex/api/duplexagent/api/session/session_api.rs` | 0.1.0 |
| 263 | duplexagent | `openjiuwen_core::duplexagent::session::ContextFactory` | `类型别名` | 每次打开新代时调用的上下文工厂。需启用 feature：duplex_core。 | `crates/core/src/duplex_agent/duplex/api/duplexagent/api/session/session_api.rs` | 0.1.0 |
| 264 | duplexagent | `openjiuwen_core::duplexagent::session::PortResult` | `类型别名` | 端口返回的结果。需启用 feature：duplex_core。 | `crates/core/src/duplex_agent/duplex/api/duplexagent/api/session/session_api.rs` | 0.1.0 |
| 265 | duplexagent | `openjiuwen_core::duplexagent::session::Receipts` | `类型别名` | 单次持久化结果，键为分片标识。需启用 feature：duplex_core。 | `crates/core/src/duplex_agent/duplex/api/duplexagent/api/session/session_api.rs` | 0.1.0 |
| 266 | duplexagent | `openjiuwen_core::duplexagent::session::ToolEffects` | `类型别名` | 工具回执确认时按插入顺序提交的副作用，供外部 Tools 实现使用。需启用 feature：duplex_core。 | `crates/core/src/duplex_agent/duplex/api/duplexagent/api/session/session_api.rs` | 0.1.0 |
| 267 | duplexagent | `openjiuwen_core::duplexagent::turns::DuplexTurnContext` | `结构体` | 执行器收到的输入，会话标识跨轮次不变。需启用 feature：duplex_core。 | `crates/core/src/duplex_agent/duplex/runtime/turns.rs` | 0.1.0 |
| 268 | duplexagent | `openjiuwen_core::duplexagent::turns::DuplexTurnRegistry` | `结构体` | 端侧前台调度。需启用 feature：duplex_core。 | `crates/core/src/duplex_agent/duplex/runtime/turns.rs` | 0.1.0 |
| 269 | duplexagent | `openjiuwen_core::duplexagent::turns::DuplexTurnStartRequest` | `结构体` | 宿主提交的前台请求。需启用 feature：duplex_core。 | `crates/core/src/duplex_agent/duplex/runtime/turns.rs` | 0.1.0 |
| 270 | duplexagent | `openjiuwen_core::duplexagent::turns::SingleAgentTurnExecutor` | `结构体` | 将端侧前台轮次送入同一个双工会话引擎。需启用 feature：duplex_core。 | `crates/core/src/duplex_agent/duplex/runtime/turns.rs` | 0.1.0 |
| 271 | duplexagent | `openjiuwen_core::duplexagent::turns::DuplexTurnEventSink` | `trait` | 轮次事件接收端，按产生顺序在锁外调用。需启用 feature：duplex_core。 | `crates/core/src/duplex_agent/duplex/runtime/turns.rs` | 0.1.0 |
| 272 | duplexagent | `openjiuwen_core::duplexagent::turns::DuplexTurnExecutor` | `trait` | 轮次执行器。需启用 feature：duplex_core。 | `crates/core/src/duplex_agent/duplex/runtime/turns.rs` | 0.1.0 |
| 273 | duplexagent | `openjiuwen_core::duplexagent::voice::AsrRejection` | `枚举` | 车机 ASR 的拒识类型，映射云侧 AsrRecognizePayload.rejection。需启用 feature：duplex_core。 | `crates/core/src/duplex_agent/duplex/voice/types.rs` | 0.1.0 |
| 274 | duplexagent | `openjiuwen_core::duplexagent::voice::AudioFormat` | `枚举` | 编码后的音频格式；P0 只声明蓝区已验证的两种容器。需启用 feature：duplex_core。 | `crates/core/src/duplex_agent/duplex/voice/types.rs` | 0.1.0 |
| 275 | duplexagent | `openjiuwen_core::duplexagent::voice::FcOutcome` | `枚举` | 蓝区 FC 的输出，也是本轮的门控结果。需启用 feature：duplex_core。 | `crates/core/src/duplex_agent/duplex/voice/types.rs` | 0.1.0 |
| 276 | duplexagent | `openjiuwen_core::duplexagent::voice::VoiceMatchResult` | `枚举` | matcher 结果。需启用 feature：duplex_core。 | `crates/core/src/duplex_agent/duplex/voice/types.rs` | 0.1.0 |
| 277 | duplexagent | `openjiuwen_core::duplexagent::voice::VoiceRuntimeState` | `枚举` | 端侧 voice turn 的编排状态（与 DVM 声学状态区分）。需启用 feature：duplex_core。 | `crates/core/src/duplex_agent/duplex/voice/types.rs` | 0.1.0 |
| 278 | duplexagent | `openjiuwen_core::duplexagent::voice::VoiceSpeakEvent` | `枚举` | 播报生命周期事件；供宿主/JNI 回调使用。需启用 feature：duplex_core。 | `crates/core/src/duplex_agent/duplex/voice/types.rs` | 0.1.0 |
| 279 | duplexagent | `openjiuwen_core::duplexagent::voice::VoiceState` | `枚举` | DVM 的声学状态；不用于语义拒识。需启用 feature：duplex_core。 | `crates/core/src/duplex_agent/duplex/voice/types.rs` | 0.1.0 |
| 280 | duplexagent | `openjiuwen_core::duplexagent::voice::VoiceTaskState` | `枚举` | turn 状态。需启用 feature：duplex_core。 | `crates/core/src/duplex_agent/duplex/voice/types.rs` | 0.1.0 |
| 281 | duplexagent | `openjiuwen_core::duplexagent::voice::contains_compact_tool_call` | `函数` | 文本是否仍包含 compact <tool_call> 标记（含 HTML 转义形式）。需启用 feature：duplex_core。 | `crates/core/src/duplex_agent/duplex/voice/parser.rs` | 0.1.0 |
| 282 | duplexagent | `openjiuwen_core::duplexagent::voice::parse_fc_output` | `函数` | 使用空配置解析一段 compact <tool_call> 文本。需启用 feature：duplex_core。 | `crates/core/src/duplex_agent/duplex/voice/parser.rs` | 0.1.0 |
| 283 | duplexagent | `openjiuwen_core::duplexagent::voice::parse_fc_output_with_config` | `函数` | 使用注入配置解析一段 compact <tool_call> 文本。需启用 feature：duplex_core。 | `crates/core/src/duplex_agent/duplex/voice/parser.rs` | 0.1.0 |
| 284 | duplexagent | `openjiuwen_core::duplexagent::voice::validate_audio_segment` | `函数` | 校验音频段长度与采样参数；宿主/JNI 入口可复用。需启用 feature：duplex_core。 | `crates/core/src/duplex_agent/duplex/voice/types.rs` | 0.1.0 |
| 285 | duplexagent | `openjiuwen_core::duplexagent::voice::AsrConfig` | `结构体` | ASR 端口配置。需启用 feature：duplex_core。 | `crates/core/src/duplex_agent/duplex/voice/types.rs` | 0.1.0 |
| 286 | duplexagent | `openjiuwen_core::duplexagent::voice::AsrFinal` | `结构体` | ASR 的一次最终结果。需启用 feature：duplex_core。 | `crates/core/src/duplex_agent/duplex/voice/types.rs` | 0.1.0 |
| 287 | duplexagent | `openjiuwen_core::duplexagent::voice::AudioFcRequest` | `结构体` | 第一段音频 FC 请求。需启用 feature：duplex_core。 | `crates/core/src/duplex_agent/duplex/voice/types.rs` | 0.1.0 |
| 288 | duplexagent | `openjiuwen_core::duplexagent::voice::AudioFrame` | `结构体` | 一帧宿主采集的 PCM16 音频。需启用 feature：duplex_core。 | `crates/core/src/duplex_agent/duplex/voice/types.rs` | 0.1.0 |
| 289 | duplexagent | `openjiuwen_core::duplexagent::voice::AudioSegment` | `结构体` | 一个 Utterance 的完整 PCM16 音频缓冲。需启用 feature：duplex_core。 | `crates/core/src/duplex_agent/duplex/voice/types.rs` | 0.1.0 |
| 290 | duplexagent | `openjiuwen_core::duplexagent::voice::CompactToolCallConfig` | `结构体` | 紧凑工具调用的可注入归一配置。需启用 feature：duplex_core。 | `crates/core/src/duplex_agent/duplex/voice/parser.rs` | 0.1.0 |
| 291 | duplexagent | `openjiuwen_core::duplexagent::voice::CompactToolCallParser` | `结构体` | 带注入配置的紧凑工具调用解析器。需启用 feature：duplex_core。 | `crates/core/src/duplex_agent/duplex/voice/parser.rs` | 0.1.0 |
| 292 | duplexagent | `openjiuwen_core::duplexagent::voice::DuplexVoiceConfig` | `结构体` | DVM 端口配置。需启用 feature：duplex_core。 | `crates/core/src/duplex_agent/duplex/voice/types.rs` | 0.1.0 |
| 293 | duplexagent | `openjiuwen_core::duplexagent::voice::HttpAudioFcClient` | `结构体` | OpenAI 兼容音频 FC 的 HTTP/SSE 客户端。需启用 feature：duplex_core + net-http。 | `crates/core/src/duplex_agent/duplex/voice/http_audio_fc_client.rs` | 0.1.0 |
| 294 | duplexagent | `openjiuwen_core::duplexagent::voice::HttpAudioFcConfig` | `结构体` | OpenAI 兼容音频 FC 连接配置。需启用 feature：duplex_core + net-http。 | `crates/core/src/duplex_agent/duplex/voice/http_audio_fc_client.rs` | 0.1.0 |
| 295 | duplexagent | `openjiuwen_core::duplexagent::voice::InMemoryAudioSegmentStore` | `结构体` | 进程内默认实现。需启用 feature：duplex_core。 | `crates/core/src/duplex_agent/duplex/voice/types.rs` | 0.1.0 |
| 296 | duplexagent | `openjiuwen_core::duplexagent::voice::NoopVoiceTurnListener` | `结构体` | 测试/宿主可用的空 listener。需启用 feature：duplex_core。 | `crates/core/src/duplex_agent/duplex/voice/voice_turn_runtime.rs` | 0.1.0 |
| 297 | duplexagent | `openjiuwen_core::duplexagent::voice::ParsedFcOutput` | `结构体` | 解析结果；errors 非空时调用方应把本轮视为 FcOutcome::Error，不要执行 calls 中的任何工具。需启用 feature：duplex_core。 | `crates/core/src/duplex_agent/duplex/voice/parser.rs` | 0.1.0 |
| 298 | duplexagent | `openjiuwen_core::duplexagent::voice::TextFcRequest` | `结构体` | 第二段纯文本 FC 请求。需启用 feature：duplex_core。 | `crates/core/src/duplex_agent/duplex/voice/types.rs` | 0.1.0 |
| 299 | duplexagent | `openjiuwen_core::duplexagent::voice::TextFcRound` | `结构体` | 一次 text FC 工具轮：模型输出的工具调用 + 对应执行结果。需启用 feature：duplex_core。 | `crates/core/src/duplex_agent/duplex/voice/types.rs` | 0.1.0 |
| 300 | duplexagent | `openjiuwen_core::duplexagent::voice::VoiceAgentTurnExecutor` | `结构体` | 语音前台执行器，首轮使用音频推理，后续以文本和工具回执收尾。需启用 feature：duplex_core。 | `crates/core/src/duplex_agent/duplex/voice/voice_agent_turn_executor.rs` | 0.1.0 |
| 301 | duplexagent | `openjiuwen_core::duplexagent::voice::VoiceHistoryMessage` | `结构体` | 写入历史的一条文本消息；字段与 Java 历史消息保持兼容。需启用 feature：duplex_core。 | `crates/core/src/duplex_agent/duplex/voice/types.rs` | 0.1.0 |
| 302 | duplexagent | `openjiuwen_core::duplexagent::voice::VoiceMatchContext` | `结构体` | matcher 上下文；对应 openjiuwen_extension 的 matcher 概念。需启用 feature：duplex_core。 | `crates/core/src/duplex_agent/duplex/voice/types.rs` | 0.1.0 |
| 303 | duplexagent | `openjiuwen_core::duplexagent::voice::VoiceSessionStatus` | `结构体` | DVM 会话状态。需启用 feature：duplex_core。 | `crates/core/src/duplex_agent/duplex/voice/types.rs` | 0.1.0 |
| 304 | duplexagent | `openjiuwen_core::duplexagent::voice::VoiceToolResult` | `结构体` | 工具执行结果；voice 本地类型，避免依赖 tools。需启用 feature：duplex_core。 | `crates/core/src/duplex_agent/duplex/voice/types.rs` | 0.1.0 |
| 305 | duplexagent | `openjiuwen_core::duplexagent::voice::VoiceTurnRuntime` | `结构体` | 语音 turn 运行时。需启用 feature：duplex_core。 | `crates/core/src/duplex_agent/duplex/voice/voice_turn_runtime.rs` | 0.1.0 |
| 306 | duplexagent | `openjiuwen_core::duplexagent::voice::VoiceTurnRuntimeConfig` | `结构体` | 语音 runtime 配置。需启用 feature：duplex_core。 | `crates/core/src/duplex_agent/duplex/voice/voice_turn_runtime.rs` | 0.1.0 |
| 307 | duplexagent | `openjiuwen_core::duplexagent::voice::VoiceTurnRuntimeDeps` | `结构体` | 一次语音会话的宿主依赖。需启用 feature：duplex_core。 | `crates/core/src/duplex_agent/duplex/voice/voice_turn_runtime.rs` | 0.1.0 |
| 308 | duplexagent | `openjiuwen_core::duplexagent::voice::AsrPort` | `trait` | 流式 ASR 端口。需启用 feature：duplex_core。 | `crates/core/src/duplex_agent/duplex/voice/types.rs` | 0.1.0 |
| 309 | duplexagent | `openjiuwen_core::duplexagent::voice::AudioFcPort` | `trait` | 蓝区 FC 端口；生产实现是 HTTP/SSE，测试使用 mock。需启用 feature：duplex_core。 | `crates/core/src/duplex_agent/duplex/voice/types.rs` | 0.1.0 |
| 310 | duplexagent | `openjiuwen_core::duplexagent::voice::AudioSegmentStore` | `trait` | Utterance 音频的存取端口；turn executor 只拿 utterance_id，不把大段 base64 放进 turn message。需启用 feature：duplex_core。 | `crates/core/src/duplex_agent/duplex/voice/types.rs` | 0.1.0 |
| 311 | duplexagent | `openjiuwen_core::duplexagent::voice::DuplexVoicePort` | `trait` | DVM 的声学控制面；只提供状态与 text/text_end 回灌，不提供语义拒识。需启用 feature：duplex_core。 | `crates/core/src/duplex_agent/duplex/voice/types.rs` | 0.1.0 |
| 312 | duplexagent | `openjiuwen_core::duplexagent::voice::FcStreamSink` | `trait` | FC 流式输出回调；实现可以只使用需要的回调。需启用 feature：duplex_core。 | `crates/core/src/duplex_agent/duplex/voice/types.rs` | 0.1.0 |
| 313 | duplexagent | `openjiuwen_core::duplexagent::voice::TtsPort` | `trait` | TTS 端口；宿主实现 Android TTS / 车机 TTS。需启用 feature：duplex_core。 | `crates/core/src/duplex_agent/duplex/voice/types.rs` | 0.1.0 |
| 314 | duplexagent | `openjiuwen_core::duplexagent::voice::VoiceInterruptSink` | `trait` | 对齐云侧 UserInteractionNotifyStreamState(interrupt) 的宿主中断通知。需启用 feature：duplex_core。 | `crates/core/src/duplex_agent/duplex/voice/types.rs` | 0.1.0 |
| 315 | duplexagent | `openjiuwen_core::duplexagent::voice::VoiceMatcher` | `trait` | matcher 扩展点；对应 openjiuwen_extension 的 TaskMatcher。需启用 feature：duplex_core。 | `crates/core/src/duplex_agent/duplex/voice/types.rs` | 0.1.0 |
| 316 | duplexagent | `openjiuwen_core::duplexagent::voice::VoiceToolExecutor` | `trait` | 语音 turn 的工具执行端口；由宿主/JNI 接到现有工具能力。需启用 feature：duplex_core。 | `crates/core/src/duplex_agent/duplex/voice/types.rs` | 0.1.0 |
| 317 | duplexagent | `openjiuwen_core::duplexagent::voice::VoiceToolResultSummarizer` | `trait` | 语音 turn 的宿主事件监听；JNI 后续映射为 VoiceListener。需启用 feature：duplex_core。 | `crates/core/src/duplex_agent/duplex/voice/types.rs` | 0.1.0 |
| 318 | duplexagent | `openjiuwen_core::duplexagent::voice::VoiceTurnControl` | `trait` | turn 控制端口；供宿主/JNI 取消和查询。需启用 feature：duplex_core。 | `crates/core/src/duplex_agent/duplex/voice/types.rs` | 0.1.0 |
| 319 | duplexagent | `openjiuwen_core::duplexagent::voice::VoiceTurnGate` | `trait` | 语音 turn 的 UA 原子化门控；由 SessionUaGate 适配，供自定义 executor 使用。需启用 feature：duplex_core。 | `crates/core/src/duplex_agent/duplex/voice/types.rs` | 0.1.0 |
| 320 | duplexagent | `openjiuwen_core::duplexagent::voice::VoiceTurnListener` | `trait` | 语音会话事件监听器。需启用 feature：duplex_core。 | `crates/core/src/duplex_agent/duplex/voice/types.rs` | 0.1.0 |
| 321 | duplexagent | `openjiuwen_core::duplexagent::voice::VoiceTurnProjection` | `trait` | 把第一段 FC 的 A(tool_call) 和工具 T(result) 投影到 turn 历史/事件。需启用 feature：duplex_core。 | `crates/core/src/duplex_agent/duplex/voice/types.rs` | 0.1.0 |
| 322 | duplexagent | `openjiuwen_core::duplexagent::voice::VoiceResult` | `类型别名` | 语音链路统一返回类型。需启用 feature：duplex_core。 | `crates/core/src/duplex_agent/duplex/voice/types.rs` | 0.1.0 |
| 323 | duplexagent | `openjiuwen_core::duplexagent::StreamFrame` | `枚举` | 端侧智能体的文本增量或最终控制器分片。需启用 feature：duplex_core。 | `crates/core/src/duplex_agent/duplex/runtime/mod.rs` | 0.1.0 |
| 324 | duplexagent | `openjiuwen_core::duplexagent::DuplexReActAgent` | `结构体` | 面向端侧 Java 和 Rust Runner 的单智能体双工入口。需启用 feature：duplex_core。 | `crates/core/src/duplex_agent/duplex/runtime/mod.rs` | 0.1.0 |
| 325 | duplexagent | `openjiuwen_core::duplexagent::DuplexStream` | `结构体` | 持有单个输入的输出读端。需启用 feature：duplex_core。 | `crates/core/src/duplex_agent/duplex/runtime/mod.rs` | 0.1.0 |
| 326 | graph | `openjiuwen_core::graph::Router` | `类型别名` | router类型别名。 | `crates/core/src/graph/executable.rs` | 0.1.0 |
| 327 | graph | `openjiuwen_core::graph::EdgeSource` | `枚举` | 边source枚举。 | `crates/core/src/graph/graph.rs` | 0.1.0 |
| 328 | graph | `openjiuwen_core::graph::ComponentAbility` | `枚举` | 组件ability枚举。 | `crates/core/src/graph/io.rs` | 0.1.0 |
| 329 | graph | `openjiuwen_core::graph::MAX_RECURSIVE_LIMIT` | `常量` | maxrecursivelimit常量。 | `crates/core/src/graph/pregel/constants.rs` | 0.1.0 |
| 330 | graph | `openjiuwen_core::graph::DrawableBranchRouter` | `结构体` | drawablebranchrouter结构体。 | `crates/core/src/graph/pregel/router.rs` | 0.1.0 |
| 331 | graph | `openjiuwen_core::graph::Selector` | `trait` | selectortrait。 | `crates/core/src/graph/pregel/router.rs` | 0.1.0 |
| 332 | memory | `openjiuwen_core::memory::dreaming::BusyChecker` | `类型别名` | busychecker类型别名。 | `crates/core/src/memory/dreaming/orchestrator.rs` | 0.1.0 |
| 333 | memory | `openjiuwen_core::memory::dreaming::DreamingHealth` | `结构体` | dreaminghealth结构体。 | `crates/core/src/memory/dreaming/orchestrator.rs` | 0.1.0 |
| 334 | memory | `openjiuwen_core::memory::dreaming::DreamingOrchestrator` | `结构体` | dreamingorchestrator结构体。 | `crates/core/src/memory/dreaming/orchestrator.rs` | 0.1.0 |
| 335 | memory | `openjiuwen_core::memory::dreaming::SweepFn` | `类型别名` | sweepfn类型别名。 | `crates/core/src/memory/dreaming/orchestrator.rs` | 0.1.0 |
| 336 | memory | `openjiuwen_core::memory::dreaming::DEFAULT_NAME` | `常量` | defaultname常量。 | `crates/core/src/memory/dreaming/orchestrator.rs` | 0.1.0 |
| 337 | memory | `openjiuwen_core::memory::dreaming::INITIAL_DELAY_SECONDS` | `常量` | initialdelayseconds常量。 | `crates/core/src/memory/dreaming/orchestrator.rs` | 0.1.0 |
| 338 | memory | `openjiuwen_core::memory::dreaming::MIN_INTERVAL_SECONDS` | `常量` | minintervalseconds常量。 | `crates/core/src/memory/dreaming/orchestrator.rs` | 0.1.0 |
| 339 | memory | `openjiuwen_core::memory::errors::kv_store_error` | `函数` | kv存储错误。 | `crates/core/src/memory/errors.rs` | 0.1.0 |
| 340 | memory | `openjiuwen_core::memory::external::HttpMemoryProvider` | `结构体` | base_url 是接口前缀，调用时追加 /search、/sync 或 /tool。 | `crates/core/src/memory/external/http_provider.rs` | 0.1.0 |
| 341 | memory | `openjiuwen_core::memory::external::InMemoryMemoryProvider` | `结构体` | 与 HTTP、插件 provider 使用同一套 [MemoryProvider] 生命周期。 | `crates/core/src/memory/external/in_memory_provider.rs` | 0.1.0 |
| 342 | memory | `openjiuwen_core::memory::external::PluginMemoryProvider` | `结构体` | 持有插件句柄和动态库生命周期，并缓存注册时就能读取的工具定义。 | `crates/core/src/memory/external/plugin_provider.rs` | 0.1.0 |
| 343 | memory | `openjiuwen_core::memory::external::HttpMem0Client` | `结构体` | httpmem0客户端结构体。 | `crates/core/src/memory/external/mem0_client.rs` | 0.1.0 |
| 344 | memory | `openjiuwen_core::memory::external::Mem0Client` | `trait` | mem0客户端trait。 | `crates/core/src/memory/external/mem0_client.rs` | 0.1.0 |
| 345 | memory | `openjiuwen_core::memory::external::Mem0MemoryProvider` | `结构体` | mem0记忆提供者结构体。 | `crates/core/src/memory/external/mem0_provider.rs` | 0.1.0 |
| 346 | memory | `openjiuwen_core::memory::external::OpenJiuwenMemoryProvider` | `结构体` | openjiuwen记忆提供者结构体。 | `crates/core/src/memory/external/openjiuwen_memory_provider.rs` | 0.1.0 |
| 347 | memory | `openjiuwen_core::memory::external::MemoryProvider` | `trait` | 记忆提供者trait。 | `crates/core/src/memory/external/provider.rs` | 0.1.0 |
| 348 | memory | `openjiuwen_core::memory::external::ProviderCallContext` | `结构体` | 提供者call上下文结构体。 | `crates/core/src/memory/external/provider.rs` | 0.1.0 |
| 349 | memory | `openjiuwen_core::memory::external::SystemPromptBlock` | `枚举` | system提示词block枚举。 | `crates/core/src/memory/external/provider.rs` | 0.1.0 |
| 350 | memory | `openjiuwen_core::memory::external::FlushReport` | `结构体` | flushreport结构体。 | `crates/core/src/memory/external/runtime.rs` | 0.1.0 |
| 351 | memory | `openjiuwen_core::memory::external::MemoryEndpoint` | `结构体` | 记忆endpoint结构体。 | `crates/core/src/memory/external/runtime.rs` | 0.1.0 |
| 352 | memory | `openjiuwen_core::memory::external::MemoryModelSource` | `trait` | host 档：按用途给一个模型。 | `crates/core/src/memory/external/runtime.rs` | 0.1.0 |
| 353 | memory | `openjiuwen_core::memory::external::MemoryPurpose` | `枚举` | 记忆purpose枚举。 | `crates/core/src/memory/external/runtime.rs` | 0.1.0 |
| 354 | memory | `openjiuwen_core::memory::external::MemoryRuntime` | `结构体` | 记忆runtime结构体。 | `crates/core/src/memory/external/runtime.rs` | 0.1.0 |
| 355 | memory | `openjiuwen_core::memory::external::SingleModelSource` | `结构体` | 所有用途共用同一个模型（最常见：agent 自己的 LLM）。 | `crates/core/src/memory/external/runtime.rs` | 0.1.0 |
| 356 | memory | `openjiuwen_core::memory::external::TurnInput` | `结构体` | turn输入结构体。 | `crates/core/src/memory/external/runtime.rs` | 0.1.0 |
| 357 | memory | `openjiuwen_core::memory::graph::default_strategy` | `函数` | defaultstrategy。 | `crates/core/src/memory/graph/config.rs` | 0.1.0 |
| 358 | memory | `openjiuwen_core::memory::graph::AddMemStrategy` | `结构体` | 添加memstrategy结构体。 | `crates/core/src/memory/graph/config.rs` | 0.1.0 |
| 359 | memory | `openjiuwen_core::memory::graph::BaseStrategy` | `结构体` | basestrategy结构体。 | `crates/core/src/memory/graph/config.rs` | 0.1.0 |
| 360 | memory | `openjiuwen_core::memory::graph::EpisodeRetrievalStrategy` | `结构体` | episoderetrievalstrategy结构体。 | `crates/core/src/memory/graph/config.rs` | 0.1.0 |
| 361 | memory | `openjiuwen_core::memory::graph::EpisodeType` | `枚举` | episode类型枚举。 | `crates/core/src/memory/graph/config.rs` | 0.1.0 |
| 362 | memory | `openjiuwen_core::memory::graph::RetrievalStrategy` | `结构体` | retrievalstrategy结构体。 | `crates/core/src/memory/graph/config.rs` | 0.1.0 |
| 363 | memory | `openjiuwen_core::memory::graph::SearchConfig` | `结构体` | 检索配置结构体。 | `crates/core/src/memory/graph/config.rs` | 0.1.0 |
| 364 | memory | `openjiuwen_core::memory::graph::LanguageStrings` | `结构体` | languagestrings结构体。 | `crates/core/src/memory/graph/extraction/base.rs` | 0.1.0 |
| 365 | memory | `openjiuwen_core::memory::graph::LanguageTable` | `结构体` | languagetable结构体。 | `crates/core/src/memory/graph/extraction/base.rs` | 0.1.0 |
| 366 | memory | `openjiuwen_core::memory::graph::EntityDef` | `结构体` | entitydef结构体。 | `crates/core/src/memory/graph/extraction/entity_type_definition.rs` | 0.1.0 |
| 367 | memory | `openjiuwen_core::memory::graph::RelationDef` | `结构体` | relationdef结构体。 | `crates/core/src/memory/graph/extraction/entity_type_definition.rs` | 0.1.0 |
| 368 | memory | `openjiuwen_core::memory::graph::EntityDeclaration` | `结构体` | entitydeclaration结构体。 | `crates/core/src/memory/graph/extraction/extraction_models.rs` | 0.1.0 |
| 369 | memory | `openjiuwen_core::memory::graph::ensure_list` | `函数` | ensurelist。 | `crates/core/src/memory/graph/extraction/parse_response.rs` | 0.1.0 |
| 370 | memory | `openjiuwen_core::memory::graph::parse_json` | `函数` | 解析json。 | `crates/core/src/memory/graph/extraction/parse_response.rs` | 0.1.0 |
| 371 | memory | `openjiuwen_core::memory::graph::ensure_valid_language` | `函数` | ensurevalidlanguage。 | `crates/core/src/memory/graph/extraction/prompts/entity_extraction_base.rs` | 0.1.0 |
| 372 | memory | `openjiuwen_core::memory::graph::format_existing_entities` | `函数` | formatexistingentities。 | `crates/core/src/memory/graph/extraction/prompts/entity_extraction_base.rs` | 0.1.0 |
| 373 | memory | `openjiuwen_core::memory::graph::format_existing_relations` | `函数` | formatexistingrelations。 | `crates/core/src/memory/graph/extraction/prompts/entity_extraction_base.rs` | 0.1.0 |
| 374 | memory | `openjiuwen_core::memory::graph::format_relation_definitions` | `函数` | formatrelationdefinitions。 | `crates/core/src/memory/graph/extraction/prompts/entity_extraction_base.rs` | 0.1.0 |
| 375 | memory | `openjiuwen_core::memory::graph::format_schema_info` | `函数` | formatschemainfo。 | `crates/core/src/memory/graph/extraction/prompts/entity_extraction_base.rs` | 0.1.0 |
| 376 | memory | `openjiuwen_core::memory::graph::format_source_description` | `函数` | formatsourcedescription。 | `crates/core/src/memory/graph/extraction/prompts/entity_extraction_base.rs` | 0.1.0 |
| 377 | memory | `openjiuwen_core::memory::graph::get_formatting_kwargs` | `函数` | 获取formattingkwargs。 | `crates/core/src/memory/graph/extraction/prompts/entity_extraction_base.rs` | 0.1.0 |
| 378 | memory | `openjiuwen_core::memory::graph::language_table` | `函数` | languagetable。 | `crates/core/src/memory/graph/extraction/prompts/entity_extraction_base.rs` | 0.1.0 |
| 379 | memory | `openjiuwen_core::memory::graph::PromptManager` | `结构体` | 提示词管理器结构体。 | `crates/core/src/memory/graph/extraction/prompts/manager.rs` | 0.1.0 |
| 380 | memory | `openjiuwen_core::memory::graph::GraphMemory` | `结构体` | 图记忆结构体。 | `crates/core/src/memory/graph/graph_memory/base.rs` | 0.1.0 |
| 381 | memory | `openjiuwen_core::memory::graph::GraphMemoryConfig` | `结构体` | 图记忆配置结构体。 | `crates/core/src/memory/graph/graph_memory/base.rs` | 0.1.0 |
| 382 | memory | `openjiuwen_core::memory::lite::coding_memory_tools::init_memory_manager_async` | `函数` | init记忆管理器async。 | `crates/core/src/memory/lite/coding_memory_tools.rs` | 0.1.0 |
| 383 | memory | `openjiuwen_core::memory::lite::memory_tools::init_memory_manager_async` | `函数` | init记忆管理器async。 | `crates/core/src/memory/lite/memory_tools.rs` | 0.1.0 |
| 384 | memory | `openjiuwen_core::memory::lite::CodingMemoryToolContext` | `结构体` | coding记忆工具上下文结构体。 | `crates/core/src/memory/lite/coding_memory_tool_context.rs` | 0.1.0 |
| 385 | memory | `openjiuwen_core::memory::lite::validate_coding_memory_path` | `函数` | 校验coding记忆path。 | `crates/core/src/memory/lite/coding_memory_tool_ops.rs` | 0.1.0 |
| 386 | memory | `openjiuwen_core::memory::lite::MAX_INDEX_LINES` | `常量` | max索引lines常量。 | `crates/core/src/memory/lite/coding_memory_tool_ops.rs` | 0.1.0 |
| 387 | memory | `openjiuwen_core::memory::lite::is_memory_enabled` | `函数` | 判断记忆enabled是否成立。 | `crates/core/src/memory/lite/config.rs` | 0.1.0 |
| 388 | memory | `openjiuwen_core::memory::lite::CacheSettings` | `结构体` | cachesettings结构体。 | `crates/core/src/memory/lite/config.rs` | 0.1.0 |
| 389 | memory | `openjiuwen_core::memory::lite::ChunkingSettings` | `结构体` | chunkingsettings结构体。 | `crates/core/src/memory/lite/config.rs` | 0.1.0 |
| 390 | memory | `openjiuwen_core::memory::lite::HybridSettings` | `结构体` | hybridsettings结构体。 | `crates/core/src/memory/lite/config.rs` | 0.1.0 |
| 391 | memory | `openjiuwen_core::memory::lite::MemorySettings` | `结构体` | 记忆settings结构体。 | `crates/core/src/memory/lite/config.rs` | 0.1.0 |
| 392 | memory | `openjiuwen_core::memory::lite::QuerySettings` | `结构体` | querysettings结构体。 | `crates/core/src/memory/lite/config.rs` | 0.1.0 |
| 393 | memory | `openjiuwen_core::memory::lite::StoreSettings` | `结构体` | 存储settings结构体。 | `crates/core/src/memory/lite/config.rs` | 0.1.0 |
| 394 | memory | `openjiuwen_core::memory::lite::StoreToggle` | `结构体` | 存储toggle结构体。 | `crates/core/src/memory/lite/config.rs` | 0.1.0 |
| 395 | memory | `openjiuwen_core::memory::lite::SyncSettings` | `结构体` | syncsettings结构体。 | `crates/core/src/memory/lite/config.rs` | 0.1.0 |
| 396 | memory | `openjiuwen_core::memory::lite::WriteMode` | `枚举` | write模式枚举。 | `crates/core/src/memory/lite/conflict_types.rs` | 0.1.0 |
| 397 | memory | `openjiuwen_core::memory::lite::WriteResult` | `结构体` | write结果结构体。 | `crates/core/src/memory/lite/conflict_types.rs` | 0.1.0 |
| 398 | memory | `openjiuwen_core::memory::lite::resolve_embedding_config_from_env` | `函数` | resolveembedding配置fromenv。 | `crates/core/src/memory/lite/embeddings.rs` | 0.1.0 |
| 399 | memory | `openjiuwen_core::memory::lite::EmbeddingProvider` | `trait` | embedding提供者trait。 | `crates/core/src/memory/lite/embeddings.rs` | 0.1.0 |
| 400 | memory | `openjiuwen_core::memory::lite::OpenAICompatibleEmbeddingProvider` | `结构体` | openaicompatibleembedding提供者结构体。 | `crates/core/src/memory/lite/embeddings.rs` | 0.1.0 |
| 401 | memory | `openjiuwen_core::memory::lite::enrich_frontmatter` | `函数` | enrichfrontmatter。 | `crates/core/src/memory/lite/frontmatter.rs` | 0.1.0 |
| 402 | memory | `openjiuwen_core::memory::lite::parse_frontmatter` | `函数` | 解析frontmatter。 | `crates/core/src/memory/lite/frontmatter.rs` | 0.1.0 |
| 403 | memory | `openjiuwen_core::memory::lite::rebuild_content_with_frontmatter` | `函数` | rebuildcontentwithfrontmatter。 | `crates/core/src/memory/lite/frontmatter.rs` | 0.1.0 |
| 404 | memory | `openjiuwen_core::memory::lite::validate_frontmatter` | `函数` | 校验frontmatter。 | `crates/core/src/memory/lite/frontmatter.rs` | 0.1.0 |
| 405 | memory | `openjiuwen_core::memory::lite::Frontmatter` | `类型别名` | frontmatter类型别名。 | `crates/core/src/memory/lite/frontmatter.rs` | 0.1.0 |
| 406 | memory | `openjiuwen_core::memory::lite::MemoryIndexManager` | `结构体` | 记忆索引管理器结构体。 | `crates/core/src/memory/lite/manager.rs` | 0.1.0 |
| 407 | memory | `openjiuwen_core::memory::lite::MemoryManagerCache` | `结构体` | 记忆管理器cache结构体。 | `crates/core/src/memory/lite/manager.rs` | 0.1.0 |
| 408 | memory | `openjiuwen_core::memory::lite::MemoryManagerParams` | `结构体` | 记忆管理器params结构体。 | `crates/core/src/memory/lite/manager.rs` | 0.1.0 |
| 409 | memory | `openjiuwen_core::memory::lite::SearchOptions` | `结构体` | 检索options结构体。 | `crates/core/src/memory/lite/manager.rs` | 0.1.0 |
| 410 | memory | `openjiuwen_core::memory::lite::SearchResult` | `结构体` | 检索结果结构体。 | `crates/core/src/memory/lite/manager.rs` | 0.1.0 |
| 411 | memory | `openjiuwen_core::memory::lite::MemoryToolContext` | `类型别名` | 记忆工具上下文类型别名。 | `crates/core/src/memory/lite/memory_tool_context.rs` | 0.1.0 |
| 412 | memory | `openjiuwen_core::memory::lite::LiteMemoryToolContextBase` | `结构体` | lite记忆工具上下文base结构体。 | `crates/core/src/memory/lite/memory_tool_context_base.rs` | 0.1.0 |
| 413 | memory | `openjiuwen_core::memory::lite::validate_memory_path` | `函数` | 校验记忆path。 | `crates/core/src/memory/lite/memory_tool_ops.rs` | 0.1.0 |
| 414 | memory | `openjiuwen_core::memory::lite::MemoryChunk` | `结构体` | 记忆chunk结构体。 | `crates/core/src/memory/lite/types.rs` | 0.1.0 |
| 415 | memory | `openjiuwen_core::memory::lite::WorkspaceView` | `trait` | workspaceviewtrait。 | `crates/core/src/memory/lite/workspace_view.rs` | 0.1.0 |
| 416 | memory | `openjiuwen_core::memory::long_term::AesStorageCodec` | `结构体` | aesstoragecodec结构体。 | `crates/core/src/memory/long_term/codec/aes_storage_codec.rs` | 0.1.0 |
| 417 | memory | `openjiuwen_core::memory::long_term::DistributedLock` | `结构体` | distributedlock结构体。 | `crates/core/src/memory/long_term/common/distributed_lock.rs` | 0.1.0 |
| 418 | memory | `openjiuwen_core::memory::long_term::MemoryEngineConfig` | `结构体` | 记忆engine配置结构体。 | `crates/core/src/memory/long_term/config.rs` | 0.1.0 |
| 419 | memory | `openjiuwen_core::memory::long_term::MemoryScopeConfig` | `结构体` | 记忆作用域配置结构体。 | `crates/core/src/memory/long_term/config.rs` | 0.1.0 |
| 420 | memory | `openjiuwen_core::memory::long_term::FragmentMemoryManager` | `结构体` | fragment记忆管理器结构体。 | `crates/core/src/memory/long_term/manage/index/fragment_memory_manager.rs` | 0.1.0 |
| 421 | memory | `openjiuwen_core::memory::long_term::SummaryManager` | `结构体` | summary管理器结构体。 | `crates/core/src/memory/long_term/manage/index/summary_manager.rs` | 0.1.0 |
| 422 | memory | `openjiuwen_core::memory::long_term::VariableManager` | `结构体` | variable管理器结构体。 | `crates/core/src/memory/long_term/manage/index/variable_manager.rs` | 0.1.0 |
| 423 | memory | `openjiuwen_core::memory::long_term::WriteManager` | `结构体` | write管理器结构体。 | `crates/core/src/memory/long_term/manage/index/write_manager.rs` | 0.1.0 |
| 424 | memory | `openjiuwen_core::memory::long_term::DataIdManager` | `结构体` | dataid管理器结构体。 | `crates/core/src/memory/long_term/manage/mem_model/data_id_manager.rs` | 0.1.0 |
| 425 | memory | `openjiuwen_core::memory::long_term::create_tables` | `函数` | 创建tables。 | `crates/core/src/memory/long_term/manage/mem_model/db_model.rs` | 0.1.0 |
| 426 | memory | `openjiuwen_core::memory::long_term::BaseMemoryUnit` | `枚举` | base记忆unit枚举。 | `crates/core/src/memory/long_term/manage/mem_model/memory_unit.rs` | 0.1.0 |
| 427 | memory | `openjiuwen_core::memory::long_term::FragmentMemoryUnit` | `结构体` | fragment记忆unit结构体。 | `crates/core/src/memory/long_term/manage/mem_model/memory_unit.rs` | 0.1.0 |
| 428 | memory | `openjiuwen_core::memory::long_term::SummaryUnit` | `结构体` | summaryunit结构体。 | `crates/core/src/memory/long_term/manage/mem_model/memory_unit.rs` | 0.1.0 |
| 429 | memory | `openjiuwen_core::memory::long_term::VariableUnit` | `结构体` | variableunit结构体。 | `crates/core/src/memory/long_term/manage/mem_model/memory_unit.rs` | 0.1.0 |
| 430 | memory | `openjiuwen_core::memory::long_term::MessageManager` | `结构体` | 消息管理器结构体。 | `crates/core/src/memory/long_term/manage/mem_model/message_manager.rs` | 0.1.0 |
| 431 | memory | `openjiuwen_core::memory::long_term::KvScopeUserMappingManager` | `结构体` | kv作用域用户mapping管理器结构体。 | `crates/core/src/memory/long_term/manage/mem_model/scope_user_mapping_manager.rs` | 0.1.0 |
| 432 | memory | `openjiuwen_core::memory::long_term::ScopeUserMappingManager` | `结构体` | 作用域用户mapping管理器结构体。 | `crates/core/src/memory/long_term/manage/mem_model/scope_user_mapping_manager.rs` | 0.1.0 |
| 433 | memory | `openjiuwen_core::memory::long_term::SqlDbStore` | `结构体` | sqldb存储结构体。 | `crates/core/src/memory/long_term/manage/mem_model/sql_db_store.rs` | 0.1.0 |
| 434 | memory | `openjiuwen_core::memory::long_term::SqlMessageStore` | `结构体` | sql消息存储结构体。 | `crates/core/src/memory/long_term/manage/mem_model/sql_message_store.rs` | 0.1.0 |
| 435 | memory | `openjiuwen_core::memory::long_term::SearchManager` | `结构体` | 检索管理器结构体。 | `crates/core/src/memory/long_term/manage/search/search_manager.rs` | 0.1.0 |
| 436 | memory | `openjiuwen_core::memory::long_term::SearchParams` | `结构体` | 检索params结构体。 | `crates/core/src/memory/long_term/manage/search/search_manager.rs` | 0.1.0 |
| 437 | memory | `openjiuwen_core::memory::long_term::Generator` | `结构体` | generator结构体。 | `crates/core/src/memory/long_term/process/extract/generation.rs` | 0.1.0 |
| 438 | memory | `openjiuwen_core::memory::long_term::PromptApplier` | `结构体` | 提示词applier结构体。 | `crates/core/src/memory/long_term/prompts/prompt_applier.rs` | 0.1.0 |
| 439 | memory | `openjiuwen_core::memory::long_term::MemoryEvent` | `枚举` | 记忆事件枚举。 | `crates/core/src/memory/memory_events.rs` | 0.1.0 |
| 440 | memory | `openjiuwen_core::memory::long_term::MemoryEventPayload` | `类型别名` | 记忆事件payload类型别名。 | `crates/core/src/memory/memory_events.rs` | 0.1.0 |
| 441 | memory | `openjiuwen_core::memory::long_term::MemoryEventSink` | `trait` | 记忆事件sinktrait。 | `crates/core/src/memory/memory_events.rs` | 0.1.0 |
| 442 | memory | `openjiuwen_core::memory::long_term::fastpath::FusionTables` | `结构体` | fusiontables结构体。 | `crates/core/src/memory/long_term/fastpath/dictionary.rs` | 0.1.0 |
| 443 | memory | `openjiuwen_core::memory::long_term::fastpath::KvDictionary` | `结构体` | kvdictionary结构体。 | `crates/core/src/memory/long_term/fastpath/dictionary.rs` | 0.1.0 |
| 444 | memory | `openjiuwen_core::memory::long_term::fastpath::KvEntry` | `结构体` | kventry结构体。 | `crates/core/src/memory/long_term/fastpath/dictionary.rs` | 0.1.0 |
| 445 | memory | `openjiuwen_core::memory::long_term::fastpath::fuse` | `函数` | 对命令型 query 执行召回融合改写；非命令、无召回或全部被防线拦截时 原样返回。 | `crates/core/src/memory/long_term/fastpath/query_fuser.rs` | 0.1.0 |
| 446 | memory | `openjiuwen_core::memory::long_term::fastpath::KvRuleExtractor` | `结构体` | K-V 规则快链路抽取器。 | `crates/core/src/memory/long_term/fastpath/rule_extractor.rs` | 0.1.0 |
| 447 | memory | `openjiuwen_core::memory::long_term::fastpath::MemoryWriteFastPath` | `trait` | 写入侧快链路插件契约。 | `crates/core/src/memory/long_term/fastpath/mod.rs` | 0.1.0 |
| 448 | memory | `openjiuwen_core::memory::long_term::fastpath::FastPathConfig` | `结构体` | fastpath配置结构体。 | `crates/core/src/memory/long_term/fastpath/mod.rs` | 0.1.0 |
| 449 | memory | `openjiuwen_core::memory::long_term::fastpath::KvRuleFastPath` | `结构体` | 词典驱动的 K-V 规则快链路（内置默认实现）。 | `crates/core/src/memory/long_term/fastpath/mod.rs` | 0.1.0 |
| 450 | memory | `openjiuwen_core::memory::long_term::host_storage::HOST_STORAGE_CONTRACT_VERSION` | `常量` | 契约版本。 | `crates/core/src/memory/long_term/host_storage.rs` | 0.1.0 |
| 451 | memory | `openjiuwen_core::memory::long_term::host_storage::HostStorageInitRequest` | `结构体` | hoststorageinit请求结构体。 | `crates/core/src/memory/long_term/host_storage.rs` | 0.1.0 |
| 452 | memory | `openjiuwen_core::memory::long_term::host_storage::HostKvUpsert` | `结构体` | hostkvupsert结构体。 | `crates/core/src/memory/long_term/host_storage.rs` | 0.1.0 |
| 453 | memory | `openjiuwen_core::memory::long_term::host_storage::HostMessageRecord` | `结构体` | host消息record结构体。 | `crates/core/src/memory/long_term/host_storage.rs` | 0.1.0 |
| 454 | memory | `openjiuwen_core::memory::long_term::host_storage::HostMessageUpdate` | `结构体` | host消息更新结构体。 | `crates/core/src/memory/long_term/host_storage.rs` | 0.1.0 |
| 455 | memory | `openjiuwen_core::memory::long_term::host_storage::HostMessageDeleteFilter` | `结构体` | host消息删除filter结构体。 | `crates/core/src/memory/long_term/host_storage.rs` | 0.1.0 |
| 456 | memory | `openjiuwen_core::memory::long_term::host_storage::HostStorageWriteBatch` | `结构体` | hoststoragewritebatch结构体。 | `crates/core/src/memory/long_term/host_storage.rs` | 0.1.0 |
| 457 | memory | `openjiuwen_core::memory::long_term::host_storage::HostMemoryStorage` | `trait` | 宿主存储语义契约。 | `crates/core/src/memory/long_term/host_storage.rs` | 0.1.0 |
| 458 | memory | `openjiuwen_core::memory::long_term::parse_memtype_from_idx_name` | `函数` | 解析memtypefromidxname。 | `crates/core/src/memory/long_term/common/memory_naming.rs` | 0.1.0 |
| 459 | memory | `openjiuwen_core::memory::long_term::AgentMemoryConfig` | `结构体` | 智能体记忆配置结构体。 | `crates/core/src/memory/long_term_memory_contract.rs` | 0.1.0 |
| 460 | memory | `openjiuwen_core::memory::long_term::fuse_query` | `模块` | fusequery模块。 | `crates/core/src/memory/long_term/mod.rs` | 0.1.0 |
| 461 | memory | `openjiuwen_core::memory::long_term::FastPathConfig` | `结构体` | fastpath配置结构体。 | `crates/core/src/memory/long_term/fastpath/mod.rs` | 0.1.0 |
| 462 | memory | `openjiuwen_core::memory::long_term::KvDictionary` | `结构体` | kvdictionary结构体。 | `crates/core/src/memory/long_term/fastpath/dictionary.rs` | 0.1.0 |
| 463 | memory | `openjiuwen_core::memory::long_term::KvEntry` | `结构体` | kventry结构体。 | `crates/core/src/memory/long_term/fastpath/dictionary.rs` | 0.1.0 |
| 464 | memory | `openjiuwen_core::memory::long_term::MemoryWriteFastPath` | `trait` | 写入侧快链路插件契约。 | `crates/core/src/memory/long_term/fastpath/mod.rs` | 0.1.0 |
| 465 | memory | `openjiuwen_core::memory::long_term::MemoryType` | `枚举` | 记忆类型枚举。 | `crates/core/src/memory/long_term_memory_contract.rs` | 0.1.0 |
| 466 | memory | `openjiuwen_core::memory::long_term::OperationType` | `枚举` | operation类型枚举。 | `crates/core/src/memory/long_term/manage/mem_model/memory_unit.rs` | 0.1.0 |
| 467 | memory | `openjiuwen_core::memory::long_term::SupportMemoryType` | `枚举` | support记忆类型枚举。 | `crates/core/src/memory/long_term/manage/mem_model/memory_unit.rs` | 0.1.0 |
| 468 | memory | `openjiuwen_core::memory::long_term::MemUpdateChecker` | `结构体` | mem更新checker结构体。 | `crates/core/src/memory/long_term/manage/update/mem_update_checker.rs` | 0.1.0 |
| 469 | memory | `openjiuwen_core::memory::long_term::MemoryStatus` | `枚举` | 记忆status枚举。 | `crates/core/src/memory/long_term/manage/update/mem_update_checker.rs` | 0.1.0 |
| 470 | memory | `openjiuwen_core::memory::long_term::ExtractMemoryParams` | `结构体` | extract记忆params结构体。 | `crates/core/src/memory/long_term/process/extract/extract_params.rs` | 0.1.0 |
| 471 | memory | `openjiuwen_core::memory::long_term::MemoryOperationParams` | `结构体` | 记忆operationparams结构体。 | `crates/core/src/memory/long_term/process/extract/extract_params.rs` | 0.1.0 |
| 472 | memory | `openjiuwen_core::memory::long_term::LongTermMemoryExtractor` | `结构体` | longterm记忆extractor结构体。 | `crates/core/src/memory/long_term/process/extract/long_term_memory_extractor.rs` | 0.1.0 |
| 473 | memory | `openjiuwen_core::memory::long_term::MemoryAnalyzer` | `结构体` | 记忆analyzer结构体。 | `crates/core/src/memory/long_term/process/extract/memory_analyzer.rs` | 0.1.0 |
| 474 | memory | `openjiuwen_core::memory::long_term::VariableResult` | `结构体` | variable结果结构体。 | `crates/core/src/memory/long_term/process/extract/memory_analyzer.rs` | 0.1.0 |
| 475 | memory | `openjiuwen_core::memory::long_term::SCOPE_CONFIG_KEY` | `常量` | 作用域配置key常量。 | `crates/core/src/memory/long_term/mod.rs` | 0.1.0 |
| 476 | memory | `openjiuwen_core::memory::long_term::ScopeEmbeddingFactory` | `类型别名` | 作用域embedding工厂类型别名。 | `crates/core/src/memory/long_term/mod.rs` | 0.1.0 |
| 477 | memory | `openjiuwen_core::memory::long_term::AddMemResult` | `结构体` | 添加mem结果结构体。 | `crates/core/src/memory/long_term/mod.rs` | 0.1.0 |
| 478 | memory | `openjiuwen_core::memory::long_term::UserMemPageRequest` | `结构体` | 用户mempage请求结构体。 | `crates/core/src/memory/long_term/mod.rs` | 0.1.0 |
| 479 | memory | `openjiuwen_core::memory::long_term::LongTermMemory` | `结构体` | longterm记忆结构体。 | `crates/core/src/memory/long_term/mod.rs` | 0.1.0 |
| 480 | memory | `openjiuwen_core::memory::long_term::LongTermMemoryBuilder` | `结构体` | longterm记忆构建器结构体。 | `crates/core/src/memory/long_term/mod.rs` | 0.1.0 |
| 481 | memory | `openjiuwen_core::memory::long_term::kv_store` | `函数` | /// 设置引擎使用的键值存储。 | `crates/core/src/memory/long_term/mod.rs` | 0.1.0 |
| 482 | memory | `openjiuwen_core::memory::long_term::builder` | `函数` | /// 创建与后端无关的 builder，用于构造可直接使用的记忆引擎。 | `crates/core/src/memory/long_term/mod.rs` | 0.1.0 |
| 483 | memory | `openjiuwen_core::memory::long_term_memory_contract::LONG_TERM_MEMORY_DEFAULT_VALUE` | `常量` | longterm记忆defaultvalue常量。 | `crates/core/src/memory/long_term_memory_contract.rs` | 0.1.0 |
| 484 | memory | `openjiuwen_core::memory::long_term_memory_contract::MemoryType` | `枚举` | 记忆类型枚举。 | `crates/core/src/memory/long_term_memory_contract.rs` | 0.1.0 |
| 485 | memory | `openjiuwen_core::memory::long_term_memory_contract::fn` | `常量` | fn常量。 | `crates/core/src/memory/long_term_memory_contract.rs` | 0.1.0 |
| 486 | memory | `openjiuwen_core::memory::long_term_memory_contract::MemorySearchRequest` | `结构体` | 记忆检索请求结构体。 | `crates/core/src/memory/long_term_memory_contract.rs` | 0.1.0 |
| 487 | memory | `openjiuwen_core::memory::memory_events::MemoryEventPayload` | `类型别名` | 记忆事件payload类型别名。 | `crates/core/src/memory/memory_events.rs` | 0.1.0 |
| 488 | memory | `openjiuwen_core::memory::memory_events::events::MEMORY_ADDED` | `常量` | 记忆added常量。 | `crates/core/src/memory/memory_events.rs` | 0.1.0 |
| 489 | memory | `openjiuwen_core::memory::memory_events::events::MEMORY_SEARCH_STARTED` | `常量` | 记忆检索started常量。 | `crates/core/src/memory/memory_events.rs` | 0.1.0 |
| 490 | memory | `openjiuwen_core::memory::memory_events::events::MEMORY_SEARCH_FINISHED` | `常量` | 记忆检索finished常量。 | `crates/core/src/memory/memory_events.rs` | 0.1.0 |
| 491 | memory | `openjiuwen_core::memory::memory_events::events::MEMORY_UPDATED` | `常量` | 记忆updated常量。 | `crates/core/src/memory/memory_events.rs` | 0.1.0 |
| 492 | memory | `openjiuwen_core::memory::memory_events::events::MEMORY_DELETED` | `常量` | 记忆deleted常量。 | `crates/core/src/memory/memory_events.rs` | 0.1.0 |
| 493 | memory | `openjiuwen_core::memory::memory_events::MemoryEvent` | `枚举` | 记忆事件枚举。 | `crates/core/src/memory/memory_events.rs` | 0.1.0 |
| 494 | models | `openjiuwen_core::models::model_call_id_context::EXTRA_KEY` | `常量` | extrakey常量。 | `crates/core/src/models/model_call_id_context.rs` | 0.1.0 |
| 495 | models | `openjiuwen_core::models::model_call_id_context::set` | `函数` | 设置。 | `crates/core/src/models/model_call_id_context.rs` | 0.1.0 |
| 496 | models | `openjiuwen_core::models::model_call_id_context::get` | `函数` | 获取。 | `crates/core/src/models/model_call_id_context.rs` | 0.1.0 |
| 497 | models | `openjiuwen_core::models::model_call_id_context::clear` | `函数` | clear。 | `crates/core/src/models/model_call_id_context.rs` | 0.1.0 |
| 498 | models | `openjiuwen_core::models::model_call_id_context::new_id` | `函数` | 新建id。 | `crates/core/src/models/model_call_id_context.rs` | 0.1.0 |
| 499 | models | `openjiuwen_core::models::model_call_id_context::bind` | `函数` | bind。 | `crates/core/src/models/model_call_id_context.rs` | 0.1.0 |
| 500 | models | `openjiuwen_core::models::model_call_id_context::ensure_bound` | `函数` | ensurebound。 | `crates/core/src/models/model_call_id_context.rs` | 0.1.0 |
| 501 | models | `openjiuwen_core::models::AssistantMessageChunk` | `结构体` | assistant消息chunk结构体。 | `crates/core/src/models/chunk.rs` | 0.1.0 |
| 502 | models | `openjiuwen_core::models::AssistantMessage` | `结构体` | assistant消息结构体。 | `crates/core/src/models/message.rs` | 0.1.0 |
| 503 | models | `openjiuwen_core::models::BaseMessage` | `结构体` | base消息结构体。 | `crates/core/src/models/message.rs` | 0.1.0 |
| 504 | models | `openjiuwen_core::models::ToolMessage` | `结构体` | 工具消息结构体。 | `crates/core/src/models/message.rs` | 0.1.0 |
| 505 | models | `openjiuwen_core::models::UserMessage` | `结构体` | 用户消息结构体。 | `crates/core/src/models/message.rs` | 0.1.0 |
| 506 | models | `openjiuwen_core::models::ToolCall` | `结构体` | 工具call结构体。 | `crates/core/src/models/tool_call.rs` | 0.1.0 |
| 507 | models | `openjiuwen_core::models::BaseModelInfo` | `结构体` | base模型info结构体。 | `crates/core/src/models/base_model_info.rs` | 0.1.0 |
| 508 | models | `openjiuwen_core::models::Model` | `结构体` | 模型结构体。 | `crates/core/src/models/model.rs` | 0.1.0 |
| 509 | models | `openjiuwen_core::models::ModelConfig` | `结构体` | 模型配置结构体。 | `crates/core/src/models/model_config.rs` | 0.1.0 |
| 510 | models | `openjiuwen_core::models::ModelClientConfig` | `结构体` | 模型客户端配置结构体。 | `crates/core/src/models/model_request_config.rs` | 0.1.0 |
| 511 | models | `openjiuwen_core::models::ModelRequestConfig` | `结构体` | 模型请求配置结构体。 | `crates/core/src/models/model_request_config.rs` | 0.1.0 |
| 512 | models | `openjiuwen_core::models::ProviderType` | `枚举` | 提供者类型枚举。 | `crates/core/src/models/model_request_config.rs` | 0.1.0 |
| 513 | models | `openjiuwen_core::models::get_factory` | `函数` | 获取工厂。 | `crates/core/src/models/model_clients/client.rs` | 0.1.0 |
| 514 | models | `openjiuwen_core::models::register_factory` | `函数` | 注册工厂。 | `crates/core/src/models/model.rs` | 0.1.0 |
| 515 | models | `openjiuwen_core::models::BaseModelClient` | `trait` | base模型客户端trait。 | `crates/core/src/models/model_clients/client.rs` | 0.1.0 |
| 516 | models | `openjiuwen_core::models::ModelClientFactory` | `trait` | 模型客户端工厂trait。 | `crates/core/src/models/model_clients/client.rs` | 0.1.0 |
| 517 | models | `openjiuwen_core::models::OpenAIModelClient` | `结构体` | openai模型客户端结构体。 | `crates/core/src/models/model_clients/openai_client.rs` | 0.1.0 |
| 518 | models | `openjiuwen_core::models::clear_custom_models` | `函数` | clearcustommodels。 | `crates/core/src/models/model_clients/function_client.rs` | 0.1.0 |
| 519 | models | `openjiuwen_core::models::register_custom_model` | `函数` | 注册custom模型。 | `crates/core/src/models/model_clients/function_client.rs` | 0.1.0 |
| 520 | models | `openjiuwen_core::models::unregister_custom_model` | `函数` | unregistercustom模型。 | `crates/core/src/models/model_clients/function_client.rs` | 0.1.0 |
| 521 | models | `openjiuwen_core::models::CancelOutcome` | `枚举` | canceloutcome枚举。 | `crates/core/src/models/model_clients/function_client.rs` | 0.1.0 |
| 522 | models | `openjiuwen_core::models::CustomModelEvent` | `枚举` | custom模型事件枚举。 | `crates/core/src/models/model_clients/function_client.rs` | 0.1.0 |
| 523 | models | `openjiuwen_core::models::CustomModelEventSink` | `类型别名` | custom模型事件sink类型别名。 | `crates/core/src/models/model_clients/function_client.rs` | 0.1.0 |
| 524 | models | `openjiuwen_core::models::CustomModelHandler` | `trait` | custom模型处理器trait。 | `crates/core/src/models/model_clients/function_client.rs` | 0.1.0 |
| 525 | models | `openjiuwen_core::models::CustomModelRequest` | `结构体` | custom模型请求结构体。 | `crates/core/src/models/model_clients/function_client.rs` | 0.1.0 |
| 526 | models | `openjiuwen_core::models::log_before_request_ready` | `函数` | logbefore请求ready。 | `crates/core/src/models/model_clients/model_call_id_aware_inference_affinity_model_client.rs` | 0.1.0 |
| 527 | models | `openjiuwen_core::models::JsonOutputParser` | `结构体` | json输出parser结构体。 | `crates/core/src/models/json_output_parser.rs` | 0.1.0 |
| 528 | models | `openjiuwen_core::models::BaseOutputParser` | `trait` | base输出parsertrait。 | `crates/core/src/models/output_parser.rs` | 0.1.0 |
| 529 | models | `openjiuwen_core::models::merge_maps` | `函数` | 合并maps。 | `crates/core/src/models/merge_utils.rs` | 0.1.0 |
| 530 | models | `openjiuwen_core::models::merge_parser_content` | `函数` | 合并parsercontent。 | `crates/core/src/models/merge_utils.rs` | 0.1.0 |
| 531 | models | `openjiuwen_core::models::PromptTemplate` | `结构体` | 提示词template结构体。 | `crates/core/src/models/prompt.rs` | 0.1.0 |
| 532 | multi_agent | `openjiuwen_core::multi_agent::execution::events::TeamExecutionEventType` | `枚举` | 团队execution事件类型枚举。 | `crates/core/src/multi_agent/execution/events.rs` | 0.1.0 |
| 533 | multi_agent | `openjiuwen_core::multi_agent::execution::observer::TeamExecutionObserver` | `trait` | 团队executionobservertrait。 | `crates/core/src/multi_agent/execution/observer.rs` | 0.1.0 |
| 534 | multi_agent | `openjiuwen_core::multi_agent::execution::service::MAX_TEAM_TASKS` | `常量` | max团队tasks常量。 | `crates/core/src/multi_agent/execution/service.rs` | 0.1.0 |
| 535 | multi_agent | `openjiuwen_core::multi_agent::execution::service::TeamRunner` | `trait` | 团队运行器trait。 | `crates/core/src/multi_agent/execution/service.rs` | 0.1.0 |
| 536 | multi_agent | `openjiuwen_core::multi_agent::execution::service::TeamExecutionService` | `结构体` | 团队executionservice结构体。 | `crates/core/src/multi_agent/execution/service.rs` | 0.1.0 |
| 537 | multi_agent | `openjiuwen_core::multi_agent::execution::service::new` | `函数` | 构造一个新实例。 | `crates/core/src/multi_agent/execution/service.rs` | 0.1.0 |
| 538 | multi_agent | `openjiuwen_core::multi_agent::execution::service::GlobalTeamExecutionObserver` | `结构体` | global团队executionobserver结构体。 | `crates/core/src/multi_agent/execution/service.rs` | 0.1.0 |
| 539 | multi_agent | `openjiuwen_core::multi_agent::execution::service::install_global_observer` | `函数` | installglobalobserver。 | `crates/core/src/multi_agent/execution/service.rs` | 0.1.0 |
| 540 | multi_agent | `openjiuwen_core::multi_agent::execution::task::TeamExecutionStatus` | `枚举` | 团队executionstatus枚举。 | `crates/core/src/multi_agent/execution/task.rs` | 0.1.0 |
| 541 | multi_agent | `openjiuwen_core::multi_agent::execution::task::is_terminal` | `函数` | 判断终态是否成立。 | `crates/core/src/multi_agent/execution/task.rs` | 0.1.0 |
| 542 | multi_agent | `openjiuwen_core::multi_agent::execution::task::TeamExecutionErrorCode` | `枚举` | 团队execution错误code枚举。 | `crates/core/src/multi_agent/execution/task.rs` | 0.1.0 |
| 543 | multi_agent | `openjiuwen_core::multi_agent::execution::task::as_str` | `函数` | asstr。 | `crates/core/src/multi_agent/execution/task.rs` | 0.1.0 |
| 544 | multi_agent | `openjiuwen_core::multi_agent::execution::task::LatePolicy` | `枚举` | latepolicy枚举。 | `crates/core/src/multi_agent/execution/task.rs` | 0.1.0 |
| 545 | multi_agent | `openjiuwen_core::multi_agent::execution::task::TeamStartRequest` | `结构体` | 团队start请求结构体。 | `crates/core/src/multi_agent/execution/task.rs` | 0.1.0 |
| 546 | multi_agent | `openjiuwen_core::multi_agent::execution::task::new` | `函数` | 构造一个新实例。 | `crates/core/src/multi_agent/execution/task.rs` | 0.1.0 |
| 547 | multi_agent | `openjiuwen_core::multi_agent::execution::task::TeamExecutionHandle` | `结构体` | 团队executionhandle结构体。 | `crates/core/src/multi_agent/execution/task.rs` | 0.1.0 |
| 548 | multi_agent | `openjiuwen_core::multi_agent::execution::task::TeamExecutionSnapshot` | `结构体` | 团队executionsnapshot结构体。 | `crates/core/src/multi_agent/execution/task.rs` | 0.1.0 |
| 549 | multi_agent | `openjiuwen_core::multi_agent::execution::TeamEventSink` | `trait` | 团队事件sinktrait。 | `crates/core/src/multi_agent/execution/events.rs` | 0.1.0 |
| 550 | multi_agent | `openjiuwen_core::multi_agent::execution::TeamExecutionEvent` | `结构体` | 团队execution事件结构体。 | `crates/core/src/multi_agent/execution/events.rs` | 0.1.0 |
| 551 | multi_agent | `openjiuwen_core::multi_agent::execution::TeamExecutionEventType` | `枚举` | 团队execution事件类型枚举。 | `crates/core/src/multi_agent/execution/events.rs` | 0.1.0 |
| 552 | multi_agent | `openjiuwen_core::multi_agent::execution::set_team_execution_observer` | `函数` | 设置团队executionobserver。 | `crates/core/src/multi_agent/execution/observer.rs` | 0.1.0 |
| 553 | multi_agent | `openjiuwen_core::multi_agent::execution::team_execution_observer` | `函数` | 团队executionobserver。 | `crates/core/src/multi_agent/execution/observer.rs` | 0.1.0 |
| 554 | multi_agent | `openjiuwen_core::multi_agent::execution::TeamExecutionObserver` | `trait` | 团队executionobservertrait。 | `crates/core/src/multi_agent/execution/observer.rs` | 0.1.0 |
| 555 | multi_agent | `openjiuwen_core::multi_agent::execution::install_global_observer` | `函数` | installglobalobserver。 | `crates/core/src/multi_agent/execution/service.rs` | 0.1.0 |
| 556 | multi_agent | `openjiuwen_core::multi_agent::execution::GlobalTeamExecutionObserver` | `结构体` | global团队executionobserver结构体。 | `crates/core/src/multi_agent/execution/service.rs` | 0.1.0 |
| 557 | multi_agent | `openjiuwen_core::multi_agent::execution::TeamExecutionService` | `结构体` | 团队executionservice结构体。 | `crates/core/src/multi_agent/execution/service.rs` | 0.1.0 |
| 558 | multi_agent | `openjiuwen_core::multi_agent::execution::TeamRunner` | `trait` | 团队运行器trait。 | `crates/core/src/multi_agent/execution/service.rs` | 0.1.0 |
| 559 | multi_agent | `openjiuwen_core::multi_agent::execution::MAX_TEAM_TASKS` | `常量` | max团队tasks常量。 | `crates/core/src/multi_agent/execution/service.rs` | 0.1.0 |
| 560 | multi_agent | `openjiuwen_core::multi_agent::execution::LatePolicy` | `枚举` | latepolicy枚举。 | `crates/core/src/multi_agent/execution/task.rs` | 0.1.0 |
| 561 | multi_agent | `openjiuwen_core::multi_agent::execution::TeamCancelReason` | `枚举` | 团队cancelreason枚举。 | `crates/core/src/multi_agent/execution/task.rs` | 0.1.0 |
| 562 | multi_agent | `openjiuwen_core::multi_agent::execution::TeamExecutionErrorCode` | `枚举` | 团队execution错误code枚举。 | `crates/core/src/multi_agent/execution/task.rs` | 0.1.0 |
| 563 | multi_agent | `openjiuwen_core::multi_agent::execution::TeamExecutionHandle` | `结构体` | 团队executionhandle结构体。 | `crates/core/src/multi_agent/execution/task.rs` | 0.1.0 |
| 564 | multi_agent | `openjiuwen_core::multi_agent::execution::TeamExecutionSnapshot` | `结构体` | 团队executionsnapshot结构体。 | `crates/core/src/multi_agent/execution/task.rs` | 0.1.0 |
| 565 | multi_agent | `openjiuwen_core::multi_agent::execution::TeamExecutionStatus` | `枚举` | 团队executionstatus枚举。 | `crates/core/src/multi_agent/execution/task.rs` | 0.1.0 |
| 566 | multi_agent | `openjiuwen_core::multi_agent::execution::TeamStartRequest` | `结构体` | 团队start请求结构体。 | `crates/core/src/multi_agent/execution/task.rs` | 0.1.0 |
| 567 | multi_agent | `openjiuwen_core::multi_agent::team_runtime::CommunicableAgent` | `结构体` | communicable智能体结构体。 | `crates/core/src/multi_agent/team_runtime/communicable_agent.rs` | 0.1.0 |
| 568 | multi_agent | `openjiuwen_core::multi_agent::team_runtime::MessageEnvelope` | `结构体` | 消息envelope结构体。 | `crates/core/src/multi_agent/team_runtime/envelope.rs` | 0.1.0 |
| 569 | multi_agent | `openjiuwen_core::multi_agent::team_runtime::MessageBus` | `结构体` | 消息bus结构体。 | `crates/core/src/multi_agent/team_runtime/message_bus.rs` | 0.1.0 |
| 570 | multi_agent | `openjiuwen_core::multi_agent::team_runtime::MessageBusConfig` | `结构体` | 消息bus配置结构体。 | `crates/core/src/multi_agent/team_runtime/message_bus.rs` | 0.1.0 |
| 571 | multi_agent | `openjiuwen_core::multi_agent::team_runtime::MessageRouter` | `结构体` | 消息router结构体。 | `crates/core/src/multi_agent/team_runtime/message_router.rs` | 0.1.0 |
| 572 | multi_agent | `openjiuwen_core::multi_agent::team_runtime::SubscriptionManager` | `结构体` | subscription管理器结构体。 | `crates/core/src/multi_agent/team_runtime/subscription_manager.rs` | 0.1.0 |
| 573 | multi_agent | `openjiuwen_core::multi_agent::team_runtime::RuntimeConfig` | `结构体` | runtime配置结构体。 | `crates/core/src/multi_agent/team_runtime/team_runtime.rs` | 0.1.0 |
| 574 | multi_agent | `openjiuwen_core::multi_agent::team_runtime::TeamRuntime` | `结构体` | 自洽的多 agent 通信运行时（Python TeamRuntime）。 | `crates/core/src/multi_agent/team_runtime/team_runtime.rs` | 0.1.0 |
| 575 | multi_agent | `openjiuwen_core::multi_agent::teams::hierarchical_msgbus::hierarchical_config` | `模块` | 公开子模块。 | `crates/core/src/multi_agent/teams/hierarchical_msgbus/mod.rs` | 0.1.0 |
| 576 | multi_agent | `openjiuwen_core::multi_agent::teams::hierarchical_msgbus::hierarchical_team` | `模块` | 公开子模块。 | `crates/core/src/multi_agent/teams/hierarchical_msgbus/mod.rs` | 0.1.0 |
| 577 | multi_agent | `openjiuwen_core::multi_agent::teams::hierarchical_msgbus::p2p_ability_manager` | `模块` | 公开子模块。 | `crates/core/src/multi_agent/teams/hierarchical_msgbus/mod.rs` | 0.1.0 |
| 578 | multi_agent | `openjiuwen_core::multi_agent::teams::hierarchical_msgbus::supervisor_agent` | `模块` | 公开子模块。 | `crates/core/src/multi_agent/teams/hierarchical_msgbus/mod.rs` | 0.1.0 |
| 579 | multi_agent | `openjiuwen_core::multi_agent::teams::hierarchical_msgbus::AgentRuntime` | `枚举` | 智能体runtime枚举。 | `crates/core/src/multi_agent/teams/hierarchical_msgbus/hierarchical_config.rs` | 0.1.0 |
| 580 | multi_agent | `openjiuwen_core::multi_agent::teams::hierarchical_msgbus::HierarchicalTeamConfig` | `结构体` | hierarchical团队配置结构体。 | `crates/core/src/multi_agent/teams/hierarchical_msgbus/hierarchical_config.rs` | 0.1.0 |
| 581 | multi_agent | `openjiuwen_core::multi_agent::teams::hierarchical_msgbus::HierarchicalTeam` | `结构体` | 消息总线式分层团队（Python HierarchicalTeam）。 | `crates/core/src/multi_agent/teams/hierarchical_msgbus/hierarchical_team.rs` | 0.1.0 |
| 582 | multi_agent | `openjiuwen_core::multi_agent::teams::hierarchical_msgbus::P2PAbilityManager` | `结构体` | 监督者的能力管理器（Python P2PAbilityManager）。 | `crates/core/src/multi_agent/teams/hierarchical_msgbus/p2p_ability_manager.rs` | 0.1.0 |
| 583 | multi_agent | `openjiuwen_core::multi_agent::teams::hierarchical_msgbus::SupervisorAgent` | `结构体` | 默认 LLM 驱动的监督者（Python SupervisorAgent）。 | `crates/core/src/multi_agent/teams/hierarchical_msgbus/supervisor_agent.rs` | 0.1.0 |
| 584 | multi_agent | `openjiuwen_core::multi_agent::teams::hierarchical_msgbus::HierarchicalMsgbusTeam` | `类型别名` | Python 门面别名（teams/__init__.py 的 HierarchicalTeam as HierarchicalMsgbusTeam）：Rust 里是本体 [HierarchicalTeam] 的同名类型别名。 | `crates/core/src/multi_agent/teams/hierarchical_msgbus/mod.rs` | 0.1.0 |
| 585 | multi_agent | `openjiuwen_core::multi_agent::teams::hierarchical_tools::hierarchical_config` | `模块` | 公开子模块。 | `crates/core/src/multi_agent/teams/hierarchical_tools/mod.rs` | 0.1.0 |
| 586 | multi_agent | `openjiuwen_core::multi_agent::teams::hierarchical_tools::hierarchical_team` | `模块` | 公开子模块。 | `crates/core/src/multi_agent/teams/hierarchical_tools/mod.rs` | 0.1.0 |
| 587 | multi_agent | `openjiuwen_core::multi_agent::teams::hierarchical_tools::HierarchicalTeamConfig` | `结构体` | hierarchical团队配置结构体。 | `crates/core/src/multi_agent/teams/hierarchical_msgbus/hierarchical_config.rs` | 0.1.0 |
| 588 | multi_agent | `openjiuwen_core::multi_agent::teams::hierarchical_tools::HierarchicalTeam` | `结构体` | 消息总线式分层团队（Python HierarchicalTeam）。 | `crates/core/src/multi_agent/teams/hierarchical_msgbus/hierarchical_team.rs` | 0.1.0 |
| 589 | multi_agent | `openjiuwen_core::multi_agent::teams::hierarchical_tools::HierarchicalToolsTeam` | `类型别名` | Python 门面里的别名（teams/__init__.py 的 HierarchicalToolsTeam）。 | `crates/core/src/multi_agent/teams/hierarchical_tools/mod.rs` | 0.1.0 |
| 590 | multi_agent | `openjiuwen_core::multi_agent::teams::extract_handoff_signal` | `函数` | Python extract_handoff_signal(result, agent_session=None)：返回值里有转手 指令就给出 [HandoffSignal]，否则 None。 | `crates/core/src/multi_agent/teams/handoff/handoff_signal.rs` | 0.1.0 |
| 591 | multi_agent | `openjiuwen_core::multi_agent::teams::extract_handoff_signal_from_state` | `函数` | [extract_handoff_signal] 的"状态手柄"形态（M18 新增，Python 无对应）： ContainerAgent 把会话**按值**递给目标 agent 的 invoke，交接后会话值已经 不在了，它只能事先取一个 [SessionState] 手柄回来读（见 session/session. | `crates/core/src/multi_agent/teams/handoff/handoff_signal.rs` | 0.1.0 |
| 592 | multi_agent | `openjiuwen_core::multi_agent::teams::extract_interrupt_signal` | `函数` | Python extract_interrupt_signal(result=None, exc=None)：从 agent 的返回值 或异常里认出中断；不是中断就给 None。 | `crates/core/src/multi_agent/teams/handoff/interrupt.rs` | 0.1.0 |
| 593 | multi_agent | `openjiuwen_core::multi_agent::teams::extract_interrupt_signal_from_error` | `函数` | [interrupt_from_error] 与 [extract_interrupt_signal] 的组合形态： M18 的 catch 点一行对应 Python 的 extract_interrupt_signal(exc=exc)。 | `crates/core/src/multi_agent/teams/handoff/interrupt.rs` | 0.1.0 |
| 594 | multi_agent | `openjiuwen_core::multi_agent::teams::flush_team_session` | `函数` | Python flush_team_session(session)：中断后把团队会话的检查点刷下去。 | `crates/core/src/multi_agent/teams/handoff/interrupt.rs` | 0.1.0 |
| 595 | multi_agent | `openjiuwen_core::multi_agent::teams::interrupt_from_error` | `函数` | 沿 BaseError 的 source() 链借出类型化的 [AgentInterrupt] （M17 定形；即 Python isinstance(exc, AgentInterrupt) 的 Rust 对应物）。 | `crates/core/src/multi_agent/teams/handoff/interrupt.rs` | 0.1.0 |
| 596 | multi_agent | `openjiuwen_core::multi_agent::teams::ContainerAgent` | `结构体` | 驱动壳：把 HandoffTeam 投来的每一次转手都变成"调一次真 agent、回报一次协调器"。 | `crates/core/src/multi_agent/teams/handoff/container_agent.rs` | 0.1.0 |
| 597 | multi_agent | `openjiuwen_core::multi_agent::teams::CoordinatorLookup` | `类型别名` | 会话 id → 该会话的协调器（Python coordinator_lookup 回调）。 | `crates/core/src/multi_agent/teams/handoff/container_agent.rs` | 0.1.0 |
| 598 | multi_agent | `openjiuwen_core::multi_agent::teams::HandoffCompletion` | `结构体` | handoffcompletion结构体。 | `crates/core/src/multi_agent/teams/handoff/handoff_orchestrator.rs` | 0.1.0 |
| 599 | multi_agent | `openjiuwen_core::multi_agent::teams::HandoffConfig` | `结构体` | handoff配置结构体。 | `crates/core/src/multi_agent/teams/handoff/handoff_config.rs` | 0.1.0 |
| 600 | multi_agent | `openjiuwen_core::multi_agent::teams::HandoffOrchestrator` | `结构体` | 每会话的转手协调器（Python HandoffOrchestrator）。 | `crates/core/src/multi_agent/teams/handoff/handoff_orchestrator.rs` | 0.1.0 |
| 601 | multi_agent | `openjiuwen_core::multi_agent::teams::HandoffOutcome` | `枚举` | handoffoutcome枚举。 | `crates/core/src/multi_agent/teams/handoff/handoff_orchestrator.rs` | 0.1.0 |
| 602 | multi_agent | `openjiuwen_core::multi_agent::teams::HandoffRequest` | `结构体` | handoff请求结构体。 | `crates/core/src/multi_agent/teams/handoff/handoff_request.rs` | 0.1.0 |
| 603 | multi_agent | `openjiuwen_core::multi_agent::teams::HandoffRoute` | `结构体` | handoffroute结构体。 | `crates/core/src/multi_agent/teams/handoff/handoff_config.rs` | 0.1.0 |
| 604 | multi_agent | `openjiuwen_core::multi_agent::teams::HandoffSignal` | `结构体` | handoffsignal结构体。 | `crates/core/src/multi_agent/teams/handoff/handoff_signal.rs` | 0.1.0 |
| 605 | multi_agent | `openjiuwen_core::multi_agent::teams::HandoffTeam` | `结构体` | 转手团队（Python HandoffTeam）。 | `crates/core/src/multi_agent/teams/handoff/handoff_team.rs` | 0.1.0 |
| 606 | multi_agent | `openjiuwen_core::multi_agent::teams::HandoffTeamConfig` | `结构体` | handoff团队配置结构体。 | `crates/core/src/multi_agent/teams/handoff/handoff_config.rs` | 0.1.0 |
| 607 | multi_agent | `openjiuwen_core::multi_agent::teams::HandoffTool` | `结构体` | 转手工具：调用它即向 target_id 交出控制权（Python HandoffTool）。 | `crates/core/src/multi_agent/teams/handoff/handoff_tool.rs` | 0.1.0 |
| 608 | multi_agent | `openjiuwen_core::multi_agent::teams::TeamInterruptSignal` | `结构体` | 团队interruptsignal结构体。 | `crates/core/src/multi_agent/teams/handoff/interrupt.rs` | 0.1.0 |
| 609 | multi_agent | `openjiuwen_core::multi_agent::teams::COORDINATOR_STATE_KEY` | `常量` | 会话里存编排器快照的键（Python COORDINATOR_STATE_KEY）。 | `crates/core/src/multi_agent/teams/handoff/handoff_orchestrator.rs` | 0.1.0 |
| 610 | multi_agent | `openjiuwen_core::multi_agent::teams::HANDOFF_HISTORY_KEY` | `常量` | 会话里存转手历史的键（Python HANDOFF_HISTORY_KEY；本模块只定义，M18 用）。 | `crates/core/src/multi_agent/teams/handoff/handoff_orchestrator.rs` | 0.1.0 |
| 611 | multi_agent | `openjiuwen_core::multi_agent::teams::HANDOFF_MESSAGE_KEY` | `常量` | handoff消息key常量。 | `crates/core/src/multi_agent/teams/handoff/handoff_signal.rs` | 0.1.0 |
| 612 | multi_agent | `openjiuwen_core::multi_agent::teams::HANDOFF_REASON_KEY` | `常量` | handoffreasonkey常量。 | `crates/core/src/multi_agent/teams/handoff/handoff_signal.rs` | 0.1.0 |
| 613 | multi_agent | `openjiuwen_core::multi_agent::teams::HANDOFF_TARGET_KEY` | `常量` | HandoffTool.invoke() 写入、extract_handoff_signal 读出的三个键。 | `crates/core/src/multi_agent/teams/handoff/handoff_signal.rs` | 0.1.0 |
| 614 | multi_agent | `openjiuwen_core::multi_agent::teams::AgentRuntime` | `枚举` | 智能体runtime枚举。 | `crates/core/src/multi_agent/teams/hierarchical_msgbus/hierarchical_config.rs` | 0.1.0 |
| 615 | multi_agent | `openjiuwen_core::multi_agent::teams::HierarchicalMsgbusTeam` | `类型别名` | Python 门面别名（teams/__init__.py 的 HierarchicalTeam as HierarchicalMsgbusTeam）：Rust 里是本体 [HierarchicalTeam] 的同名类型别名。 | `crates/core/src/multi_agent/teams/hierarchical_msgbus/mod.rs` | 0.1.0 |
| 616 | multi_agent | `openjiuwen_core::multi_agent::teams::HierarchicalTeamConfig` | `结构体` | hierarchical团队配置结构体。 | `crates/core/src/multi_agent/teams/hierarchical_msgbus/hierarchical_config.rs` | 0.1.0 |
| 617 | multi_agent | `openjiuwen_core::multi_agent::teams::SupervisorAgent` | `结构体` | 默认 LLM 驱动的监督者（Python SupervisorAgent）。 | `crates/core/src/multi_agent/teams/hierarchical_msgbus/supervisor_agent.rs` | 0.1.0 |
| 618 | multi_agent | `openjiuwen_core::multi_agent::teams::HierarchicalToolsTeam` | `类型别名` | Python 门面里的别名（teams/__init__.py 的 HierarchicalToolsTeam）。 | `crates/core/src/multi_agent/teams/hierarchical_tools/mod.rs` | 0.1.0 |
| 619 | multi_agent | `openjiuwen_core::multi_agent::teams::make_team_session` | `函数` | Python make_team_session(card, message)：开一个全新的团队会话， message.conversation_id 存在且非空时复用它当 session id（多轮对话接续）， 否则新 uuid4。 | `crates/core/src/multi_agent/teams/utils.rs` | 0.1.0 |
| 620 | multi_agent | `openjiuwen_core::multi_agent::teams::with_standalone_invoke_context` | `函数` | Python standalone_invoke_context：invoke() 的整段会话生命周期。 | `crates/core/src/multi_agent/teams/utils.rs` | 0.1.0 |
| 621 | multi_agent | `openjiuwen_core::multi_agent::teams::with_standalone_stream_context` | `函数` | Python standalone_stream_context：stream() 的整段会话生命周期。 | `crates/core/src/multi_agent/teams/utils.rs` | 0.1.0 |
| 622 | multi_agent | `openjiuwen_core::multi_agent::TeamConfig` | `结构体` | 团队配置结构体。 | `crates/core/src/multi_agent/config.rs` | 0.1.0 |
| 623 | multi_agent | `openjiuwen_core::multi_agent::EventDrivenTeamCard` | `结构体` | 事件driven团队卡片结构体。 | `crates/core/src/multi_agent/schema/team_card.rs` | 0.1.0 |
| 624 | multi_agent | `openjiuwen_core::multi_agent::TeamCard` | `结构体` | 团队卡片结构体。 | `crates/core/src/multi_agent/schema/team_card.rs` | 0.1.0 |
| 625 | multi_agent | `openjiuwen_core::multi_agent::AgentRef` | `trait` | 智能体reftrait。 | `crates/core/src/agent_base/rail/agent_ref.rs` | 0.1.0 |
| 626 | multi_agent | `openjiuwen_core::multi_agent::BaseTeam` | `trait` | base团队trait。 | `crates/core/src/multi_agent/team.rs` | 0.1.0 |
| 627 | multi_agent | `openjiuwen_core::multi_agent::TeamCore` | `结构体` | 团队的共享状态与全部具体方法（Python BaseTeam 的字段 + 具体方法）。 | `crates/core/src/multi_agent/team.rs` | 0.1.0 |
| 628 | multi_agent | `openjiuwen_core::multi_agent::TeamFactory` | `类型别名` | 造团队实例的工厂（Python AgentTeamProvider，即注册表里实际存的 "零参可调用"约定）。 | `crates/core/src/multi_agent/team.rs` | 0.1.0 |
| 629 | multi_agent | `openjiuwen_core::multi_agent::make_team_session` | `函数` | Python make_team_session(card, message)：开一个全新的团队会话， message.conversation_id 存在且非空时复用它当 session id（多轮对话接续）， 否则新 uuid4。 | `crates/core/src/multi_agent/teams/utils.rs` | 0.1.0 |
| 630 | multi_agent | `openjiuwen_core::multi_agent::with_standalone_invoke_context` | `函数` | Python standalone_invoke_context：invoke() 的整段会话生命周期。 | `crates/core/src/multi_agent/teams/utils.rs` | 0.1.0 |
| 631 | multi_agent | `openjiuwen_core::multi_agent::with_standalone_stream_context` | `函数` | Python standalone_stream_context：stream() 的整段会话生命周期。 | `crates/core/src/multi_agent/teams/utils.rs` | 0.1.0 |
| 632 | multi_agent | `openjiuwen_core::multi_agent::create_agent_team_session` | `函数` | 创建智能体团队会话。 | `crates/core/src/session/agent_team.rs` | 0.1.0 |
| 633 | multi_agent | `openjiuwen_core::multi_agent::TeamSession` | `结构体` | 团队会话结构体。 | `crates/core/src/session/agent_team.rs` | 0.1.0 |
| 634 | plugin | `openjiuwen_core::plugin::ContextEngineRef` | `枚举` | 上下文engineref枚举。 | `crates/core/src/plugin/plugin_mgr/instance.rs` | 0.1.0 |
| 635 | plugin | `openjiuwen_core::plugin::ContextResult` | `结构体` | 上下文结果结构体。 | `crates/core/src/plugin/plugin_mgr/config.rs` | 0.1.0 |
| 636 | plugin | `openjiuwen_core::plugin::LoadedPlugin` | `结构体` | loaded插件结构体。 | `crates/core/src/plugin/plugin_mgr/instance.rs` | 0.1.0 |
| 637 | plugin | `openjiuwen_core::plugin::LoadedPluginLibrary` | `结构体` | loaded插件library结构体。 | `crates/core/src/plugin/plugin_mgr/external.rs` | 0.1.0 |
| 638 | plugin | `openjiuwen_core::plugin::MemoryPluginRef` | `枚举` | 记忆插件ref枚举。 | `crates/core/src/plugin/plugin_mgr/instance.rs` | 0.1.0 |
| 639 | plugin | `openjiuwen_core::plugin::OpenJiuwenConfig` | `结构体` | openjiuwen配置结构体。 | `crates/core/src/plugin/plugin_mgr/config.rs` | 0.1.0 |
| 640 | plugin | `openjiuwen_core::plugin::PluginConfig` | `结构体` | 插件配置结构体。 | `crates/core/src/plugin/plugin_mgr/config.rs` | 0.1.0 |
| 641 | plugin | `openjiuwen_core::plugin::PluginError` | `枚举` | 插件错误枚举。 | `crates/core/src/plugin/plugin_mgr/error.rs` | 0.1.0 |
| 642 | plugin | `openjiuwen_core::plugin::PluginInstall` | `结构体` | 插件install结构体。 | `crates/core/src/plugin/plugin_mgr/config.rs` | 0.1.0 |
| 643 | plugin | `openjiuwen_core::plugin::PluginManager` | `结构体` | 插件宿主管理器。 | `crates/core/src/plugin/plugin_mgr/manager.rs` | 0.1.0 |
| 644 | plugin | `openjiuwen_core::plugin::PluginsSection` | `结构体` | pluginssection结构体。 | `crates/core/src/plugin/plugin_mgr/config.rs` | 0.1.0 |
| 645 | plugin | `openjiuwen_core::plugin::ToolSearchRef` | `枚举` | 工具检索ref枚举。 | `crates/core/src/plugin/plugin_mgr/instance.rs` | 0.1.0 |
| 646 | plugin | `openjiuwen_core::plugin::ContextEngineVTable` | `结构体` | 上下文enginevtable结构体。 | `crates/core/src/plugin/plugin_sdk/mod.rs` | 0.1.0 |
| 647 | plugin | `openjiuwen_core::plugin::ContextOutput` | `结构体` | 上下文输出结构体。 | `crates/core/src/plugin/plugin_sdk/mod.rs` | 0.1.0 |
| 648 | plugin | `openjiuwen_core::plugin::MemoryHostServices` | `结构体` | 记忆hostservices结构体。 | `crates/core/src/plugin/plugin_sdk/mod.rs` | 0.1.0 |
| 649 | plugin | `openjiuwen_core::plugin::MemoryVTable` | `结构体` | 记忆vtable结构体。 | `crates/core/src/plugin/plugin_sdk/mod.rs` | 0.1.0 |
| 650 | plugin | `openjiuwen_core::plugin::ModelPolicySnapshot` | `结构体` | 模型policysnapshot结构体。 | `crates/core/src/plugin/plugin_sdk/mod.rs` | 0.1.0 |
| 651 | plugin | `openjiuwen_core::plugin::PluginHandle` | `结构体` | 插件handle结构体。 | `crates/core/src/plugin/plugin_sdk/mod.rs` | 0.1.0 |
| 652 | plugin | `openjiuwen_core::plugin::PluginKind` | `枚举` | 插件kind枚举。 | `crates/core/src/plugin/plugin_sdk/mod.rs` | 0.1.0 |
| 653 | plugin | `openjiuwen_core::plugin::PluginMeta` | `结构体` | 插件meta结构体。 | `crates/core/src/plugin/plugin_sdk/mod.rs` | 0.1.0 |
| 654 | plugin | `openjiuwen_core::plugin::PluginStatus` | `枚举` | 插件status枚举。 | `crates/core/src/plugin/plugin_sdk/mod.rs` | 0.1.0 |
| 655 | plugin | `openjiuwen_core::plugin::ToolSearchVTable` | `结构体` | 工具检索vtable结构体。 | `crates/core/src/plugin/plugin_sdk/mod.rs` | 0.1.0 |
| 656 | plugin | `openjiuwen_core::plugin::PLUGIN_ABI_VERSION` | `常量` | 当前 ABI 版本。 | `crates/core/src/plugin/plugin_sdk/mod.rs` | 0.1.0 |
| 657 | remote_agent_access | `openjiuwen_core::remote_agent_access::remoteclient::attach::REMOTE_CARD_KWARGS_KEY` | `常量` | 远程卡片kwargskey常量。 | `crates/core/src/remote_agent_access/remoteclient/attach.rs` | 0.1.0 |
| 658 | remote_agent_access | `openjiuwen_core::remote_agent_access::remoteclient::attach::RemoteA2aAttachConfig` | `结构体` | 远程a2aattach配置结构体。 | `crates/core/src/remote_agent_access/remoteclient/attach.rs` | 0.1.0 |
| 659 | remote_agent_access | `openjiuwen_core::remote_agent_access::remoteclient::attach::new` | `函数` | 构造一个新实例。 | `crates/core/src/remote_agent_access/remoteclient/attach.rs` | 0.1.0 |
| 660 | remote_agent_access | `openjiuwen_core::remote_agent_access::remoteclient::card_adapter::remote_tool_name` | `函数` | 远程工具name。 | `crates/core/src/remote_agent_access/remoteclient/card_adapter.rs` | 0.1.0 |
| 661 | remote_agent_access | `openjiuwen_core::remote_agent_access::remoteclient::card_adapter::remote_card_to_agent_card` | `函数` | 远程卡片to智能体卡片。 | `crates/core/src/remote_agent_access/remoteclient/card_adapter.rs` | 0.1.0 |
| 662 | remote_agent_access | `openjiuwen_core::remote_agent_access::remoteclient::mq_remote_client::MqRemoteClient` | `结构体` | mq远程客户端结构体。 | `crates/core/src/remote_agent_access/remoteclient/mq_remote_client.rs` | 0.1.0 |
| 663 | remote_agent_access | `openjiuwen_core::remote_agent_access::remoteclient::mq_remote_client::new` | `函数` | 构造一个新实例。 | `crates/core/src/remote_agent_access/remoteclient/mq_remote_client.rs` | 0.1.0 |
| 664 | remote_agent_access | `openjiuwen_core::remote_agent_access::remoteclient::mq_remote_client::MqRemoteClientProvider` | `结构体` | mq远程客户端提供者结构体。 | `crates/core/src/remote_agent_access/remoteclient/mq_remote_client.rs` | 0.1.0 |
| 665 | remote_agent_access | `openjiuwen_core::remote_agent_access::remoteclient::A2aCapableRemoteAgent` | `trait` | a2acapable远程智能体trait。 | `crates/core/src/remote_agent_access/remoteclient/a2a_capable_remote_agent.rs` | 0.1.0 |
| 666 | remote_agent_access | `openjiuwen_core::remote_agent_access::remoteclient::attach_remote_a2a_agent` | `函数` | attach远程a2a智能体。 | `crates/core/src/remote_agent_access/remoteclient/attach.rs` | 0.1.0 |
| 667 | remote_agent_access | `openjiuwen_core::remote_agent_access::remoteclient::attached_agent_id_by_device` | `函数` | attached智能体idbydevice。 | `crates/core/src/remote_agent_access/remoteclient/attach.rs` | 0.1.0 |
| 668 | remote_agent_access | `openjiuwen_core::remote_agent_access::remoteclient::attached_remote_agent_ids` | `函数` | attached远程智能体ids。 | `crates/core/src/remote_agent_access/remoteclient/attach.rs` | 0.1.0 |
| 669 | remote_agent_access | `openjiuwen_core::remote_agent_access::remoteclient::attached_remote_card` | `函数` | attached远程卡片。 | `crates/core/src/remote_agent_access/remoteclient/attach.rs` | 0.1.0 |
| 670 | remote_agent_access | `openjiuwen_core::remote_agent_access::remoteclient::detach_remote_a2a_agent` | `函数` | detach远程a2a智能体。 | `crates/core/src/remote_agent_access/remoteclient/attach.rs` | 0.1.0 |
| 671 | remote_agent_access | `openjiuwen_core::remote_agent_access::remoteclient::set_remote_ability_lifecycle_hook` | `函数` | 注册进程级的生命周期监听器，重复设置时保留首次安装的监听器。 | `crates/core/src/remote_agent_access/remoteclient/attach.rs` | 0.1.0 |
| 672 | remote_agent_access | `openjiuwen_core::remote_agent_access::remoteclient::RemoteA2aAttachConfig` | `结构体` | 远程a2aattach配置结构体。 | `crates/core/src/remote_agent_access/remoteclient/attach.rs` | 0.1.0 |
| 673 | remote_agent_access | `openjiuwen_core::remote_agent_access::remoteclient::RemoteAbilityLifecycle` | `trait` | 远程abilitylifecycletrait。 | `crates/core/src/remote_agent_access/remoteclient/attach.rs` | 0.1.0 |
| 674 | remote_agent_access | `openjiuwen_core::remote_agent_access::remoteclient::remote_card_to_agent_card` | `函数` | 远程卡片to智能体卡片。 | `crates/core/src/remote_agent_access/remoteclient/card_adapter.rs` | 0.1.0 |
| 675 | remote_agent_access | `openjiuwen_core::remote_agent_access::remoteclient::remote_tool_name` | `函数` | 远程工具name。 | `crates/core/src/remote_agent_access/remoteclient/card_adapter.rs` | 0.1.0 |
| 676 | remote_agent_access | `openjiuwen_core::remote_agent_access::remoteclient::MqRemoteClient` | `结构体` | mq远程客户端结构体。 | `crates/core/src/remote_agent_access/remoteclient/mq_remote_client.rs` | 0.1.0 |
| 677 | remote_agent_access | `openjiuwen_core::remote_agent_access::remoteclient::MqRemoteClientProvider` | `结构体` | mq远程客户端提供者结构体。 | `crates/core/src/remote_agent_access/remoteclient/mq_remote_client.rs` | 0.1.0 |
| 678 | remote_agent_access | `openjiuwen_core::remote_agent_access::remoteclient::get_remote_agent` | `函数` | 获取远程智能体。 | `crates/core/src/remote_agent_access/remoteclient/remote_agent_registry.rs` | 0.1.0 |
| 679 | remote_agent_access | `openjiuwen_core::remote_agent_access::remoteclient::register_remote_agent` | `函数` | 注册远程智能体。 | `crates/core/src/remote_agent_access/remoteclient/remote_agent_registry.rs` | 0.1.0 |
| 680 | remote_agent_access | `openjiuwen_core::remote_agent_access::remoteclient::unregister_remote_agent` | `函数` | unregister远程智能体。 | `crates/core/src/remote_agent_access/remoteclient/remote_agent_registry.rs` | 0.1.0 |
| 681 | remote_agent_access | `openjiuwen_core::remote_agent_access::remoteclient::A2aTransportProvider` | `类型别名` | a2atransport提供者类型别名。 | `crates/core/src/remote_agent_access/remoteclient/streaming_remote_agent.rs` | 0.1.0 |
| 682 | remote_agent_access | `openjiuwen_core::remote_agent_access::remoteclient::ResolvedTransport` | `结构体` | resolvedtransport结构体。 | `crates/core/src/remote_agent_access/remoteclient/streaming_remote_agent.rs` | 0.1.0 |
| 683 | remote_agent_access | `openjiuwen_core::remote_agent_access::remoteclient::StreamingRemoteAgent` | `结构体` | streaming远程智能体结构体。 | `crates/core/src/remote_agent_access/remoteclient/streaming_remote_agent.rs` | 0.1.0 |
| 684 | remote_agent_access | `openjiuwen_core::remote_agent_access::remoteclient::ProtocolEnum` | `枚举` | protocolenum枚举。 | `crates/core/src/remote_agent_access/remoteclient/mod.rs` | 0.1.0 |
| 685 | remote_agent_access | `openjiuwen_core::remote_agent_access::remoteclient::as_str` | `函数` | asstr。 | `crates/core/src/remote_agent_access/remoteclient/mod.rs` | 0.1.0 |
| 686 | remote_agent_access | `openjiuwen_core::remote_agent_access::remoteclient::RemoteClientFactory` | `结构体` | 远程客户端工厂结构体。 | `crates/core/src/remote_agent_access/remoteclient/mod.rs` | 0.1.0 |
| 687 | remote_agent_access | `openjiuwen_core::remote_agent_access::remoteclient::with_base_url` | `函数` | withbaseurl。 | `crates/core/src/remote_agent_access/remoteclient/mod.rs` | 0.1.0 |
| 688 | remote_agent_access | `openjiuwen_core::remote_agent_access::remoteclient::config` | `函数` | 配置。 | `crates/core/src/remote_agent_access/remoteclient/mod.rs` | 0.1.0 |
| 689 | remote_agent_access | `openjiuwen_core::remote_agent_access::remoteclient::A2aRemoteClientProvider` | `结构体` | a2a远程客户端提供者结构体。 | `crates/core/src/remote_agent_access/remoteclient/mod.rs` | 0.1.0 |
| 690 | remote_agent_access | `openjiuwen_core::remote_agent_access::remoteclient::to_client_config` | `函数` | to客户端配置。 | `crates/core/src/remote_agent_access/remoteclient/mod.rs` | 0.1.0 |
| 691 | remote_agent_access | `openjiuwen_core::remote_agent_access::remoteclient::RemoteAgent` | `结构体` | 远程智能体结构体。 | `crates/core/src/remote_agent_access/remoteclient/mod.rs` | 0.1.0 |
| 692 | remote_agent_access | `openjiuwen_core::remote_agent_access::remoteclient::new` | `函数` | 构造一个新实例。 | `crates/core/src/remote_agent_access/remoteclient/mod.rs` | 0.1.0 |
| 693 | remote_agent_access | `openjiuwen_core::remote_agent_access::remoteclient::remote_tags_match` | `函数` | 远程tagsmatch。 | `crates/core/src/remote_agent_access/remoteclient/mod.rs` | 0.1.0 |
| 694 | remote_agent_access | `openjiuwen_core::remote_agent_access::RemoteClient` | `trait` | 远程客户端trait。 | `crates/core/src/remote_agent_access/remoteclient/mod.rs` | 0.1.0 |
| 695 | remote_agent_access | `openjiuwen_core::remote_agent_access::RemoteClientConfig` | `结构体` | 远程客户端配置结构体。 | `crates/core/src/remote_agent_access/remoteclient/mod.rs` | 0.1.0 |
| 696 | remote_agent_access | `openjiuwen_core::remote_agent_access::RemoteClientFactory` | `结构体` | 远程客户端工厂结构体。 | `crates/core/src/remote_agent_access/remoteclient/mod.rs` | 0.1.0 |
| 697 | remote_agent_access | `openjiuwen_core::remote_agent_access::RemoteClientProvider` | `trait` | 远程客户端提供者trait。 | `crates/core/src/remote_agent_access/remoteclient/mod.rs` | 0.1.0 |
| 698 | remote_agent_access | `openjiuwen_core::remote_agent_access::RemoteStreamFrame` | `结构体` | 远程流frame结构体。 | `crates/core/src/remote_agent_access/remoteclient/mod.rs` | 0.1.0 |
| 699 | remote_agent_access | `openjiuwen_core::remote_agent_access::get_remote_agent` | `函数` | 获取远程智能体。 | `crates/core/src/remote_agent_access/remoteclient/remote_agent_registry.rs` | 0.1.0 |
| 700 | remote_agent_access | `openjiuwen_core::remote_agent_access::register_remote_agent` | `函数` | 注册远程智能体。 | `crates/core/src/remote_agent_access/remoteclient/remote_agent_registry.rs` | 0.1.0 |
| 701 | remote_agent_access | `openjiuwen_core::remote_agent_access::unregister_remote_agent` | `函数` | unregister远程智能体。 | `crates/core/src/remote_agent_access/remoteclient/remote_agent_registry.rs` | 0.1.0 |
| 702 | remote_agent_access | `openjiuwen_core::remote_agent_access::A2aCapableRemoteAgent` | `trait` | a2acapable远程智能体trait。 | `crates/core/src/remote_agent_access/remoteclient/a2a_capable_remote_agent.rs` | 0.1.0 |
| 703 | remote_agent_access | `openjiuwen_core::remote_agent_access::A2aRemoteClient` | `结构体` | a2a远程客户端结构体。 | `crates/core/src/remote_agent_access/remoteclient/mod.rs` | 0.1.0 |
| 704 | remote_agent_access | `openjiuwen_core::remote_agent_access::A2aTransportProvider` | `类型别名` | a2atransport提供者类型别名。 | `crates/core/src/remote_agent_access/remoteclient/streaming_remote_agent.rs` | 0.1.0 |
| 705 | remote_agent_access | `openjiuwen_core::remote_agent_access::ResolvedTransport` | `结构体` | resolvedtransport结构体。 | `crates/core/src/remote_agent_access/remoteclient/streaming_remote_agent.rs` | 0.1.0 |
| 706 | remote_agent_access | `openjiuwen_core::remote_agent_access::StreamingRemoteAgent` | `结构体` | streaming远程智能体结构体。 | `crates/core/src/remote_agent_access/remoteclient/streaming_remote_agent.rs` | 0.1.0 |
| 707 | remote_agent_access | `openjiuwen_core::remote_agent_access::attach_remote_a2a_agent` | `函数` | attach远程a2a智能体。 | `crates/core/src/remote_agent_access/remoteclient/attach.rs` | 0.1.0 |
| 708 | remote_agent_access | `openjiuwen_core::remote_agent_access::attached_agent_id_by_device` | `函数` | attached智能体idbydevice。 | `crates/core/src/remote_agent_access/remoteclient/attach.rs` | 0.1.0 |
| 709 | remote_agent_access | `openjiuwen_core::remote_agent_access::attached_remote_agent_ids` | `函数` | attached远程智能体ids。 | `crates/core/src/remote_agent_access/remoteclient/attach.rs` | 0.1.0 |
| 710 | remote_agent_access | `openjiuwen_core::remote_agent_access::attached_remote_card` | `函数` | attached远程卡片。 | `crates/core/src/remote_agent_access/remoteclient/attach.rs` | 0.1.0 |
| 711 | remote_agent_access | `openjiuwen_core::remote_agent_access::detach_remote_a2a_agent` | `函数` | detach远程a2a智能体。 | `crates/core/src/remote_agent_access/remoteclient/attach.rs` | 0.1.0 |
| 712 | remote_agent_access | `openjiuwen_core::remote_agent_access::remote_card_to_agent_card` | `函数` | 远程卡片to智能体卡片。 | `crates/core/src/remote_agent_access/remoteclient/card_adapter.rs` | 0.1.0 |
| 713 | remote_agent_access | `openjiuwen_core::remote_agent_access::remote_tool_name` | `函数` | 远程工具name。 | `crates/core/src/remote_agent_access/remoteclient/card_adapter.rs` | 0.1.0 |
| 714 | remote_agent_access | `openjiuwen_core::remote_agent_access::set_remote_ability_lifecycle_hook` | `函数` | 注册进程级的生命周期监听器，重复设置时保留首次安装的监听器。 | `crates/core/src/remote_agent_access/remoteclient/attach.rs` | 0.1.0 |
| 715 | remote_agent_access | `openjiuwen_core::remote_agent_access::RemoteA2aAttachConfig` | `结构体` | 远程a2aattach配置结构体。 | `crates/core/src/remote_agent_access/remoteclient/attach.rs` | 0.1.0 |
| 716 | remote_agent_access | `openjiuwen_core::remote_agent_access::RemoteAbilityLifecycle` | `trait` | 远程abilitylifecycletrait。 | `crates/core/src/remote_agent_access/remoteclient/attach.rs` | 0.1.0 |
| 717 | runner | `openjiuwen_core::runner::ResourceMgr` | `结构体` | resourcemgr结构体。 | `crates/core/src/runner/resource.rs` | 0.1.0 |
| 718 | runner | `openjiuwen_core::runner::AgentRef` | `trait` | 智能体reftrait。 | `crates/core/src/agent_base/rail/agent_ref.rs` | 0.1.0 |
| 719 | runner | `openjiuwen_core::runner::Runner` | `结构体` | 运行器结构体。 | `crates/core/src/runner/Runner.rs` | 0.1.0 |
| 720 | session | `openjiuwen_core::session::create_agent_session` | `函数` | 创建智能体会话。 | `crates/core/src/session/agent_team.rs` | 0.1.0 |
| 721 | session | `openjiuwen_core::session::create_workflow_session` | `函数` | 创建工作流会话。 | `crates/core/src/session/agent_session.rs` | 0.1.0 |
| 722 | session | `openjiuwen_core::session::Session` | `结构体` | 会话结构体。 | `crates/core/src/session/Session.rs` | 0.1.0 |
| 723 | session | `openjiuwen_core::session::create_agent_team_session` | `函数` | 创建智能体团队会话。 | `crates/core/src/session/agent_team.rs` | 0.1.0 |
| 724 | session | `openjiuwen_core::session::TeamSession` | `结构体` | 团队会话结构体。 | `crates/core/src/session/agent_team.rs` | 0.1.0 |
| 725 | session | `openjiuwen_core::session::OutputSchema` | `结构体` | 输出schema结构体。 | `crates/core/src/session/stream.rs` | 0.1.0 |
| 726 | session | `openjiuwen_core::session::StreamMode` | `枚举` | 流模式枚举。 | `crates/core/src/session/stream.rs` | 0.1.0 |
| 727 | session | `openjiuwen_core::session::TraceSchema` | `结构体` | traceschema结构体。 | `crates/core/src/session/agent_session.rs` | 0.1.0 |
| 728 | session | `openjiuwen_core::session::AgentConfigMeta` | `结构体` | 智能体配置meta结构体。 | `crates/core/src/session/config.rs` | 0.1.0 |
| 729 | session | `openjiuwen_core::session::Config` | `结构体` | 配置结构体。 | `crates/core/src/session/config.rs` | 0.1.0 |
| 730 | session | `openjiuwen_core::session::AgentCard` | `结构体` | 智能体卡片结构体。 | `crates/core/src/agent_base/agent_card.rs` | 0.1.0 |
| 731 | session | `openjiuwen_core::session::AgentSession` | `结构体` | 智能体会话结构体。 | `crates/core/src/session/agent_session.rs` | 0.1.0 |
| 732 | session | `openjiuwen_core::session::AgentSessionApi` | `结构体` | 智能体会话api结构体。 | `crates/core/src/session/agent_session.rs` | 0.1.0 |
| 733 | session | `openjiuwen_core::session::TaskScopedAgentSessionApi` | `结构体` | 任务scoped智能体会话api结构体。 | `crates/core/src/session/task_scoped_agent_session_api.rs` | 0.1.0 |
| 734 | session | `openjiuwen_core::session::AgentInterrupt` | `结构体` | 智能体interrupt结构体。 | `crates/core/src/session/interaction.rs` | 0.1.0 |
| 735 | session | `openjiuwen_core::session::SessionApi` | `trait` | 会话apitrait。 | `crates/core/src/session/session_api.rs` | 0.1.0 |
| 736 | session | `openjiuwen_core::session::SessionRef` | `trait` | 会话reftrait。 | `crates/core/src/session/session_ref.rs` | 0.1.0 |
| 737 | session | `openjiuwen_core::session::SessionStreamRefRegistry` | `结构体` | 会话流ref注册表结构体。 | `crates/core/src/session/session_stream_ref_registry.rs` | 0.1.0 |
| 738 | store | `openjiuwen_core::store::checkpoint::graph_store::GraphStore` | `trait` | 图存储trait。 | `crates/core/src/store/checkpoint/graph_store.rs` | 0.1.0 |
| 739 | store | `openjiuwen_core::store::checkpoint::inmemory::InMemoryStore` | `结构体` | in记忆存储结构体。 | `crates/core/src/store/checkpoint/inmemory.rs` | 0.1.0 |
| 740 | store | `openjiuwen_core::store::checkpoint::inmemory::new` | `函数` | 构造一个新实例。 | `crates/core/src/store/checkpoint/inmemory.rs` | 0.1.0 |
| 741 | store | `openjiuwen_core::store::checkpoint::inmemory::InMemoryCheckpointer` | `结构体` | in记忆checkpointer结构体。 | `crates/core/src/store/checkpoint/inmemory.rs` | 0.1.0 |
| 742 | store | `openjiuwen_core::store::checkpoint::inmemory::InMemoryCheckpointerProvider` | `结构体` | in记忆checkpointer提供者结构体。 | `crates/core/src/store/checkpoint/inmemory.rs` | 0.1.0 |
| 743 | store | `openjiuwen_core::store::checkpoint::persistence::PersistenceAgentStorage` | `结构体` | persistence智能体storage结构体。 | `crates/core/src/store/checkpoint/persistence.rs` | 0.1.0 |
| 744 | store | `openjiuwen_core::store::checkpoint::persistence::new` | `函数` | 构造一个新实例。 | `crates/core/src/store/checkpoint/persistence.rs` | 0.1.0 |
| 745 | store | `openjiuwen_core::store::checkpoint::persistence::PersistenceAgentTeamStorage` | `结构体` | persistence智能体团队storage结构体。 | `crates/core/src/store/checkpoint/persistence.rs` | 0.1.0 |
| 746 | store | `openjiuwen_core::store::checkpoint::persistence::PersistenceWorkflowStorage` | `结构体` | persistence工作流storage结构体。 | `crates/core/src/store/checkpoint/persistence.rs` | 0.1.0 |
| 747 | store | `openjiuwen_core::store::checkpoint::persistence::PersistenceGraphStore` | `结构体` | persistence图存储结构体。 | `crates/core/src/store/checkpoint/persistence.rs` | 0.1.0 |
| 748 | store | `openjiuwen_core::store::checkpoint::persistence::PersistenceCheckpointer` | `结构体` | persistencecheckpointer结构体。 | `crates/core/src/store/checkpoint/persistence.rs` | 0.1.0 |
| 749 | store | `openjiuwen_core::store::checkpoint::persistence::PersistenceCheckpointerProvider` | `结构体` | persistencecheckpointer提供者结构体。 | `crates/core/src/store/checkpoint/persistence.rs` | 0.1.0 |
| 750 | store | `openjiuwen_core::store::checkpoint::GraphStore` | `结构体` | 图存储结构体。 | `crates/core/src/graph/store/base.rs` | 0.1.0 |
| 751 | store | `openjiuwen_core::store::checkpoint::SESSION_NAMESPACE_AGENT` | `常量` | 会话namespace智能体常量。 | `crates/core/src/store/checkpoint/mod.rs` | 0.1.0 |
| 752 | store | `openjiuwen_core::store::checkpoint::SESSION_NAMESPACE_AGENT_TEAM` | `常量` | 会话namespace智能体团队常量。 | `crates/core/src/store/checkpoint/mod.rs` | 0.1.0 |
| 753 | store | `openjiuwen_core::store::checkpoint::SESSION_NAMESPACE_WORKFLOW` | `常量` | 会话namespace工作流常量。 | `crates/core/src/store/checkpoint/mod.rs` | 0.1.0 |
| 754 | store | `openjiuwen_core::store::checkpoint::WORKFLOW_NAMESPACE_GRAPH` | `常量` | 工作流namespace图常量。 | `crates/core/src/store/checkpoint/mod.rs` | 0.1.0 |
| 755 | store | `openjiuwen_core::store::checkpoint::TASK_STATUS_INTERRUPT` | `常量` | 任务statusinterrupt常量。 | `crates/core/src/store/checkpoint/mod.rs` | 0.1.0 |
| 756 | store | `openjiuwen_core::store::checkpoint::build_key` | `函数` | 创建key。 | `crates/core/src/store/checkpoint/mod.rs` | 0.1.0 |
| 757 | store | `openjiuwen_core::store::checkpoint::build_key_with_namespace` | `函数` | 创建keywithnamespace。 | `crates/core/src/store/checkpoint/mod.rs` | 0.1.0 |
| 758 | store | `openjiuwen_core::store::checkpoint::CheckpointSession` | `trait` | checkpoint会话trait。 | `crates/core/src/store/checkpoint/mod.rs` | 0.1.0 |
| 759 | store | `openjiuwen_core::store::checkpoint::SessionSnapshot` | `结构体` | 会话snapshot结构体。 | `crates/core/src/store/checkpoint/mod.rs` | 0.1.0 |
| 760 | store | `openjiuwen_core::store::checkpoint::VERSION` | `常量` | version常量。 | `crates/core/src/store/checkpoint/mod.rs` | 0.1.0 |
| 761 | store | `openjiuwen_core::store::checkpoint::WorkflowSnapshot` | `结构体` | 工作流snapshot结构体。 | `crates/core/src/store/checkpoint/mod.rs` | 0.1.0 |
| 762 | store | `openjiuwen_core::store::checkpoint::Checkpointer` | `trait` | checkpointertrait。 | `crates/core/src/store/checkpoint/mod.rs` | 0.1.0 |
| 763 | store | `openjiuwen_core::store::checkpoint::SharedCheckpointer` | `类型别名` | sharedcheckpointer类型别名。 | `crates/core/src/store/checkpoint/mod.rs` | 0.1.0 |
| 764 | store | `openjiuwen_core::store::checkpoint::default_inmemory` | `函数` | defaultinmemory。 | `crates/core/src/store/checkpoint/mod.rs` | 0.1.0 |
| 765 | store | `openjiuwen_core::store::checkpoint::set_default_checkpointer` | `函数` | 设置defaultcheckpointer。 | `crates/core/src/store/checkpoint/mod.rs` | 0.1.0 |
| 766 | store | `openjiuwen_core::store::checkpoint::get_default_checkpointer` | `函数` | 获取defaultcheckpointer。 | `crates/core/src/store/checkpoint/mod.rs` | 0.1.0 |
| 767 | store | `openjiuwen_core::store::checkpoint::has_persistent_default` | `函数` | 判断是否拥有persistentdefault。 | `crates/core/src/store/checkpoint/mod.rs` | 0.1.0 |
| 768 | store | `openjiuwen_core::store::checkpoint::CheckpointerConfig` | `结构体` | checkpointer配置结构体。 | `crates/core/src/store/checkpoint/mod.rs` | 0.1.0 |
| 769 | store | `openjiuwen_core::store::checkpoint::new` | `函数` | 构造一个新实例。 | `crates/core/src/store/checkpoint/mod.rs` | 0.1.0 |
| 770 | store | `openjiuwen_core::store::checkpoint::CheckpointerProvider` | `trait` | checkpointer提供者trait。 | `crates/core/src/store/checkpoint/mod.rs` | 0.1.0 |
| 771 | store | `openjiuwen_core::store::checkpoint::TYPE_IN_MEMORY` | `常量` | 类型in记忆常量。 | `crates/core/src/store/checkpoint/mod.rs` | 0.1.0 |
| 772 | store | `openjiuwen_core::store::checkpoint::TYPE_PERSISTENCE` | `常量` | 类型persistence常量。 | `crates/core/src/store/checkpoint/mod.rs` | 0.1.0 |
| 773 | store | `openjiuwen_core::store::checkpoint::CheckpointerFactory` | `结构体` | checkpointer工厂结构体。 | `crates/core/src/store/checkpoint/mod.rs` | 0.1.0 |
| 774 | store | `openjiuwen_core::store::checkpoint::register` | `函数` | 注册。 | `crates/core/src/store/checkpoint/mod.rs` | 0.1.0 |
| 775 | store | `openjiuwen_core::store::checkpoint::TYPE_REDIS_CLUSTER` | `常量` | 类型rediscluster常量。 | `crates/core/src/store/checkpoint/mod.rs` | 0.1.0 |
| 776 | store | `openjiuwen_core::store::checkpoint::TYPE_REDIS` | `常量` | 类型redis常量。 | `crates/core/src/store/checkpoint/mod.rs` | 0.1.0 |
| 777 | store | `openjiuwen_core::store::checkpoint::Storage` | `trait` | storagetrait。 | `crates/core/src/store/checkpoint/mod.rs` | 0.1.0 |
| 778 | store | `openjiuwen_core::store::kv::base::BaseKVStore` | `trait` | basekv存储trait。 | `crates/core/src/store/kv/base.rs` | 0.1.0 |
| 779 | store | `openjiuwen_core::store::kv::client::RedisClient` | `trait` | redis客户端trait。 | `crates/core/src/store/kv/client.rs` | 0.1.0 |
| 780 | store | `openjiuwen_core::store::kv::client::RedisPipeline` | `trait` | redispipelinetrait。 | `crates/core/src/store/kv/client.rs` | 0.1.0 |
| 781 | store | `openjiuwen_core::store::kv::client::RedisStoreError` | `枚举` | redis存储错误枚举。 | `crates/core/src/store/kv/client.rs` | 0.1.0 |
| 782 | store | `openjiuwen_core::store::kv::client::operation` | `函数` | operation。 | `crates/core/src/store/kv/client.rs` | 0.1.0 |
| 783 | store | `openjiuwen_core::store::kv::in_process::Clock` | `trait` | clocktrait。 | `crates/core/src/store/kv/in_process.rs` | 0.1.0 |
| 784 | store | `openjiuwen_core::store::kv::in_process::SystemClock` | `结构体` | systemclock结构体。 | `crates/core/src/store/kv/in_process.rs` | 0.1.0 |
| 785 | store | `openjiuwen_core::store::kv::in_process::ManualClock` | `结构体` | manualclock结构体。 | `crates/core/src/store/kv/in_process.rs` | 0.1.0 |
| 786 | store | `openjiuwen_core::store::kv::in_process::new` | `函数` | 构造一个新实例。 | `crates/core/src/store/kv/in_process.rs` | 0.1.0 |
| 787 | store | `openjiuwen_core::store::kv::in_process::InProcessRedisClient` | `结构体` | inprocessredis客户端结构体。 | `crates/core/src/store/kv/in_process.rs` | 0.1.0 |
| 788 | store | `openjiuwen_core::store::kv::jedis_standalone_redis_client::RealRedisClient` | `模块` | realredis客户端模块。 | `crates/core/src/store/kv/jedis_standalone_redis_client.rs` | 0.1.0 |
| 789 | store | `openjiuwen_core::store::kv::jedis_standalone_redis_client::_assert_reachability` | `函数` | assertreachability。 | `crates/core/src/store/kv/jedis_standalone_redis_client.rs` | 0.1.0 |
| 790 | store | `openjiuwen_core::store::kv::pipeline::KvOp` | `枚举` | kvop枚举。 | `crates/core/src/store/kv/pipeline.rs` | 0.1.0 |
| 791 | store | `openjiuwen_core::store::kv::real_redis_backend::RedisBackend` | `trait` | redisbackendtrait。 | `crates/core/src/store/kv/real_redis_backend.rs` | 0.1.0 |
| 792 | store | `openjiuwen_core::store::kv::real_redis_backend::BackendError` | `枚举` | backend错误枚举。 | `crates/core/src/store/kv/real_redis_backend.rs` | 0.1.0 |
| 793 | store | `openjiuwen_core::store::kv::real_redis_backend::RealRedisBackend` | `结构体` | realredisbackend结构体。 | `crates/core/src/store/kv/real_redis_backend.rs` | 0.1.0 |
| 794 | store | `openjiuwen_core::store::kv::real_redis_backend::new` | `函数` | 构造一个新实例。 | `crates/core/src/store/kv/real_redis_backend.rs` | 0.1.0 |
| 795 | store | `openjiuwen_core::store::kv::redis_client_factory::create_in_process_client` | `函数` | 创建inprocess客户端。 | `crates/core/src/store/kv/redis_client_factory.rs` | 0.1.0 |
| 796 | store | `openjiuwen_core::store::kv::redis_client_factory::create_in_memory_client` | `函数` | 创建in记忆客户端。 | `crates/core/src/store/kv/redis_client_factory.rs` | 0.1.0 |
| 797 | store | `openjiuwen_core::store::kv::redis_client_factory::create_standalone_client` | `函数` | 创建standalone客户端。 | `crates/core/src/store/kv/redis_client_factory.rs` | 0.1.0 |
| 798 | store | `openjiuwen_core::store::kv::redis_client_factory::RedisValue` | `枚举` | redisvalue枚举。 | `crates/core/src/store/kv/value.rs` | 0.1.0 |
| 799 | store | `openjiuwen_core::store::kv::redis_kv_text_util::RedisValue` | `枚举` | redisvalue枚举。 | `crates/core/src/store/kv/value.rs` | 0.1.0 |
| 800 | store | `openjiuwen_core::store::kv::redis_kv_text_util::decode_utf8_text` | `函数` | decodeutf8text。 | `crates/core/src/store/kv/redis_kv_text_util.rs` | 0.1.0 |
| 801 | store | `openjiuwen_core::store::kv::redis_store::RedisStore` | `结构体` | redis存储结构体。 | `crates/core/src/store/kv/redis_store.rs` | 0.1.0 |
| 802 | store | `openjiuwen_core::store::kv::redis_store::new` | `函数` | 构造一个新实例。 | `crates/core/src/store/kv/redis_store.rs` | 0.1.0 |
| 803 | store | `openjiuwen_core::store::kv::sqlite::SqliteKVStore` | `结构体` | sqlitekv存储结构体。 | `crates/core/src/store/kv/sqlite.rs` | 0.1.0 |
| 804 | store | `openjiuwen_core::store::kv::sqlite::new` | `函数` | 构造一个新实例。 | `crates/core/src/store/kv/sqlite.rs` | 0.1.0 |
| 805 | store | `openjiuwen_core::store::kv::sqlite::SqlitePipelineExecutor` | `结构体` | sqlitepipeline执行器结构体。 | `crates/core/src/store/kv/sqlite.rs` | 0.1.0 |
| 806 | store | `openjiuwen_core::store::kv::sqlite::SqliteKVStoreProvider` | `结构体` | sqlitekv存储提供者结构体。 | `crates/core/src/store/kv/sqlite.rs` | 0.1.0 |
| 807 | store | `openjiuwen_core::store::kv::value::RedisValue` | `枚举` | redisvalue枚举。 | `crates/core/src/store/kv/value.rs` | 0.1.0 |
| 808 | store | `openjiuwen_core::store::kv::value::JAVA_SER_MAGIC` | `常量` | javasermagic常量。 | `crates/core/src/store/kv/value.rs` | 0.1.0 |
| 809 | store | `openjiuwen_core::store::kv::BaseKVStore` | `trait` | basekv存储trait。 | `crates/core/src/store/kv/base.rs` | 0.1.0 |
| 810 | store | `openjiuwen_core::store::kv::KVStoreProvider` | `trait` | kv存储提供者trait。 | `crates/core/src/store/kv/base.rs` | 0.1.0 |
| 811 | store | `openjiuwen_core::store::kv::StoreError` | `枚举` | 存储错误枚举。 | `crates/core/src/store/kv/base.rs` | 0.1.0 |
| 812 | store | `openjiuwen_core::store::kv::RedisClient` | `trait` | redis客户端trait。 | `crates/core/src/store/kv/client.rs` | 0.1.0 |
| 813 | store | `openjiuwen_core::store::kv::RedisPipeline` | `trait` | redispipelinetrait。 | `crates/core/src/store/kv/client.rs` | 0.1.0 |
| 814 | store | `openjiuwen_core::store::kv::RedisStoreError` | `枚举` | redis存储错误枚举。 | `crates/core/src/store/kv/client.rs` | 0.1.0 |
| 815 | store | `openjiuwen_core::store::kv::Clock` | `trait` | clocktrait。 | `crates/core/src/store/kv/in_process.rs` | 0.1.0 |
| 816 | store | `openjiuwen_core::store::kv::InProcessRedisClient` | `结构体` | inprocessredis客户端结构体。 | `crates/core/src/store/kv/in_process.rs` | 0.1.0 |
| 817 | store | `openjiuwen_core::store::kv::ManualClock` | `结构体` | manualclock结构体。 | `crates/core/src/store/kv/in_process.rs` | 0.1.0 |
| 818 | store | `openjiuwen_core::store::kv::SystemClock` | `结构体` | systemclock结构体。 | `crates/core/src/store/kv/in_process.rs` | 0.1.0 |
| 819 | store | `openjiuwen_core::store::kv::KvOp` | `枚举` | kvop枚举。 | `crates/core/src/store/kv/pipeline.rs` | 0.1.0 |
| 820 | store | `openjiuwen_core::store::kv::KvPipelineExecutor` | `trait` | kvpipeline执行器trait。 | `crates/core/src/store/kv/pipeline.rs` | 0.1.0 |
| 821 | store | `openjiuwen_core::store::kv::KvStorePipeline` | `结构体` | kv存储pipeline结构体。 | `crates/core/src/store/kv/pipeline.rs` | 0.1.0 |
| 822 | store | `openjiuwen_core::store::kv::BackendError` | `枚举` | backend错误枚举。 | `crates/core/src/store/kv/real_redis_backend.rs` | 0.1.0 |
| 823 | store | `openjiuwen_core::store::kv::RealRedisBackend` | `结构体` | realredisbackend结构体。 | `crates/core/src/store/kv/real_redis_backend.rs` | 0.1.0 |
| 824 | store | `openjiuwen_core::store::kv::RedisBackend` | `trait` | redisbackendtrait。 | `crates/core/src/store/kv/real_redis_backend.rs` | 0.1.0 |
| 825 | store | `openjiuwen_core::store::kv::RedisStore` | `结构体` | redis存储结构体。 | `crates/core/src/store/kv/redis_store.rs` | 0.1.0 |
| 826 | store | `openjiuwen_core::store::kv::SqliteKVStore` | `结构体` | sqlitekv存储结构体。 | `crates/core/src/store/kv/sqlite.rs` | 0.1.0 |
| 827 | store | `openjiuwen_core::store::kv::SqliteKVStoreProvider` | `结构体` | sqlitekv存储提供者结构体。 | `crates/core/src/store/kv/sqlite.rs` | 0.1.0 |
| 828 | store | `openjiuwen_core::store::kv::RedisValue` | `枚举` | redisvalue枚举。 | `crates/core/src/store/kv/value.rs` | 0.1.0 |
| 829 | store | `openjiuwen_core::store::SqliteDbStore` | `结构体` | sqlitedb存储结构体。 | `crates/core/src/store/db/sqlite.rs` | 0.1.0 |
| 830 | store | `openjiuwen_core::store::BaseDbStore` | `trait` | basedb存储trait。 | `crates/core/src/store/db/mod.rs` | 0.1.0 |
| 831 | store | `openjiuwen_core::store::DbRow` | `结构体` | dbrow结构体。 | `crates/core/src/store/db/mod.rs` | 0.1.0 |
| 832 | store | `openjiuwen_core::store::DbStatement` | `结构体` | dbstatement结构体。 | `crates/core/src/store/db/mod.rs` | 0.1.0 |
| 833 | store | `openjiuwen_core::store::DbValue` | `枚举` | dbvalue枚举。 | `crates/core/src/store/db/mod.rs` | 0.1.0 |
| 834 | store | `openjiuwen_core::store::BaseMemoryIndex` | `trait` | base记忆索引trait。 | `crates/core/src/store/index/mod.rs` | 0.1.0 |
| 835 | store | `openjiuwen_core::store::MemoryDoc` | `结构体` | 记忆doc结构体。 | `crates/core/src/store/index/mod.rs` | 0.1.0 |
| 836 | store | `openjiuwen_core::store::MemoryIndexListRequest` | `结构体` | 记忆索引list请求结构体。 | `crates/core/src/store/index/mod.rs` | 0.1.0 |
| 837 | store | `openjiuwen_core::store::MemoryIndexSearchRequest` | `结构体` | 记忆索引检索请求结构体。 | `crates/core/src/store/index/mod.rs` | 0.1.0 |
| 838 | store | `openjiuwen_core::store::SimpleMemoryIndex` | `结构体` | simple记忆索引结构体。 | `crates/core/src/store/index/simple.rs` | 0.1.0 |
| 839 | store | `openjiuwen_core::store::StorageCodec` | `trait` | storagecodectrait。 | `crates/core/src/store/index/mod.rs` | 0.1.0 |
| 840 | store | `openjiuwen_core::store::BaseKVStore` | `trait` | basekv存储trait。 | `crates/core/src/store/kv/base.rs` | 0.1.0 |
| 841 | store | `openjiuwen_core::store::KvOp` | `枚举` | kvop枚举。 | `crates/core/src/store/kv/pipeline.rs` | 0.1.0 |
| 842 | store | `openjiuwen_core::store::KvPipelineExecutor` | `trait` | kvpipeline执行器trait。 | `crates/core/src/store/kv/pipeline.rs` | 0.1.0 |
| 843 | store | `openjiuwen_core::store::KvStorePipeline` | `结构体` | kv存储pipeline结构体。 | `crates/core/src/store/kv/pipeline.rs` | 0.1.0 |
| 844 | store | `openjiuwen_core::store::RedisValue` | `枚举` | redisvalue枚举。 | `crates/core/src/store/kv/value.rs` | 0.1.0 |
| 845 | store | `openjiuwen_core::store::StoreError` | `枚举` | 存储错误枚举。 | `crates/core/src/store/kv/base.rs` | 0.1.0 |
| 846 | store | `openjiuwen_core::store::BaseMessageStore` | `trait` | base消息存储trait。 | `crates/core/src/store/message/mod.rs` | 0.1.0 |
| 847 | store | `openjiuwen_core::store::MessageAdd` | `结构体` | 消息添加结构体。 | `crates/core/src/store/message/mod.rs` | 0.1.0 |
| 848 | store | `openjiuwen_core::store::MessageFilter` | `结构体` | 消息filter结构体。 | `crates/core/src/store/message/mod.rs` | 0.1.0 |
| 849 | store | `openjiuwen_core::store::MessageMetadata` | `结构体` | 消息metadata结构体。 | `crates/core/src/store/message/mod.rs` | 0.1.0 |
| 850 | store | `openjiuwen_core::store::InMemoryMessageStore` | `结构体` | in记忆消息存储结构体。 | `crates/core/src/store/testing.rs` | 0.1.0 |
| 851 | store | `openjiuwen_core::store::BaseVectorStore` | `trait` | base向量存储trait。 | `crates/core/src/store/vector/mod.rs` | 0.1.0 |
| 852 | store | `openjiuwen_core::store::CollectionSchema` | `结构体` | collectionschema结构体。 | `crates/core/src/store/vector/mod.rs` | 0.1.0 |
| 853 | store | `openjiuwen_core::store::FieldSchema` | `结构体` | fieldschema结构体。 | `crates/core/src/store/vector/mod.rs` | 0.1.0 |
| 854 | store | `openjiuwen_core::store::InMemoryVectorStore` | `结构体` | in记忆向量存储结构体。 | `crates/core/src/store/vector/in_memory.rs` | 0.1.0 |
| 855 | store | `openjiuwen_core::store::VectorDataType` | `枚举` | 向量data类型枚举。 | `crates/core/src/store/vector/mod.rs` | 0.1.0 |
| 856 | store | `openjiuwen_core::store::VectorSearchRequest` | `结构体` | 向量检索请求结构体。 | `crates/core/src/store/vector/mod.rs` | 0.1.0 |
| 857 | store | `openjiuwen_core::store::VectorSearchResult` | `结构体` | 向量检索结果结构体。 | `crates/core/src/store/vector/mod.rs` | 0.1.0 |
| 858 | store | `openjiuwen_core::store::OpenAiCompatibleEmbedding` | `结构体` | openaicompatibleembedding结构体。 | `crates/core/src/store/embedding/openai_compatible.rs` | 0.1.0 |
| 859 | store | `openjiuwen_core::store::Embedding` | `trait` | embeddingtrait。 | `crates/core/src/store/embedding/mod.rs` | 0.1.0 |
| 860 | store | `openjiuwen_core::store::EmbeddingConfig` | `结构体` | embedding配置结构体。 | `crates/core/src/store/embedding/mod.rs` | 0.1.0 |
| 861 | store | `openjiuwen_core::store::RuntimePinnedEmbedding` | `结构体` | [Embedding] 的归属运行时钉扎代理。 | `crates/core/src/store/embedding/runtime_pinned.rs` | 0.1.0 |
| 862 | sys_operation | `openjiuwen_core::sys_operation::OperationMode` | `枚举` | operation模式枚举。 | `crates/core/src/sys_operation/card.rs` | 0.1.0 |
| 863 | sys_operation | `openjiuwen_core::sys_operation::SysOperationCard` | `结构体` | sysoperation卡片结构体。 | `crates/core/src/sys_operation/card.rs` | 0.1.0 |
| 864 | sys_operation | `openjiuwen_core::sys_operation::LocalWorkConfig` | `结构体` | localwork配置结构体。 | `crates/core/src/sys_operation/config.rs` | 0.1.0 |
| 865 | sys_operation | `openjiuwen_core::sys_operation::CmdOutcome` | `结构体` | cmdoutcome结构体。 | `crates/core/src/sys_operation/runtime.rs` | 0.1.0 |
| 866 | sys_operation | `openjiuwen_core::sys_operation::CodeOutcome` | `结构体` | codeoutcome结构体。 | `crates/core/src/sys_operation/runtime.rs` | 0.1.0 |
| 867 | sys_operation | `openjiuwen_core::sys_operation::FileEntry` | `结构体` | fileentry结构体。 | `crates/core/src/memory/lite/internal.rs` | 0.1.0 |
| 868 | sys_operation | `openjiuwen_core::sys_operation::ReadFileOutcome` | `结构体` | readfileoutcome结构体。 | `crates/core/src/sys_operation/runtime.rs` | 0.1.0 |
| 869 | sys_operation | `openjiuwen_core::sys_operation::SysOperationRuntime` | `结构体` | sysoperationruntime结构体。 | `crates/core/src/sys_operation/runtime.rs` | 0.1.0 |
| 870 | sys_operation | `openjiuwen_core::sys_operation::WriteFileOutcome` | `结构体` | writefileoutcome结构体。 | `crates/core/src/sys_operation/runtime.rs` | 0.1.0 |
| 871 | tools | `openjiuwen_core::tools::with_tool_timeout` | `函数` | with工具timeout。 | `crates/core/src/tools/tool_card.rs` | 0.1.0 |
| 872 | tools | `openjiuwen_core::tools::Tool` | `trait` | 工具trait。 | `crates/core/src/tools/tool_card.rs` | 0.1.0 |
| 873 | tools | `openjiuwen_core::tools::ToolCard` | `结构体` | 工具卡片结构体。 | `crates/core/src/tools/tool_card.rs` | 0.1.0 |
| 874 | tools | `openjiuwen_core::tools::ToolSessionChannel` | `trait` | 工具会话channeltrait。 | `crates/core/src/tools/tool_card.rs` | 0.1.0 |
| 875 | tools | `openjiuwen_core::tools::DEFAULT_TOOL_TIMEOUT` | `常量` | default工具timeout常量。 | `crates/core/src/tools/tool_card.rs` | 0.1.0 |
| 876 | tools | `openjiuwen_core::tools::McpToolInfo` | `结构体` | mcp工具info结构体。 | `crates/core/src/tools/tool_info.rs` | 0.1.0 |
| 877 | tools | `openjiuwen_core::tools::ToolInfo` | `结构体` | 工具info结构体。 | `crates/core/src/tools/tool_info.rs` | 0.1.0 |
| 878 | tools | `openjiuwen_core::tools::Cancellation` | `结构体` | cancellation结构体。 | `crates/core/src/tools/tool_exec_context.rs` | 0.1.0 |
| 879 | tools | `openjiuwen_core::tools::EventSink` | `trait` | 事件sinktrait。 | `crates/core/src/tools/tool_exec_context.rs` | 0.1.0 |
| 880 | tools | `openjiuwen_core::tools::ExecutionBackend` | `枚举` | executionbackend枚举。 | `crates/core/src/tools/tool_exec_context.rs` | 0.1.0 |
| 881 | tools | `openjiuwen_core::tools::RunIdentity` | `结构体` | runidentity结构体。 | `crates/core/src/tools/tool_exec_context.rs` | 0.1.0 |
| 882 | tools | `openjiuwen_core::tools::RuntimeEvent` | `结构体` | runtime事件结构体。 | `crates/core/src/tools/tool_exec_context.rs` | 0.1.0 |
| 883 | tools | `openjiuwen_core::tools::ToolExecutionContext` | `结构体` | 工具execution上下文结构体。 | `crates/core/src/tools/tool_exec_context.rs` | 0.1.0 |
| 884 | tools | `openjiuwen_core::tools::WorkspaceBinding` | `结构体` | workspacebinding结构体。 | `crates/core/src/tools/tool_exec_context.rs` | 0.1.0 |
| 885 | tools | `openjiuwen_core::tools::LocalFunction` | `结构体` | localfunction结构体。 | `crates/core/src/tools/function.rs` | 0.1.0 |
| 886 | tools | `openjiuwen_core::tools::create_client` | `函数` | 根据配置创建客户端。 | `crates/core/src/tools/mcp/mod.rs` | 0.1.0 |
| 887 | tools | `openjiuwen_core::tools::create_client_with_task_view` | `函数` | 创建客户端和可选任务接口。 | `crates/core/src/tools/mcp/mod.rs` | 0.1.0 |
| 888 | tools | `openjiuwen_core::tools::generate_mcp_tool_id` | `函数` | generatemcp工具id。 | `crates/core/src/runner/resource.rs` | 0.1.0 |
| 889 | tools | `openjiuwen_core::tools::McpClient` | `trait` | mcp客户端trait。 | `crates/core/src/tools/mcp/mod.rs` | 0.1.0 |
| 890 | tools | `openjiuwen_core::tools::McpServerConfig` | `结构体` | mcp服务端配置结构体。 | `crates/core/src/tools/mcp/mcp_server_config.rs` | 0.1.0 |
| 891 | tools | `openjiuwen_core::tools::McpTool` | `结构体` | mcp工具结构体。 | `crates/core/src/tools/mcp/mod.rs` | 0.1.0 |
| 892 | tools | `openjiuwen_core::tools::McpToolCard` | `结构体` | mcp工具卡片结构体。 | `crates/core/src/tools/mcp/mcp_tool_card.rs` | 0.1.0 |
| 893 | tools | `openjiuwen_core::tools::McpToolResult` | `枚举` | mcp工具结果枚举。 | `crates/core/src/tools/mcp/mod.rs` | 0.1.0 |
| 894 | tools | `openjiuwen_core::tools::NO_TIMEOUT` | `常量` | notimeout常量。 | `crates/core/src/a2a/common/a2a_constants.rs` | 0.1.0 |
| 895 | tools | `openjiuwen_core::tools::set_request_timeout_override_seconds` | `函数` | 设置请求timeoutoverrideseconds。 | `crates/core/src/duplex_agent/protocol/mcp/foundation/tool/mcp/client/sdk_mcp_client.rs` | 0.1.0 |
| 896 | tools | `openjiuwen_core::tools::StdioMcpClient` | `结构体` | stdiomcp客户端结构体。 | `crates/core/src/tools/mcp/stdio_client.rs` | 0.1.0 |
| 897 | tools | `openjiuwen_core::tools::task_support_from_tool_map` | `函数` | 任务supportfrom工具map。 | `crates/core/src/duplex_agent/protocol/mcp/foundation/tool/mcp/task/mcp_task_metadata.rs` | 0.1.0 |
| 898 | tools | `openjiuwen_core::tools::McpTaskSupportMode` | `枚举` | mcp任务support模式枚举。 | `crates/core/src/duplex_agent/protocol/mcp/foundation/tool/mcp/task/mcp_task_support_mode.rs` | 0.1.0 |
| 899 | tools | `openjiuwen_core::tools::register_task_support` | `函数` | 注册任务support。 | `crates/core/src/duplex_agent/protocol/mcp/foundation/tool/mcp/task/mcp_task_tool_cards.rs` | 0.1.0 |
| 900 | tools | `openjiuwen_core::tools::upgrade` | `函数` | upgrade。 | `crates/core/src/duplex_agent/protocol/mcp/foundation/tool/mcp/task/mcp_task_tool_cards.rs` | 0.1.0 |
| 901 | tools | `openjiuwen_core::tools::McpTaskClient` | `结构体` | mcp任务客户端结构体。 | `crates/core/src/tools/mcp/task/mcp_task_client.rs` | 0.1.0 |
| 902 | tools | `openjiuwen_core::tools::McpTaskClientCapabilities` | `trait` | mcp任务客户端capabilitiestrait。 | `crates/core/src/duplex_agent/protocol/mcp/foundation/tool/mcp/task/mcp_task_client_capabilities.rs` | 0.1.0 |
| 903 | tools | `openjiuwen_core::tools::McpTaskState` | `结构体` | mcp任务状态结构体。 | `crates/core/src/duplex_agent/protocol/mcp/foundation/tool/mcp/task/mcp_task_state.rs` | 0.1.0 |
| 904 | workflow | `openjiuwen_core::workflow::generate_workflow_key` | `函数` | generate工作流key。 | `crates/core/src/runner/runner.rs` | 0.1.0 |
| 905 | workflow | `openjiuwen_core::workflow::WorkflowCard` | `结构体` | 工作流卡片结构体。 | `crates/core/src/workflow/base.rs` | 0.1.0 |
| 906 | workflow | `openjiuwen_core::workflow::WorkflowChunkType` | `枚举` | 工作流chunk类型枚举。 | `crates/core/src/workflow/base.rs` | 0.1.0 |
| 907 | workflow | `openjiuwen_core::workflow::WorkflowExecutionState` | `枚举` | 工作流execution状态枚举。 | `crates/core/src/workflow/base.rs` | 0.1.0 |
| 908 | workflow | `openjiuwen_core::workflow::WorkflowOutput` | `结构体` | 工作流输出结构体。 | `crates/core/src/workflow/base.rs` | 0.1.0 |
| 909 | workflow | `openjiuwen_core::workflow::WORKFLOW_DRAWABLE` | `常量` | 工作流drawable常量。 | `crates/core/src/workflow/base.rs` | 0.1.0 |
| 910 | workflow | `openjiuwen_core::workflow::with_callbacks` | `函数` | withcallbacks。 | `crates/core/src/workflow/components/component.rs` | 0.1.0 |
| 911 | workflow | `openjiuwen_core::workflow::CallbackComponent` | `结构体` | 回调组件结构体。 | `crates/core/src/workflow/components/callback_comp.rs` | 0.1.0 |
| 912 | workflow | `openjiuwen_core::workflow::ComponentAbility` | `枚举` | 组件ability枚举。 | `crates/core/src/graph/io.rs` | 0.1.0 |
| 913 | workflow | `openjiuwen_core::workflow::ComponentComposable` | `trait` | 组件composabletrait。 | `crates/core/src/workflow/components/component.rs` | 0.1.0 |
| 914 | workflow | `openjiuwen_core::workflow::ComponentConfig` | `结构体` | 组件配置结构体。 | `crates/core/src/workflow/components/base.rs` | 0.1.0 |
| 915 | workflow | `openjiuwen_core::workflow::ComponentExecutable` | `trait` | 组件executabletrait。 | `crates/core/src/workflow/components/component.rs` | 0.1.0 |
| 916 | workflow | `openjiuwen_core::workflow::ComponentHooks` | `trait` | 组件hookstrait。 | `crates/core/src/workflow/components/component.rs` | 0.1.0 |
| 917 | workflow | `openjiuwen_core::workflow::ComponentState` | `结构体` | 组件状态结构体。 | `crates/core/src/workflow/components/base.rs` | 0.1.0 |
| 918 | workflow | `openjiuwen_core::workflow::NoComponentHooks` | `结构体` | no组件hooks结构体。 | `crates/core/src/workflow/components/component.rs` | 0.1.0 |
| 919 | workflow | `openjiuwen_core::workflow::WorkflowComponent` | `trait` | 工作流组件trait。 | `crates/core/src/workflow/components/component.rs` | 0.1.0 |
| 920 | workflow | `openjiuwen_core::workflow::WorkflowComponentMetadata` | `结构体` | 工作流组件metadata结构体。 | `crates/core/src/workflow/components/base.rs` | 0.1.0 |
| 921 | workflow | `openjiuwen_core::workflow::WorkflowNodeBody` | `trait` | 工作流节点bodytrait。 | `crates/core/src/workflow/components/callback_comp.rs` | 0.1.0 |
| 922 | workflow | `openjiuwen_core::workflow::AlwaysTrue` | `结构体` | alwaystrue结构体。 | `crates/core/src/workflow/components/condition/condition.rs` | 0.1.0 |
| 923 | workflow | `openjiuwen_core::workflow::ArrayCondition` | `结构体` | arraycondition结构体。 | `crates/core/src/workflow/components/condition/array.rs` | 0.1.0 |
| 924 | workflow | `openjiuwen_core::workflow::Condition` | `trait` | conditiontrait。 | `crates/core/src/workflow/components/condition/condition.rs` | 0.1.0 |
| 925 | workflow | `openjiuwen_core::workflow::ExpressionCondition` | `结构体` | expressioncondition结构体。 | `crates/core/src/workflow/components/condition/expression.rs` | 0.1.0 |
| 926 | workflow | `openjiuwen_core::workflow::FuncCondition` | `结构体` | funccondition结构体。 | `crates/core/src/workflow/components/condition/condition.rs` | 0.1.0 |
| 927 | workflow | `openjiuwen_core::workflow::NumberCondition` | `结构体` | numbercondition结构体。 | `crates/core/src/workflow/components/condition/number.rs` | 0.1.0 |
| 928 | workflow | `openjiuwen_core::workflow::Branch` | `结构体` | branch结构体。 | `crates/core/src/workflow/components/flow/branch_router.rs` | 0.1.0 |
| 929 | workflow | `openjiuwen_core::workflow::BranchComponent` | `结构体` | branch组件结构体。 | `crates/core/src/workflow/components/flow/branch_comp.rs` | 0.1.0 |
| 930 | workflow | `openjiuwen_core::workflow::BranchCondition` | `枚举` | branchcondition枚举。 | `crates/core/src/workflow/components/flow/branch_router.rs` | 0.1.0 |
| 931 | workflow | `openjiuwen_core::workflow::BranchRouter` | `结构体` | branchrouter结构体。 | `crates/core/src/workflow/components/flow/branch_router.rs` | 0.1.0 |
| 932 | workflow | `openjiuwen_core::workflow::BranchTarget` | `枚举` | branchtarget枚举。 | `crates/core/src/workflow/components/flow/branch_router.rs` | 0.1.0 |
| 933 | workflow | `openjiuwen_core::workflow::End` | `结构体` | end结构体。 | `crates/core/src/workflow/components/flow/end_comp.rs` | 0.1.0 |
| 934 | workflow | `openjiuwen_core::workflow::EndConfig` | `结构体` | end配置结构体。 | `crates/core/src/workflow/components/flow/end_comp.rs` | 0.1.0 |
| 935 | workflow | `openjiuwen_core::workflow::Start` | `结构体` | start结构体。 | `crates/core/src/workflow/components/flow/start_comp.rs` | 0.1.0 |
| 936 | workflow | `openjiuwen_core::workflow::FieldInfo` | `结构体` | fieldinfo结构体。 | `crates/core/src/workflow/components/llm/questioner_comp.rs` | 0.1.0 |
| 937 | workflow | `openjiuwen_core::workflow::IntentDetectionCompConfig` | `结构体` | intentdetectioncomp配置结构体。 | `crates/core/src/workflow/components/llm/intent_detection_comp.rs` | 0.1.0 |
| 938 | workflow | `openjiuwen_core::workflow::IntentDetectionComponent` | `结构体` | intentdetection组件结构体。 | `crates/core/src/workflow/components/llm/intent_detection_comp.rs` | 0.1.0 |
| 939 | workflow | `openjiuwen_core::workflow::LLMCompConfig` | `结构体` | llmcomp配置结构体。 | `crates/core/src/workflow/components/llm/llm_comp.rs` | 0.1.0 |
| 940 | workflow | `openjiuwen_core::workflow::LLMComponent` | `结构体` | llm组件结构体。 | `crates/core/src/workflow/components/llm/llm_comp.rs` | 0.1.0 |
| 941 | workflow | `openjiuwen_core::workflow::QuestionerComponent` | `结构体` | questioner组件结构体。 | `crates/core/src/workflow/components/llm/questioner_comp.rs` | 0.1.0 |
| 942 | workflow | `openjiuwen_core::workflow::QuestionerConfig` | `结构体` | questioner配置结构体。 | `crates/core/src/workflow/components/llm/questioner_comp.rs` | 0.1.0 |
| 943 | workflow | `openjiuwen_core::workflow::ComponentKBConfig` | `结构体` | 组件kb配置结构体。 | `crates/core/src/workflow/components/resource/knowledge_retrieval_comp.rs` | 0.1.0 |
| 944 | workflow | `openjiuwen_core::workflow::KnowledgeRetrievalCompConfig` | `结构体` | knowledgeretrievalcomp配置结构体。 | `crates/core/src/workflow/components/resource/knowledge_retrieval_comp.rs` | 0.1.0 |
| 945 | workflow | `openjiuwen_core::workflow::KnowledgeRetrievalComponent` | `结构体` | knowledgeretrieval组件结构体。 | `crates/core/src/workflow/components/resource/knowledge_retrieval_comp.rs` | 0.1.0 |
| 946 | workflow | `openjiuwen_core::workflow::HTTPRequestComponent` | `结构体` | http请求组件结构体。 | `crates/core/src/workflow/components/tool/http/http_request_component.rs` | 0.1.0 |
| 947 | workflow | `openjiuwen_core::workflow::HttpAdvancedOptionsConfig` | `结构体` | httpadvancedoptions配置结构体。 | `crates/core/src/workflow/components/tool/http/http_request_component.rs` | 0.1.0 |
| 948 | workflow | `openjiuwen_core::workflow::HttpAuthConfig` | `结构体` | httpauth配置结构体。 | `crates/core/src/workflow/components/tool/http/http_request_component.rs` | 0.1.0 |
| 949 | workflow | `openjiuwen_core::workflow::HttpAuthType` | `枚举` | httpauth类型枚举。 | `crates/core/src/workflow/components/tool/http/http_request_component.rs` | 0.1.0 |
| 950 | workflow | `openjiuwen_core::workflow::HttpComponentConfig` | `结构体` | http组件配置结构体。 | `crates/core/src/workflow/components/tool/http/http_request_component.rs` | 0.1.0 |
| 951 | workflow | `openjiuwen_core::workflow::HttpContentType` | `枚举` | httpcontent类型枚举。 | `crates/core/src/workflow/components/tool/http/http_request_component.rs` | 0.1.0 |
| 952 | workflow | `openjiuwen_core::workflow::HttpRateLimitConfig` | `结构体` | httpratelimit配置结构体。 | `crates/core/src/workflow/components/tool/http/http_request_component.rs` | 0.1.0 |
| 953 | workflow | `openjiuwen_core::workflow::HttpRequestBodyConfig` | `结构体` | http请求body配置结构体。 | `crates/core/src/workflow/components/tool/http/http_request_component.rs` | 0.1.0 |
| 954 | workflow | `openjiuwen_core::workflow::HttpRequestParamConfig` | `结构体` | http请求param配置结构体。 | `crates/core/src/workflow/components/tool/http/http_request_component.rs` | 0.1.0 |
| 955 | workflow | `openjiuwen_core::workflow::HttpResponseFormat` | `枚举` | http响应format枚举。 | `crates/core/src/workflow/components/tool/http/http_request_component.rs` | 0.1.0 |
| 956 | workflow | `openjiuwen_core::workflow::HttpResponseHandlingConfig` | `结构体` | http响应handling配置结构体。 | `crates/core/src/workflow/components/tool/http/http_request_component.rs` | 0.1.0 |
| 957 | workflow | `openjiuwen_core::workflow::HttpRetryConfig` | `结构体` | httpretry配置结构体。 | `crates/core/src/workflow/components/tool/http/http_request_component.rs` | 0.1.0 |
| 958 | workflow | `openjiuwen_core::workflow::ToolComponent` | `结构体` | 工具组件结构体。 | `crates/core/src/workflow/components/tool/tool_comp.rs` | 0.1.0 |
| 959 | workflow | `openjiuwen_core::workflow::ToolComponentConfig` | `结构体` | 工具组件配置结构体。 | `crates/core/src/workflow/components/tool/tool_comp.rs` | 0.1.0 |
| 960 | workflow | `openjiuwen_core::workflow::CompIOConfig` | `结构体` | compio配置结构体。 | `crates/core/src/graph/io.rs` | 0.1.0 |
| 961 | workflow | `openjiuwen_core::workflow::ExceptionConfig` | `结构体` | exception配置结构体。 | `crates/core/src/graph/io.rs` | 0.1.0 |
| 962 | workflow | `openjiuwen_core::workflow::NodeSpec` | `结构体` | 节点spec结构体。 | `crates/core/src/graph/io.rs` | 0.1.0 |
| 963 | workflow | `openjiuwen_core::workflow::WorkflowConfig` | `结构体` | 工作流配置结构体。 | `crates/core/src/workflow/config.rs` | 0.1.0 |
| 964 | workflow | `openjiuwen_core::workflow::WorkflowSpec` | `结构体` | 工作流spec结构体。 | `crates/core/src/workflow/config.rs` | 0.1.0 |
| 965 | workflow | `openjiuwen_core::workflow::auto_complete_abilities` | `函数` | autocompleteabilities。 | `crates/core/src/workflow/engine.rs` | 0.1.0 |
| 966 | workflow | `openjiuwen_core::workflow::build_edge_topology` | `函数` | 创建边topology。 | `crates/core/src/workflow/engine.rs` | 0.1.0 |
| 967 | workflow | `openjiuwen_core::workflow::complete_stream_source_groups` | `函数` | Python _complete_stream_source_groups — **★ 漏掉就流式挂死** (skip it and every streaming consumer deadlocks waiting for its declared sources). Builds spec.stream_sour | `crates/core/src/workflow/engine.rs` | 0.1.0 |
| 968 | workflow | `openjiuwen_core::workflow::validate_comp_ability` | `函数` | 校验compability。 | `crates/core/src/workflow/engine.rs` | 0.1.0 |
| 969 | workflow | `openjiuwen_core::workflow::validate_comp_id` | `函数` | 校验compid。 | `crates/core/src/workflow/engine.rs` | 0.1.0 |
| 970 | workflow | `openjiuwen_core::workflow::validate_edge` | `函数` | 校验边。 | `crates/core/src/workflow/engine.rs` | 0.1.0 |
| 971 | workflow | `openjiuwen_core::workflow::validate_edge_nodes` | `函数` | 校验边nodes。 | `crates/core/src/workflow/engine.rs` | 0.1.0 |
| 972 | workflow | `openjiuwen_core::workflow::validate_schemas` | `函数` | 校验schemas。 | `crates/core/src/workflow/engine.rs` | 0.1.0 |
| 973 | workflow | `openjiuwen_core::workflow::AddWorkflowCompArgs` | `结构体` | 添加工作流compargs结构体。 | `crates/core/src/workflow/engine.rs` | 0.1.0 |
| 974 | workflow | `openjiuwen_core::workflow::BarrierGroupResolver` | `trait` | barriergroupresolvertrait。 | `crates/core/src/workflow/engine.rs` | 0.1.0 |
| 975 | workflow | `openjiuwen_core::workflow::BaseWorkflow` | `结构体` | The workflow engine state (Python BaseWorkflow, _workflow.py:144): the graph + the config/spec + the stream-actor registry, mutated **incrementally** — every co | `crates/core/src/workflow/engine.rs` | 0.1.0 |
| 976 | workflow | `openjiuwen_core::workflow::ConnectionType` | `枚举` | connection类型枚举。 | `crates/core/src/workflow/engine.rs` | 0.1.0 |
| 977 | workflow | `openjiuwen_core::workflow::EdgeTopology` | `结构体` | 边topology结构体。 | `crates/core/src/workflow/engine.rs` | 0.1.0 |
| 978 | workflow | `openjiuwen_core::workflow::IdentityResolver` | `结构体` | identityresolver结构体。 | `crates/core/src/workflow/engine.rs` | 0.1.0 |
| 979 | workflow | `openjiuwen_core::workflow::LoopNodes` | `trait` | loopnodestrait。 | `crates/core/src/workflow/engine.rs` | 0.1.0 |
| 980 | workflow | `openjiuwen_core::workflow::NoLoopNodes` | `结构体` | noloopnodes结构体。 | `crates/core/src/workflow/engine.rs` | 0.1.0 |
| 981 | workflow | `openjiuwen_core::workflow::Workflow` | `结构体` | A directed graph of components that process data (Python Workflow, workflow.py:98). Construction is **incremental dual-write** (增量双写): every call below writes b | `crates/core/src/workflow/Workflow.rs` | 0.1.0 |
| 982 | workflow | `openjiuwen_core::workflow::WorkflowChunk` | `trait` | 工作流chunktrait。 | `crates/core/src/session/stream.rs` | 0.1.0 |
| 983 | workflow | `openjiuwen_core::workflow::ExpandSubgraph` | `枚举` | expandsubgraph枚举。 | `crates/core/src/workflow/visualization/mermaid.rs` | 0.1.0 |
| 984 | agents | `openjiuwen_core::agents::BaseAgent` | `trait` | base智能体trait。 | `crates/core/src/agent_base/base_agent.rs` | 0.1.0 |
| 985 | agents | `openjiuwen_core::agents::ReActAgentMemoryRail` | `结构体` | ReAct智能体记忆rail结构体。 | `crates/core/src/agent_base/rail/builtin/react_agent_memory_rail.rs` | 0.1.0 |
| 986 | agents | `openjiuwen_core::agents::ControllerType` | `枚举` | controller类型枚举。 | `crates/core/src/common/constants.rs` | 0.1.0 |
| 987 | agents | `openjiuwen_core::agents::TaskType` | `枚举` | 任务类型枚举。 | `crates/core/src/common/constants.rs` | 0.1.0 |
| 988 | agents | `openjiuwen_core::agents::ReActAgent` | `结构体` | ReAct智能体结构体。 | `crates/core/src/react_agent/react_agent.rs` | 0.1.0 |
| 989 | agents | `openjiuwen_core::agents::ReactTaskExecutor` | `结构体` | Built-in default task executor that runs a ReAct loop. 需要同时启用 react_agent 和 controller feature；独立调用 [ReActAgent] 不需要此适配器或 Controller 运行时。 | `crates/core/src/react_agent/react_task_executor.rs` | 0.1.0 |
| 990 | agents | `openjiuwen_core::agents::AbilityManager` | `trait` | ability管理器trait。 | `crates/core/src/agent_base/ability.rs` | 0.1.0 |
| 991 | agents | `openjiuwen_core::agents::BaseAbilityManager` | `结构体` | baseability管理器结构体。 | `crates/core/src/agent_base/ability.rs` | 0.1.0 |
| 992 | agents | `openjiuwen_core::agents::AgentCard` | `结构体` | 智能体卡片结构体。 | `crates/core/src/agent_base/agent_card.rs` | 0.1.0 |
| 993 | agents | `openjiuwen_core::agents::MemoryRail` | `结构体` | 一个 rail 绑定一组固定 user/scope/session，并与它注册的工具共享 provider。 | `crates/core/src/agent_base/rail/builtin/memory_rail.rs` | 0.1.0 |
| 994 | agents | `openjiuwen_core::agents::ReActConfig` | `结构体` | ReAct配置结构体。 | `crates/core/src/agent_base/react_config.rs` | 0.1.0 |
| 995 | agents | `openjiuwen_core::agents::ReActAgentConfig` | `类型别名` | ReAct智能体配置类型别名。 | `crates/core/src/agents.rs` | 0.1.0 |
| 996 | agents | `openjiuwen_core::agents::normalize_python_like_json` | `函数` | normalizepythonlikejson。 | `crates/core/src/agent_base/ability.rs` | 0.1.0 |
| 997 | agents | `openjiuwen_core::agents::parse_tool_args` | `函数` | 解析工具args。 | `crates/core/src/agent_base/ability.rs` | 0.1.0 |
| 998 | agents | `openjiuwen_core::agents::Ability` | `枚举` | ability枚举。 | `crates/core/src/agent_base/ability.rs` | 0.1.0 |
| 999 | agents | `openjiuwen_core::agents::AbilityExecutionError` | `结构体` | abilityexecution错误结构体。 | `crates/core/src/agent_base/ability_execution_error.rs` | 0.1.0 |
| 1000 | agents | `openjiuwen_core::agents::AgentCallback` | `trait` | 智能体回调trait。 | `crates/core/src/agent_base/agent_callback_manager.rs` | 0.1.0 |
| 1001 | agents | `openjiuwen_core::agents::AgentCallbackManager` | `结构体` | 智能体回调管理器结构体。 | `crates/core/src/agent_base/agent_callback_manager.rs` | 0.1.0 |
| 1002 | agents | `openjiuwen_core::agents::AgentResult` | `结构体` | 智能体结果结构体。 | `crates/core/src/agent_base/agent_card.rs` | 0.1.0 |
| 1003 | agents | `openjiuwen_core::agents::Artifact` | `结构体` | artifact结构体。 | `crates/core/src/agent_base/agent_card.rs` | 0.1.0 |
| 1004 | agents | `openjiuwen_core::agents::Part` | `结构体` | part结构体。 | `crates/core/src/agent_base/agent_card.rs` | 0.1.0 |
| 1005 | agents | `openjiuwen_core::agents::InterruptRequest` | `结构体` | interrupt请求结构体。 | `crates/core/src/agent_base/interrupt.rs` | 0.1.0 |
| 1006 | agents | `openjiuwen_core::agents::ToolCallInterruptRequest` | `结构体` | 工具callinterrupt请求结构体。 | `crates/core/src/agent_base/interrupt.rs` | 0.1.0 |
| 1007 | agents | `openjiuwen_core::agents::ToolInterruptEntry` | `结构体` | 工具interruptentry结构体。 | `crates/core/src/agent_base/interrupt.rs` | 0.1.0 |
| 1008 | agents | `openjiuwen_core::agents::ToolInterruptError` | `结构体` | 工具interrupt错误结构体。 | `crates/core/src/agent_base/interrupt.rs` | 0.1.0 |
| 1009 | agents | `openjiuwen_core::agents::ToolInterruptionState` | `结构体` | 工具interruption状态结构体。 | `crates/core/src/agent_base/interrupt.rs` | 0.1.0 |
| 1010 | agents | `openjiuwen_core::agents::PromptMode` | `枚举` | 提示词模式枚举。 | `crates/core/src/agent_base/prompt_builder.rs` | 0.1.0 |
| 1011 | agents | `openjiuwen_core::agents::PromptSection` | `结构体` | 提示词section结构体。 | `crates/core/src/agent_base/prompt_builder.rs` | 0.1.0 |
| 1012 | agents | `openjiuwen_core::agents::SystemPromptBuilder` | `结构体` | system提示词构建器结构体。 | `crates/core/src/agent_base/prompt_builder.rs` | 0.1.0 |
| 1013 | agents | `openjiuwen_core::agents::ControllerAgent` | `结构体` | controller智能体结构体。 | `crates/core/src/controller_agent/controller_agent.rs` | 0.1.0 |
| 1014 | agents | `openjiuwen_core::agents::apply_model_call_force_finish` | `函数` | apply模型callforcefinish。 | `crates/core/src/agent_base/rail_writeback.rs` | 0.1.0 |
| 1015 | agents | `openjiuwen_core::agents::apply_pending_extra` | `函数` | applypendingextra。 | `crates/core/src/agent_base/rail_writeback.rs` | 0.1.0 |
| 1016 | agents | `openjiuwen_core::agents::apply_pending_inputs` | `函数` | applypendinginputs。 | `crates/core/src/agent_base/rail_writeback.rs` | 0.1.0 |
| 1017 | agents | `openjiuwen_core::agents::call_id_from_inputs` | `函数` | callidfrominputs。 | `crates/core/src/agent_base/rail_writeback.rs` | 0.1.0 |
| 1018 | agents | `openjiuwen_core::agents::stash_context_messages` | `函数` | stash上下文messages。 | `crates/core/src/agent_base/rail_writeback.rs` | 0.1.0 |
| 1019 | agents | `openjiuwen_core::agents::stash_extra` | `函数` | stashextra。 | `crates/core/src/agent_base/rail_writeback.rs` | 0.1.0 |
| 1020 | agents | `openjiuwen_core::agents::stash_for_call` | `函数` | stashforcall。 | `crates/core/src/agent_base/rail_writeback.rs` | 0.1.0 |
| 1021 | agents | `openjiuwen_core::agents::stash_inputs` | `函数` | stashinputs。 | `crates/core/src/agent_base/rail_writeback.rs` | 0.1.0 |
| 1022 | agents | `openjiuwen_core::agents::stash_model_call_force_finish` | `函数` | stash模型callforcefinish。 | `crates/core/src/agent_base/rail_writeback.rs` | 0.1.0 |
| 1023 | agents | `openjiuwen_core::agents::take_parent_force_finish` | `函数` | takeparentforcefinish。 | `crates/core/src/agent_base/rail_writeback.rs` | 0.1.0 |
| 1024 | agents | `openjiuwen_core::agents::RailWriteback` | `结构体` | railwriteback结构体。 | `crates/core/src/agent_base/rail_writeback.rs` | 0.1.0 |
| 1025 | agents | `openjiuwen_core::agents::fire_rail_event` | `函数` | firerail事件。 | `crates/core/src/agent_base/rail/agent_rail.rs` | 0.1.0 |
| 1026 | agents | `openjiuwen_core::agents::AgentCallbackContext` | `结构体` | 智能体回调上下文结构体。 | `crates/core/src/agent_base/rail/agent_callback_context.rs` | 0.1.0 |
| 1027 | agents | `openjiuwen_core::agents::AgentCallbackEvent` | `枚举` | 智能体回调事件枚举。 | `crates/core/src/agent_base/rail/agent_callback_event.rs` | 0.1.0 |
| 1028 | agents | `openjiuwen_core::agents::AgentCallbackFirer` | `trait` | 智能体回调firertrait。 | `crates/core/src/agent_base/rail/agent_callback_firer.rs` | 0.1.0 |
| 1029 | agents | `openjiuwen_core::agents::AgentRail` | `trait` | 智能体railtrait。 | `crates/core/src/agent_base/rail/agent_rail.rs` | 0.1.0 |
| 1030 | agents | `openjiuwen_core::agents::AgentRef` | `trait` | 智能体reftrait。 | `crates/core/src/agent_base/rail/agent_ref.rs` | 0.1.0 |
| 1031 | agents | `openjiuwen_core::agents::ForceFinishRequest` | `结构体` | forcefinish请求结构体。 | `crates/core/src/agent_base/rail/rail_directives.rs` | 0.1.0 |
| 1032 | agents | `openjiuwen_core::agents::InvocationContext` | `结构体` | invocation上下文结构体。 | `crates/core/src/agent_base/rail/agent_callback_context.rs` | 0.1.0 |
| 1033 | agents | `openjiuwen_core::agents::InvokeInputs` | `结构体` | invokeinputs结构体。 | `crates/core/src/agent_base/rail/event_inputs.rs` | 0.1.0 |
| 1034 | agents | `openjiuwen_core::agents::ModelCallInputs` | `结构体` | 模型callinputs结构体。 | `crates/core/src/agent_base/rail/event_inputs.rs` | 0.1.0 |
| 1035 | agents | `openjiuwen_core::agents::RailError` | `结构体` | rail错误结构体。 | `crates/core/src/agent_base/rail/rail_executor.rs` | 0.1.0 |
| 1036 | agents | `openjiuwen_core::agents::RailExecutor` | `结构体` | rail执行器结构体。 | `crates/core/src/agent_base/rail/rail_executor.rs` | 0.1.0 |
| 1037 | agents | `openjiuwen_core::agents::RailOutcome` | `枚举` | railoutcome枚举。 | `crates/core/src/agent_base/rail/rail_executor.rs` | 0.1.0 |
| 1038 | agents | `openjiuwen_core::agents::RetryRequest` | `结构体` | retry请求结构体。 | `crates/core/src/agent_base/rail/rail_directives.rs` | 0.1.0 |
| 1039 | agents | `openjiuwen_core::agents::SessionRef` | `trait` | 会话reftrait。 | `crates/core/src/session/session_ref.rs` | 0.1.0 |
| 1040 | agents | `openjiuwen_core::agents::ToolCallInputs` | `结构体` | 工具callinputs结构体。 | `crates/core/src/agent_base/rail/event_inputs.rs` | 0.1.0 |
| 1041 | agents | `openjiuwen_core::agents::ToolCallInputsWithMeta` | `结构体` | 工具callinputswithmeta结构体。 | `crates/core/src/agent_base/rail/tool_call_inputs_with_meta.rs` | 0.1.0 |
| 1042 | agents | `openjiuwen_core::agents::GitHubTree` | `结构体` | githubtree结构体。 | `crates/core/src/skills/github_tree.rs` | 0.1.0 |
| 1043 | agents | `openjiuwen_core::agents::Skill` | `结构体` | skill结构体。 | `crates/core/src/skills/Skill.rs` | 0.1.0 |
| 1044 | agents | `openjiuwen_core::agents::SkillManager` | `结构体` | skill管理器结构体。 | `crates/core/src/skills/skill_manager.rs` | 0.1.0 |
| 1045 | agents | `openjiuwen_core::agents::SkillUtil` | `结构体` | skillutil结构体。 | `crates/core/src/skills/skill_util.rs` | 0.1.0 |
| 1046 | agents | `openjiuwen_core::agents::runtime` | `函数` | /// 团队的运行时（Python self.runtime）。 | `crates/core/src/multi_agent/team.rs` | 0.1.0 |
| 1047 | agents | `openjiuwen_core::agents::get_controller_agent` | `函数` | 获取controller智能体。 | `crates/core/src/controller_agent/agent_registry.rs` | 0.1.0 |
| 1048 | agents | `openjiuwen_core::agents::register_controller_agent` | `函数` | 注册controller智能体。 | `crates/core/src/controller_agent/agent_registry.rs` | 0.1.0 |
| 1049 | agents | `openjiuwen_core::agents::remove_controller_agent` | `函数` | 移除controller智能体。 | `crates/core/src/controller_agent/agent_registry.rs` | 0.1.0 |
