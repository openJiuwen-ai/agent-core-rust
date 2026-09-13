// MCP client 体系数据：client 协议 / 实现 / 工厂 / task / server 配置与资源
// 条目字段说明见 index.html 顶部数据模型注释。
const DOC_MCP = [
{
    id: 'type-mcp-tool-card',
    module: '外部数据结构',
    name: 'McpToolCard（MCP 工具卡）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/foundation/tool/mcp/mcp_tool_card.rs:18',
    summary: 'MCP 工具元数据卡：MCP client list_tools() 返回的原始卡片，携带 server_name / server_id 路由信息。',
    detail: 'MCP 工具元数据卡：MCP client 的 list_tools() 返回的原始卡片——McpClient trait 契约的返回类型就是 Vec<McpToolCard>，'
      + '五个内置实现（stdio / streamable_http / sse / openapi / playwright）都返回它（OpenApiClient 是从 spec 动态构建），'
      + '与注册表里的 ToolCard 是两条独立线路。\n\n'
      + '结构对比（与 ToolCard 的差异）：\n'
      + '1. ToolCard 的身份字段封装在 base: BaseCard 子结构里（serde(flatten) 序列化时平铺到 JSON 顶层），另带 properties 附加属性；\n'
      + '2. McpToolCard 不内嵌 BaseCard——id / name / description / input_params 等 6 个字段直接在结构体顶层平铺，与 BaseCard 无任何类型关联；多出 server_name / server_id 两个路由字段，且没有 properties；\n'
      + '3. 语义差异：tool_info() 的 name 为空时，McpToolCard 回退空串（卡片的 name 即工具名，无语义上的 id 回退），ToolCard 回退 id。\n\n'
      + '路由信息：\n'
      + '1. server_name = MCP server 名，server_id = server 标识（client 的 list_tools 从 config.server_id 回填，宿主按 server 路由）；\n'
      + '2. id 为复合 id serverId.serverName.toolName（ToolMgr 注册时设置，刚列出的卡片为空）；\n'
      + '3. id / server_id 为空时序列化跳过该 key。\n\n'
      + 'tool_info() 生成 McpToolInfo（带 server_name 的 function 描述）。',
    detailLinks: { ToolCard: 'type-tool-card', BaseCard: 'type-base-card', McpToolInfo: { id: 'type-tool-info', def: 'McpToolInfo' }, McpClient: 'type-mcp-client', stdio: { id: 'type-mcp-client-impls', def: 'StdioMcpClient' }, streamable_http: { id: 'type-mcp-client-impls', def: 'StreamableHttpMcpClient' }, sse: { id: 'type-mcp-client-impls', def: 'SseClient' }, openapi: { id: 'type-mcp-client-impls', def: 'OpenApiClient' }, playwright: { id: 'type-mcp-client-impls', def: 'PlaywrightClient' }, OpenApiClient: { id: 'type-mcp-client-impls', def: 'OpenApiClient' } },
    request: [],
    response: [],
    fields: [
      { name: 'id', type: 'String', desc: '复合工具 id：serverId.serverName.toolName（注册时设置，刚列出为空；空则序列化跳过）；继承自 BaseCard 的标识字段' },
      { name: 'name', type: 'String', desc: '工具名；BaseCard 字段' },
      { name: 'description', type: 'String', desc: '工具描述；BaseCard 字段' },
      { name: 'input_params', type: 'serde_json::Value', desc: '参数 JSON Schema；ToolCard 字段' },
      { name: 'server_id', type: 'String', desc: 'server 标识（client list_tools 从 config.server_id 回填；空则序列化跳过）；MCP 特有' },
      { name: 'server_name', type: 'String', desc: 'MCP server 名；MCP 特有' },
    ],
    methods: [
      { name: 'tool_info()', params: '无', returns: 'McpToolInfo', returnsLinks: { McpToolInfo: { id: 'type-tool-info', def: 'McpToolInfo' } }, desc: '生成 LLM 视角 function 描述（+server_name）；name 空回退空串' },
    ],
    java: {
      name: 'McpToolCard（类，extends ToolCard）',
      location: 'MCP client listTools() 返回值（JNI nativeListTools 路径）',
      def: 'openjiuwen_src/.../core/foundation/tool/mcp/McpToolCard.java:26',
      note: 'Java 侧继承 ToolCard（Java 类，无对应页面）；Rust 侧是不内嵌 BaseCard 的平铺独立 struct，字段一一对应。',
      noteLinks: { BaseCard: 'type-base-card' },
    },
  },

{
    id: 'type-mcp-tool',
    module: '外部接口',
    name: 'McpTool（MCP 工具实现）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/foundation/tool/mcp/mod.rs:278',
    summary: 'Tool trait 的 MCP 实现：包装 MCP client 的工具为标准 Tool，invoke 走 call_tool，不支持流式。',
    detail: 'McpTool 是 Tool trait 的 MCP 实现：把 MCP client 的工具包装成注册表可用的标准 Tool。\n\n'
      + '内部持有三个组件：\n'
      + '1. client：存活的 MCP client（invoke 最终走 call_tool）；\n'
      + '2. tool_card：注册表用的 ToolCard（复合 tool_id serverId.serverName.toolName 作 id，name / description / input_params 来自原始卡）；\n'
      + '3. mcp_card：原始 McpToolCard——flatten 后的 ToolCard 会丢掉 server_id / server_name，保留原卡供 duplex mcp.task 直连链路构建 AsyncMcpTool 包装（McpTaskToolCards::upgrade + requires_task_mode 需要正确的 server_id）。\n\n'
      + '执行语义：\n'
      + '1. invoke：input_params 非空时先 format_with_schema 校验/格式化入参，然后 client.call_tool(name, args)，返回 {"result": <text>}；失败报 ToolMcpExecutionError；\n'
      + '2. invoke_as_stream：不支持流式，返回 ToolStreamNotSupported；\n'
      + '3. as_mcp_tool()：返回 Some(self)——Tool trait 受控下转的 MCP 覆写点。',
    request: [],
    response: [],
    fields: [
      { name: 'client', type: 'Arc<dyn McpClient>', desc: '存活的 MCP client，invoke 走 call_tool' },
      { name: 'tool_card', type: 'ToolCard', link: 'type-tool-card', desc: '注册表身份卡（复合 tool_id 作 id）' },
      { name: 'mcp_card', type: 'McpToolCard', link: 'type-mcp-tool-card', desc: '原始 MCP 卡，保留 server_id / server_name' },
    ],
    methods: [
      { name: 'new(client, card, tool_id)', params: 'Arc<dyn McpClient>, McpToolCard, String', returns: 'Self', desc: '构造：ToolCard 以复合 tool_id 作 id，input_params 从原卡复制' },
      { name: 'client()', params: '无', returns: '&Arc<dyn McpClient>', desc: '取底层 MCP client' },
      { name: 'mcp_card()', params: '无', returns: '&McpToolCard', desc: '取原始 MCP 卡' },
      { name: 'card()', params: '无', returns: '&ToolCard', desc: 'Tool trait 实现：返回注册表身份卡' },
      { name: 'invoke(inputs)', params: 'serde_json::Value', returns: 'Result<serde_json::Value, BaseError>', desc: 'schema 校验后 call_tool，返回 {"result": <text>}；失败报 ToolMcpExecutionError' },
      { name: 'invoke_as_stream(inputs)', params: 'serde_json::Value', returns: 'Vec<Result<serde_json::Value, BaseError>>', desc: '不支持流式，返回 ToolStreamNotSupported' },
      { name: 'as_mcp_tool()', params: '无', returns: 'Option<&McpTool>', desc: '受控下转覆写：Some(self)' },
    ],
    java: {
      name: 'McpTool（类，extends Tool）',
      location: 'ToolMgr 注册 MCP 工具时包装',
      def: 'openjiuwen_src/.../core/foundation/tool/mcp/McpTool.java:20',
      note: '两侧结构一致：持有 client + 注册表卡 + 原始 McpToolCard；invoke 语义相同（schema 校验 + call_tool + {"result"}）。',
    },
  },

{
    id: 'type-async-mcp-tool',
    module: '内部类',
    name: 'AsyncMcpTool（task-capable MCP 工具）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/duplexagent/async_tasks/tool/async_mcp_tool.rs:124',
    summary: 'Tool trait 的 MCP 异步扩展实现：task 模式与直连双分支 + schema 校验 + 结果归一 + response_meta 回灌。',
    detail: 'AsyncMcpTool 是 Tool trait 的 task-capable MCP 实现（McpTool 的 duplex 扩展）：同一工具可按 task 模式（step-wise task RPC）或直连模式（tools/call）执行。\n\n'
      + '内部四个组件：\n'
      + '1. card：McpTaskToolCard 扩展卡（携带 execution.taskSupport：required / optional / forbidden）；\n'
      + '2. tool_card：LLM / 注册表视角的 ToolCard；\n'
      + '3. client：基础 MCP client 视图（直连 tools/call）；\n'
      + '4. task_client：task 能力视图（step-wise task RPC）。同一 client 的两个 trait 视图，构造时 require_capabilities 校验 task 能力。\n\n'
      + 'invoke_with_kwargs 流程：\n'
      + '1. schema 校验/格式化入参（format_with_schema_full + skip_validate + skip_none_value 的 remove_none_values）；\n'
      + '2. requires_task_mode 分支：force_mcp_tasks 或 card.task_support=required → task 模式（占位 pending-N 任务 id、McpAsyncTaskContext、bind_delegation_bridge_if_needed）；否则直连 call_tool_with_meta；\n'
      + '3. 结果经 result_mapper 归一（tool_name / text / content / structured_content / is_error / _meta）→ normalizer；\n'
      + '4. response_meta 经 drain_into_sink 回灌 kwargs 的共享 sink map。\n\n'
      + 'Tool trait 实现：invoke 走 invoke_with_kwargs(默认 kwargs)（无 task 配置 = 直连）；invoke_as_stream 不支持（ToolStreamNotSupported）；as_async_mcp_tool() 返回 Some(self)。',
    detailLinks: { McpTaskToolCard: 'type-mcp-task-tool-card', McpClient: 'type-mcp-client', McpTaskClientCapabilities: 'type-mcp-task-client-capabilities', ToolCard: 'type-tool-card', McpAsyncTaskContext: 'type-mcp-async-task-context' },
    request: [],
    response: [],
    fields: [
      { name: 'card', type: 'McpTaskToolCard', link: 'type-mcp-task-tool-card', desc: '扩展卡（携带 task_support）' },
      { name: 'tool_card', type: 'ToolCard', link: 'type-tool-card', desc: 'LLM / 注册表视角卡' },
      { name: 'client', type: 'Arc<dyn McpClient>', typeLinks: { McpClient: 'type-mcp-client' }, desc: '基础 client 视图（直连 tools/call）' },
      { name: 'task_client', type: 'Arc<dyn McpTaskClientCapabilities>', typeLinks: { McpTaskClientCapabilities: 'type-mcp-task-client-capabilities' }, desc: 'task 能力视图（step-wise task RPC）' },
    ],
    methods: [
      { name: 'new(client, card, task_client)', params: 'Arc<dyn McpClient>, McpTaskToolCard, Option<Arc<dyn McpTaskClientCapabilities>>', paramsLinks: { McpClient: 'type-mcp-client', McpTaskToolCard: 'type-mcp-task-tool-card', McpTaskClientCapabilities: 'type-mcp-task-client-capabilities' }, returns: 'Result<Self, BaseError>', desc: '构造：require_capabilities 校验 task 能力；tool_id 取 card.base.id（空则 name）' },
      { name: 'client()', params: '无', returns: '&Arc<dyn McpClient>', returnsLinks: { McpClient: 'type-mcp-client' }, desc: '取基础 client 视图' },
      { name: 'task_client()', params: '无', returns: '&Arc<dyn McpTaskClientCapabilities>', returnsLinks: { McpTaskClientCapabilities: 'type-mcp-task-client-capabilities' }, desc: '取 task 能力视图' },
      { name: 'invoke_with_kwargs(inputs, kwargs)', params: 'Value, AsyncTaskKwargs', paramsLinks: { AsyncTaskKwargs: { id: 'type-async-mcp-tool', def: 'AsyncTaskKwargs' } }, returns: 'Result<Value, BaseError>', desc: '完整入口：task/直连分支 + 归一 + response_meta 回灌' },
      { name: 'card()', params: '无', returns: '&ToolCard', returnsLinks: { ToolCard: 'type-tool-card' }, desc: 'Tool trait 实现：返回注册表视角卡' },
      { name: 'invoke(inputs)', params: 'Value', returns: 'Result<Value, BaseError>', desc: 'Tool trait 实现：默认 kwargs = 直连模式' },
      { name: 'invoke_as_stream(inputs)', params: 'Value', returns: 'Vec<Result<Value, BaseError>>', desc: '不支持流式，返回 ToolStreamNotSupported' },
      { name: 'as_async_mcp_tool()', params: '无', returns: 'Option<&AsyncMcpTool>', desc: '受控下转覆写：Some(self)' },
    ],
    defs: [
      {
        name: 'AsyncTaskKwargs',
        path: 'duplexagent/async_tasks/tool/async_mcp_tool.rs:75',
        desc: 'invoke_with_kwargs 的类型化 kwargs：controller（DuplexController）/ sink（McpAsyncTaskResultSink）/ prompts（McpAsyncTaskPromptConfig）/ session（TaskScopedAgentSessionApi）/ request_meta / response_meta_sink（共享 Arc<Mutex<Map>>）/ timeout / force_mcp_tasks / skip_inputs_validate / skip_none_value（缺省 true）。',
        descLinks: { DuplexController: 'type-duplex-controller', McpAsyncTaskResultSink: 'type-mcp-async-task-result-sink', McpAsyncTaskPromptConfig: 'type-mcp-async-task-prompt-config', TaskScopedAgentSessionApi: 'type-task-scoped-agent-session-api' },
        codeLinks: { DuplexController: 'type-duplex-controller', McpAsyncTaskResultSink: 'type-mcp-async-task-result-sink', McpAsyncTaskPromptConfig: 'type-mcp-async-task-prompt-config', TaskScopedAgentSessionApi: 'type-task-scoped-agent-session-api' },
        code: 'pub struct AsyncTaskKwargs {\n    pub controller: Option<Arc<DuplexController>>,\n    pub sink: Option<Arc<dyn McpAsyncTaskResultSink>>,\n    pub prompts: Option<McpAsyncTaskPromptConfig>,\n    pub session: Option<Arc<TaskScopedAgentSessionApi>>,\n    pub request_meta: Option<Value>,\n    pub response_meta_sink: Option<Arc<Mutex<Map<String, Value>>>>,\n    pub timeout: Option<f32>,\n    pub force_mcp_tasks: bool,\n    pub skip_inputs_validate: bool,\n    pub skip_none_value: bool,   // 缺省 true\n}',
      },
    ],
    java: {
      name: 'AsyncMcpTool（类，extends McpTool）',
      location: 'duplex ability manager 的 mcp.task 直连链路',
      def: 'openjiuwen_extension/.../duplexagent/async/tool/AsyncMcpTool.java',
      note: '结构与执行语义一致：同一 client 的双视图、task/直连分支、归一化与 response_meta 回灌。',
    },
  },

{
    id: 'type-mcp-client',
    module: '外部接口',
    name: 'McpClient（MCP client 协议）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/foundation/tool/mcp/mod.rs:96',
    summary: '基础 MCP client trait：连接/断开、工具列举（McpToolCard）、工具调用（call_tool）、资源读写。',
    detail: 'McpClient 是基础 MCP client 协议 trait：连接管理、工具列举与调用、资源读写。\n\n'
      + '默认实现：get_tool_info 扫描 list_tools 找同名工具；list_resources 返回空；read_resource 返回不支持错误。\n\n'
      + '传输实现：五个内置实现（stdio / streamable_http / sse / openapi / playwright，见内置 MCP client 实现合集）；宿主可经 register_provider 注入 SDK override。\n\n'
      + 'Provider 注册表（模块函数）：register_provider / has_provider / create_client——注册表是 OnceLock 惰性初始化：第一次查表时由 provider_map 的初始化闭包硬编码 insert 五个内置 provider（不经过 register_provider），内置类型（stdio / streamable_http / sse / openapi / playwright）由此解析；register_provider 是独立的 override SPI（宿主覆盖/添加条目用，当前生产无调用方、JNI 桥也未暴露注册入口），未知类型报 ToolMcpClientNotSupported。\n\n'
      + '关系：McpTool.invoke 通过本 trait 的 call_tool 执行；list_tools 返回原始 McpToolCard（ToolMgr 再包装为 McpTool 注册）。',
    detailLinks: { create_client: 'fn-mcp-client-factory', register_provider: 'fn-mcp-register-provider', has_provider: 'fn-mcp-client-factory', McpTool: 'type-mcp-tool', McpToolCard: 'type-mcp-tool-card', ToolMcpClientNotSupported: 'type-status-code', stdio: { id: 'type-mcp-client-impls', def: 'StdioMcpClient' }, streamable_http: { id: 'type-mcp-client-impls', def: 'StreamableHttpMcpClient' }, sse: { id: 'type-mcp-client-impls', def: 'SseClient' }, openapi: { id: 'type-mcp-client-impls', def: 'OpenApiClient' }, playwright: { id: 'type-mcp-client-impls', def: 'PlaywrightClient' } },
    request: [],
    response: [],
    methods: [
      { name: 'connect(retry_times, timeout)', params: 'u32, f32', returns: 'Result<bool, BaseError>', desc: '连接 MCP server，成功返回 true' },
      { name: 'disconnect(timeout)', params: 'f32', returns: 'Result<bool, BaseError>', desc: '断开连接' },
      { name: 'list_tools(timeout)', params: 'f32', returns: 'Result<Vec<McpToolCard>, BaseError>', returnsLinks: { McpToolCard: 'type-mcp-tool-card' }, desc: '列举 server 暴露的全部工具（原始卡片）' },
      { name: 'call_tool(tool_name, arguments, timeout)', params: '&str, &serde_json::Value, f32', returns: 'Result<McpToolResult, BaseError>', returnsLinks: { McpToolResult: 'type-mcp-tool-result' }, desc: '按名调用工具，返回紧凑结果内容' },
      { name: 'get_tool_info(tool_name, timeout)', params: '&str, f32', returns: 'Result<Option<McpToolCard>, BaseError>', returnsLinks: { McpToolCard: 'type-mcp-tool-card' }, desc: '单工具信息；默认实现扫描 list_tools 找同名' },
      { name: 'list_resources(timeout)', params: 'f32', returns: 'Result<Vec<serde_json::Value>, BaseError>', desc: '列举资源；默认实现返回空' },
      { name: 'read_resource(uri, timeout)', params: '&str, f32', returns: 'Result<Vec<serde_json::Value>, BaseError>', desc: '按 URI 读资源；默认实现返回不支持' },
    ],
    java: {
      name: 'McpClient（interface）',
      location: 'McpTool / ToolMgr / ResourceMgr 的 MCP 资源链路',
      def: 'openjiuwen_src/.../core/foundation/tool/mcp/McpClient.java:17',
      note: '方法集对应；provider 注册表对应 McpClientFactory（Rust 显式注册替代 ServiceLoader 发现）。',
    },
  },

{
    id: 'type-mcp-tool-result',
    module: '内部数据结构',
    name: 'McpToolResult（MCP 工具紧凑结果）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/foundation/tool/mcp/mod.rs:74',
    summary: 'MCP 工具调用的紧凑结果表示（untagged 枚举）：Text 纯文本 / Other 已字符串化的非文本。',
    detail: 'MCP 工具调用的紧凑结果表示（untagged serde 枚举，JSON 上就是裸字符串）：\n'
      + '1. Text(String)：纯文本结果（最常见）；\n'
      + '2. Other(String)：非文本结果（图片占位、原始数据等），已经字符串化。\n\n'
      + 'into_string() 统一取出字符串——McpClient::call_tool 的返回值类型，McpTool.invoke 用它拼出 {"result": <text>}。',
    request: [],
    response: [],
    methods: [
      { name: 'into_string()', params: '无', returns: 'String', desc: '两个变体统一取字符串（Text / Other 都直接解出 s）' },
    ],
  },

{
    id: 'type-mcp-task-client-capabilities',
    module: '内部类',
    name: 'McpTaskClientCapabilities（task RPC 扩展）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/foundation/tool/mcp/task/mcp_task_client_capabilities.rs:20',
    summary: '可选 MCP client 扩展 trait：step-wise task RPC（create_task / get_task / submit / fetch_final_result）。',
    detail: '可选 MCP client 扩展 trait：step-wise task RPC。\n\n'
      + '上游 McpClient 不声明这些方法；duplex 扩展层消费本 trait 而不修改核心 client。实现者为 task-capable client（如驱动 task RPC 的 rust 包装）。\n\n'
      + 'AsyncMcpTool 持有一个本 trait 的视图（task_client），task 模式的分支全部经它执行：'
      + 'call_tool_with_meta 带 _meta 直调、create_task 建任务并返回初始状态、get_task 拉状态、submit_task_result 提交结果/elicitation 响应、fetch_final_result 取完成任务的最终 CallToolResult。',
    detailLinks: { McpClient: 'type-mcp-client', AsyncMcpTool: 'type-async-mcp-tool' },
    request: [],
    response: [],
    methods: [
      { name: 'call_tool_with_meta(tool_name, arguments, meta, timeout)', params: '&str, &serde_json::Value, Option<&serde_json::Value>, f32', returns: 'Result<serde_json::Value, BaseError>', desc: '带可选请求 _meta 调用工具（task-augmented tools/call）' },
      { name: 'create_task(tool_name, arguments, meta, timeout)', params: '&str, &serde_json::Value, Option<&serde_json::Value>, f32', returns: 'Result<McpTaskState, BaseError>', returnsLinks: { McpTaskState: 'type-mcp-task-state' }, desc: '创建任务，返回初始状态' },
      { name: 'get_task(task_id)', params: '&str', returns: 'Result<McpTaskState, BaseError>', returnsLinks: { McpTaskState: 'type-mcp-task-state' }, desc: '拉取任务当前状态（tasks/get）' },
      { name: 'submit_task_result(task_id, response_payload)', params: '&str, &serde_json::Value', returns: 'Result<McpTaskState, BaseError>', returnsLinks: { McpTaskState: 'type-mcp-task-state' }, desc: '提交任务结果 / elicitation 响应（tasks/update），返回更新后状态' },
      { name: 'fetch_final_result(task_id)', params: '&str', returns: 'Result<serde_json::Value, BaseError>', desc: '取完成任务的最终结果（tasks/result），调用方自行提取文本内容' },
    ],
    java: {
      name: 'McpTaskClientCapabilities（interface）',
      location: 'AsyncMcpTool 的 task_client 视图',
      def: 'openjiuwen_extension/.../core/foundation/tool/mcp/task/McpTaskClientCapabilities.java:19',
      note: '方法集一一对应。',
    },
  },

{
    id: 'type-mcp-task-state',
    module: '内部数据结构',
    name: 'McpTaskState（MCP task 快照）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/foundation/tool/mcp/task/mcp_task_state.rs:15',
    summary: 'MCP task 状态快照（tasks/get 或任务创建返回）：状态 + 轮询间隔 + 输入请求 + 最终结果。',
    detail: 'MCP task 状态快照——tasks/get 或 create_task 的返回类型。'
      + '字段名跟随 MCP Tasks 扩展规范（io.modelcontextprotocol/tasks）；旧服务端不带 Ms 后缀的 payload 由 McpTaskJsonRpc 容错解析。\n\n'
      + 'pending_user_choice：完成后进度应结算为 input_required 的标志（用户选择场景）。',
    request: [],
    response: [],
    fields: [
      { name: 'task_id', type: 'String', desc: '任务标识（构造时不可为空）' },
      { name: 'status', type: 'McpTaskStatus', desc: '任务状态：working / input_required / completed / failed / cancelled' },
      { name: 'status_message', type: 'Option<String>', desc: '状态附加消息（None 不序列化）' },
      { name: 'poll_interval_ms', type: 'u64', desc: '建议轮询间隔；new() 里 0 → 1000' },
      { name: 'ttl_ms', type: 'Option<u64>', desc: '任务存活时长（None 不序列化）' },
      { name: 'input_requests', type: 'serde_json::Value', desc: '输入请求（elicitation）；new() 里 null → 空 object' },
      { name: 'final_result', type: 'Option<serde_json::Value>', desc: '最终结果（完成时）' },
      { name: 'pending_user_choice', type: 'Option<bool>', desc: '完成后进度应结算为 input_required 的标志' },
    ],
    methods: [
      { name: 'new(task_id, status, status_message, poll_interval_ms, ttl_ms, input_requests, final_result)', params: 'String, McpTaskStatus, Option<String>, u64, Option<u64>, Value, Option<Value>', returns: 'Self', desc: '构造：task_id 空则 panic；poll_interval_ms==0 → 1000；input_requests null → 空 object' },
    ],
    defsTitle: '相关定义',
    defs: [
      {
        name: 'McpTaskStatus',
        path: 'foundation/tool/mcp/task/mcp_task_status.rs:15',
        desc: 'task 状态枚举，value() 输出线缆值（小写 snake_case）：working / input_required / completed / failed / cancelled。',
        code: 'pub enum McpTaskStatus {\n    Working,       // "working"\n    InputRequired, // "input_required"\n    Completed,     // "completed"\n    Failed,        // "failed"\n    Cancelled,     // "cancelled"\n}',
      },
    ],
  },

{
    id: 'type-mcp-task-tool-card',
    module: '外部数据结构',
    name: 'McpTaskToolCard（MCP task 扩展卡）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/foundation/tool/mcp/task/mcp_task_tool_card.rs:15',
    summary: 'MCP task 扩展卡：flatten 内嵌 McpToolCard + task_support（execution.taskSupport）。',
    detail: 'MCP task 扩展卡：flatten 内嵌 McpToolCard 的全部字段，另加 task_support。\n\n'
      + 'task_support 对应 MCP 协议工具声明里的 execution.taskSupport 属性：服务器用它声明该工具对"任务模式"（task-augmented tool call：创建任务、分步轮询状态、提交结果）的支持程度。取值语义：\n'
      + '1. required：该工具必须以任务模式调用，不支持普通 tools/call 直连；\n'
      + '2. optional：两种模式都可以，调用方自选；\n'
      + '3. forbidden：不支持任务模式，只能普通直连调用。\n\n'
      + '服务器未声明该属性时字段为 None，序列化时整个 key 不输出（而非输出 null），保持与服务器声明一致；解析时缺失/空值按 forbidden 处理（McpTaskSupportMode::from_value）。\n\n'
      + '消费方：AsyncMcpTool.requires_task_mode——force_mcp_tasks 为 true 或 task_support=required 时走任务模式；McpTaskToolCards 工具类做 upgrade / requires_task_mode 判断（mcp.task 直连链路）。',
    request: [],
    response: [],
    fields: [
      { name: 'base', type: 'McpToolCard', link: 'type-mcp-tool-card', desc: '内嵌原始 MCP 卡（flatten 序列化平铺）' },
      { name: 'task_support', type: 'Option<String>', desc: '对应 MCP 协议工具声明里的 execution.taskSupport 属性：required（必须任务模式）/ optional（两种皆可）/ forbidden（仅直连）；服务器未声明时为 None，序列化不输出该 key' },
    ],
    defsTitle: '相关结构定义',
    defs: [
      {
        name: 'McpTaskSupportMode',
        path: 'foundation/tool/mcp/task/mcp_task_support_mode.rs:8',
        desc: 'task_support 的类型化枚举：Required / Optional / Forbidden。from_value：空/空白 → Forbidden；trim + 小写后匹配 "required" / "optional"，其余 → Forbidden。',
        code: 'pub enum McpTaskSupportMode {\n    Required,\n    Optional,\n    Forbidden,\n}\n// from_value(raw: &str) -> Self\n// as_str() 与 from_value 互逆',
      },
    ],
    java: {
      name: 'McpTaskToolCard（类，extends McpToolCard）',
      location: 'AsyncMcpTool 的扩展卡字段',
      def: 'openjiuwen_extension/.../core/foundation/tool/mcp/task/McpTaskToolCard.java:19',
      note: 'Rust 侧以组合替代继承：flatten 内嵌 McpToolCard，JSON 形态一致。',
    },
  },

{
    id: 'type-mcp-async-task-result-sink',
    module: '内部类',
    name: 'McpAsyncTaskResultSink（结果发布通道）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/duplexagent/async_tasks/api/mcp_async_task_result_sink.rs:20',
    summary: '把异步 MCP task 的进度/结果发布到前端通道的 core 层 trait；实现在 demo 层。',
    detail: '把异步 MCP task 的进度/结果发布到前端通道的 trait（core 层定义）。\n\n'
      + '实现放在 demo 层组件（如 AsyncResultRegistry）——core 只声明协议，避免 core → demo 依赖。'
      + '典型实现应 Send + Sync，便于 Arc 共享跨异步任务。\n\n'
      + 'AsyncMcpTool 的 AsyncTaskKwargs.sink 即本 trait 对象：task 生命周期中的进度与结果经 publish / publish_error 出去，session 结束时 close 释放（如关 SSE 连接）。',
    request: [],
    response: [],
    methods: [
      { name: 'publish(session_id, data)', params: '&str, serde_json::Value', returns: '无', desc: '发布一段进度或最终消息给该 session 的前端通道' },
      { name: 'publish_error(session_id, error)', params: '&str, &BaseError', returns: '无', desc: '发布错误' },
      { name: 'close(session_id)', params: '&str', returns: '无', desc: '释放该 session 相关资源（如关闭 SSE 连接）' },
    ],
    java: {
      name: 'McpAsyncTaskResultSink（interface）',
      location: 'demo 层实现（AsyncResultRegistry，openjiuwen_demo/system_agent_service）',
      def: 'openjiuwen_extension/.../duplexagent/async/api/McpAsyncTaskResultSink.java',
      note: '同样 core 声明 / demo 实现的分层；Java 的 Object data 与 Throwable 对应 Rust 的 serde_json::Value 与 BaseError。',
    },
  },

{
    id: 'type-mcp-async-task-prompt-config',
    module: '内部数据结构',
    name: 'McpAsyncTaskPromptConfig（异步任务提示词模板）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/duplexagent/async_tasks/api/mcp_async_task_prompt_config.rs:25',
    summary: 'MCP 异步任务生命周期各轮的 LLM 提示词模板（完成/取消/失败/续答提示），四个默认模板 + 空值拒绝 setter。',
    detail: 'MCP 异步任务生命周期各轮的 LLM 提示词模板配置。'
      + 'prompt 组装（build_xxx）在 runner 内部的 McpAsyncTaskPromptBuilder，本结构只持有原始模板。\n\n'
      + '四个模板（均有默认值 DEFAULT_*）：\n'
      + '1. complete_template：任务完成 → 要求模型直接给最终回复（占位 {result}）；\n'
      + '2. cancelled_template：任务取消 → 告知用户（占位 {reason}）；\n'
      + '3. failed_template：任务失败 → 告知用户（占位 {reason}）；\n'
      + '4. delegate_resume_hint_template：任务等待用户补充输入时判断「续答挂起问题」还是「全新意图」（占位 mcp_task_id / correlation_id / message / requested_schema_json / example_content_json）。\n\n'
      + 'setters 拒绝空白模板（返回 Err）。AsyncMcpTool 的 AsyncTaskKwargs.prompts 即本类型。',
    request: [],
    response: [],
    fields: [
      { name: 'complete_template', type: 'String', desc: '任务完成提示词模板（{result}）' },
      { name: 'cancelled_template', type: 'String', desc: '任务取消提示词模板（{reason}）' },
      { name: 'failed_template', type: 'String', desc: '任务失败提示词模板（{reason}）' },
      { name: 'delegate_resume_hint_template', type: 'String', desc: '挂起任务续答判断提示词模板' },
    ],
    methods: [
      { name: 'complete_template() / cancelled_template() / failed_template() / delegate_resume_hint_template()', params: '无', returns: '&str', desc: '四个模板 getter' },
      { name: 'set_complete_template / set_cancelled_template / set_failed_template / set_delegate_resume_hint_template(template)', params: 'impl Into<String>', returns: 'Result<(), BaseError>', desc: 'setter；空白模板返回 Err' },
    ],
    java: {
      name: 'McpAsyncTaskPromptConfig（类）',
      location: 'AsyncMcpTool kwargs 的 prompts',
      def: 'openjiuwen_extension/.../duplexagent/async/api/McpAsyncTaskPromptConfig.java:15',
      note: '默认模板文案一致（DEFAULT_* 常量对齐）。',
    },
  },

{
    id: 'type-mcp-server-resource',
    module: '内部数据结构',
    name: 'McpServerResource（MCP server 资源条目）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/runner/resource.rs:234',
    summary: 'ResourceMgr.mcp_server_resources 的条目：配置 + 存活 client + 已发现工具 id + 刷新时机。',
    detail: '注册的 MCP server 资源条目（ResourceMgr.mcp_server_resources 按 server_id 存）。\n\n'
      + 'get_mcp_tools / get_mcp_tool_infos 按它的 tool_ids 从 tools 注册表取工具；'
      + '重连后 mark_mcp_tool_server_needs_refresh 置位，下次查询时触发 tools/list 刷新。',
    request: [],
    response: [],
    fields: [
      { name: 'config', type: 'McpServerConfig', link: 'type-mcp-server-config', desc: 'server 配置' },
      { name: 'client', type: 'Arc<dyn McpClient>', link: 'type-mcp-client', desc: '存活 MCP client' },
      { name: 'tool_ids', type: 'Vec<String>', desc: '已发现工具 id（复合 id 列表）' },
      { name: 'last_update_time', type: 'u64', desc: '上次工具列表刷新时间（epoch 毫秒）' },
      { name: 'expiry_time', type: 'Option<f64>', desc: '刷新过期秒数（None = 永不过期）' },
      { name: 'needs_refresh', type: 'bool', desc: '重连后标记工具列表可能已变化' },
    ],
  },

{
    id: 'type-mcp-server-config',
    module: '外部数据结构',
    name: 'McpServerConfig（MCP server 配置）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/foundation/tool/mcp/mcp_server_config.rs:15',
    summary: 'MCP server 连接配置：标识 + client_type + 传输参数（params）+ 认证与 TLS 选项。',
    detail: 'MCP server 连接配置，create_client 的入参。\n\n'
      + 'params 按传输类型携带专属字段：\n'
      + '1. stdio：{command, args, env, cwd}；\n'
      + '2. streamable_http：{url}。\n\n'
      + 'serde 默认值：client_type 缺省 "sse"，verify_ssl 缺省 true。\n\n'
      + 'verify_ssl / ssl_cert 已接入传输层（client/mcp_transport_http_client_support）：streamable_http（rmcp reqwest）与 sse / playwright 的 HTTP 客户端按 https URL 应用——verify_ssl=false 信任全部证书并关闭主机名校验；ssl_cert 经 SAFE_CERT_DIR 沙箱校验后作为根 CA 载入。openapi 传输不读取这两个字段。',
    request: [],
    response: [],
    fields: [
      { name: 'server_id', type: 'String', desc: 'server 标识（宿主按它路由）' },
      { name: 'server_name', type: 'String', desc: 'server 名' },
      { name: 'server_path', type: 'String', desc: '连接地址（stdio 命令或 HTTP URL）' },
      { name: 'client_type', type: 'String', desc: '"sse" | "stdio" | "streamable_http" | "openapi" | "playwright"（create_client 按它分发）；缺省 "sse"（对齐 Java）' },
      { name: 'params', type: 'HashMap<String, serde_json::Value>', desc: '传输专属参数：stdio = {command, args, env, cwd}；streamable_http = {url}' },
      { name: 'auth_headers', type: 'HashMap<String, String>', desc: '认证请求头（缺省空）' },
      { name: 'auth_query_params', type: 'HashMap<String, String>', desc: '认证查询参数（缺省空）' },
      { name: 'verify_ssl', type: 'bool', desc: 'TLS 证书校验开关，缺省 true；已接入 streamable_http / sse / playwright 的 HTTP 传输（openapi 不适用）' },
      { name: 'ssl_cert', type: 'Option<String>', desc: '自定义 CA 证书路径（PEM）；经 SAFE_CERT_DIR 沙箱校验后作为根 CA 载入' },
    ],
    java: {
      name: 'McpServerConfig（类）',
      location: 'McpClientFactory.create / ToolMgr 建连',
      def: 'openjiuwen_src/.../core/foundation/tool/mcp/McpServerConfig.java:28',
      note: '字段一一对应（verify_ssl / ssl_cert 的 JSON key 对齐）；Java 侧经 SdkMcpClient + McpTransportHttpClientSupport 生效（sse / streamable_http）。',
    },
    example: '// streamable_http：显式指定 client_type（缺省为 "sse"）\n'
      + '{\n'
      + '  "server_id": "media-agent-mcp",\n'
      + '  "server_name": "media-agent-mcp",\n'
      + '  "server_path": "http://127.0.0.1:8099/mcp/general",\n'
      + '  "client_type": "streamable_http",\n'
      + '  "params": { "url": "http://127.0.0.1:8099/mcp/general" }\n'
      + '}\n'
      + '\n'
      + '// stdio：npx 启动的本地 MCP server\n'
      + '{\n'
      + '  "server_id": "ui-agent-mcp",\n'
      + '  "server_name": "ui-agent-mcp",\n'
      + '  "server_path": "npx",\n'
      + '  "client_type": "stdio",\n'
      + '  "params": {\n'
      + '    "command": "npx",\n'
      + '    "args": ["-y", "some-mcp-server"],\n'
      + '    "env": {},\n'
      + '    "cwd": "."\n'
      + '  }\n'
      + '}',
  },

{
    id: 'fn-mcp-client-factory',
    module: '外部接口',
    name: 'create_client()（MCP client 工厂）',
    method: '函数',
    path: 'crates/openjiuwen-core/src/foundation/tool/mcp/mod.rs:275',
    summary: 'MCP client 唯一工厂入口：归一化 client_type → 查注册表（内置 provider 自动播种）→ provider.create；未知类型报错。',
    detail: 'MCP client 的唯一工厂入口，单路径：\n'
      + '1. client_type 归一化（小写；streamable-http → streamable_http）；\n'
      + '2. 查 provider 注册表——注册表惰性初始化时已播种五个内置 provider，宿主 register_provider 的 override 会覆盖；\n'
      + '3. 命中 → provider.create(config)；未命中 → Err(ToolMcpClientNotSupported)。\n\n'
      + '内置组合：sse / streamable_http → SdkMcpClient 门面（内包 raw 传输；门面的真实职责是 lock / on_reconnect / 请求超时——task_client 字段是 Java 结构镜像，生产 task 流由 duplex 适配器现包 McpTaskClient）；stdio / openapi / playwright → raw 具体 client。\n\n'
      + '注意：门面包装与 task RPC 可用是两个维度——task RPC 实际可用的是底层覆写 send_custom_request 的三个：sse / streamable_http（经门面转发 inner）与 stdio（raw 覆写，duplex 适配器用 McpTaskClient 包 raw client；Java 的 stdio 无 task 能力，此为 rust 超集，仅当 stdio server 声明 taskSupport 才可观察）；openapi / playwright 不可用（与 Java 一致）。\n\n'
      + '返回类型说明：签名是 Result<Arc<dyn McpClient>, BaseError>——sse / streamable_http 路径实际构造的是 Arc<SdkMcpClient>，返回时隐式强转（unsized coercion）擦除具体类型。调用方只能按 McpClient 协议使用，看不到 SdkMcpClient 特有方法（inner() / task_client() 等）；需要 task 能力时 duplex 适配器会用 McpTaskClient::new(client) 从裸 client 重建。\n\n'
      + '调用方：JNI JniMcpClient.nativeCreate / napi mcpCreate / PyO3 PyMcpClient（三个桥都走 create_client）；'
      + 'core 内部 ResourceMgr（runner/resource.rs:751）。',
    detailLinks: { McpTaskJsonRpc: 'type-mcp-task-json-rpc', ResourceMgr: 'type-resource-mgr', SdkMcpClient: 'type-sdk-mcp-client', ToolMcpClientNotSupported: 'type-status-code', McpClient: 'type-mcp-client', register_provider: 'fn-mcp-register-provider', McpTaskClient: 'type-mcp-task-client', stdio: { id: 'type-mcp-client-impls', def: 'StdioMcpClient' }, streamable_http: { id: 'type-mcp-client-impls', def: 'StreamableHttpMcpClient' }, sse: { id: 'type-mcp-client-impls', def: 'SseClient' }, openapi: { id: 'type-mcp-client-impls', def: 'OpenApiClient' }, playwright: { id: 'type-mcp-client-impls', def: 'PlaywrightClient' } },
    request: [
      { name: 'config', type: 'McpServerConfig', link: 'type-mcp-server-config', required: true, desc: 'server 配置：server_id / server_name / server_path / client_type / params / auth / ssl' },
    ],
    response: [
      { name: 'client', type: 'Result<Arc<dyn McpClient>, BaseError>', typeLinks: { McpClient: 'type-mcp-client', BaseError: 'type-base-error' }, desc: 'override 或内置传输构建的 client；未知类型 Err(ToolMcpClientNotSupported)', descLinks: { ToolMcpClientNotSupported: 'type-status-code' } },
    ],
    methodsTitle: '相关函数',
    methods: [
      { name: 'register_provider(provider)', nameLinks: { register_provider: 'fn-mcp-register-provider' }, params: 'Arc<dyn McpClientProvider>', paramsLinks: { McpClientProvider: { id: 'fn-mcp-register-provider', def: 'McpClientProvider' } }, returns: '无', desc: '注册 override provider（type_name 小写归一，streamable-http → streamable_http）' },
      { name: 'has_provider(type_name)', nameLinks: { has_provider: 'fn-mcp-has-provider' }, params: '&str', returns: 'bool', desc: '该类型是否有可用 provider（内置类型恒 true；override 大小写不敏感）' },
    ],
    java: {
      name: 'McpClientFactory（类）',
      location: 'JniMcpClient.nativeCreate / ToolMgr 建连路径',
      def: 'openjiuwen_src/.../core/foundation/tool/mcp/McpClientFactory.java:26',
      note: 'create/register/hasProvider 三入口对应；Rust 显式注册替代 ServiceLoader 类路径发现；未知类型：Java throw UnsupportedOperationException ↔ Rust Err(ToolMcpClientNotSupported)。',
    },
    example: '// 真实调用点：jiuwenva-host/src/tools/mcp.rs connect_one()（节选）\n'
      + '// 1. 组装配置\n'
      + 'let cfg = McpServerConfig {\n'
      + '    server_id: "media-agent-mcp".into(),\n'
      + '    server_name: "media-agent-mcp".into(),\n'
      + '    server_path: "http://127.0.0.1:8099/mcp/general".into(),\n'
      + '    client_type: "streamable_http".into(),\n'
      + '    params: [("url".into(), json!("http://127.0.0.1:8099/mcp/general"))]\n'
      + '        .into_iter().collect(),\n'
      + '    auth_headers: Default::default(),\n'
      + '    auth_query_params: Default::default(),\n'
      + '    verify_ssl: false,\n'
      + '    ssl_cert: None,\n'
      + '};\n'
      + '\n'
      + '// 2. 构建 client（唯一工厂入口；未知类型返回 Err）\n'
      + 'let client = create_client(cfg)?;\n'
      + '\n'
      + '// 3. 连接 + 列举工具 + 逐工具包装为 McpTool\n'
      + 'client.connect(1, 30.0).await?;\n'
      + 'let cards = client.list_tools(NO_TIMEOUT).await?;\n'
      + 'for card in cards {\n'
      + '    let tool_id = format!("{}.{}.{}", server_id, server_name, card.name);\n'
      + '    let mcp_tool = McpTool::new(Arc::clone(&client), card, tool_id);\n'
      + '    tools.push(Arc::new(mcp_tool) as Arc<dyn Tool>);\n'
      + '}',
  },

{
    id: 'fn-mcp-register-provider',
    module: '内部类',
    name: 'register_provider()（注册 client provider）',
    method: '函数',
    path: 'crates/openjiuwen-core/src/foundation/tool/mcp/mod.rs:240',
    summary: '注册 MCP client provider override：覆盖该 type_name 的内置传输，查询大小写不敏感。',
    detail: '把 provider 注册进进程级 MCP_PROVIDER_MAP：\n'
      + '1. type_name 归一化（小写；streamable-http → streamable_http）后作为注册键；\n'
      + '2. 该类型已注册则覆盖——之后 create_client 对同类型配置走这个 provider；\n'
      + '3. 查询（has_provider / create_client）大小写不敏感（"SSE" 注册可被 "sse" 查询命中）。\n\n'
      + '典型使用：宿主注入 SDK 版实现覆盖内置条目。注册幂等（同类型重注册覆盖）。',
    detailLinks: { StdioMcpClientProvider: { id: 'type-mcp-builtin-providers', def: 'StdioMcpClientProvider' }, StreamableHttpMcpClientProvider: { id: 'type-mcp-builtin-providers', def: 'StreamableHttpMcpClientProvider' }, SseMcpClientProvider: { id: 'type-mcp-builtin-providers', def: 'SseMcpClientProvider' }, OpenApiMcpClientProvider: { id: 'type-mcp-builtin-providers', def: 'OpenApiMcpClientProvider' }, PlaywrightMcpClientProvider: { id: 'type-mcp-builtin-providers', def: 'PlaywrightMcpClientProvider' }, streamable_http: { id: 'type-mcp-client-impls', def: 'StreamableHttpMcpClient' }, sse: { id: 'type-mcp-client-impls', def: 'SseClient' }, has_provider: 'fn-mcp-has-provider', create_client: 'fn-mcp-client-factory' },
    request: [
      { name: 'provider', type: 'Arc<dyn McpClientProvider>', link: { id: 'fn-mcp-register-provider', def: 'McpClientProvider' }, required: true, desc: 'provider 实例（type_name + create）' },
    ],
    response: [],
    defs: [
      {
        name: 'McpClientProvider',
        path: 'foundation/tool/mcp/mod.rs:183',
        desc: 'provider SPI：type_name() 为传输键（如 "streamable_http"、"sse"）；create() 从配置构建 client。内置五条由注册表惰性初始化播种；register_provider 是预留 override 入口（当前生产无调用方、JNI 桥未暴露注册函数）。',
        codeLinks: { McpServerConfig: 'type-mcp-server-config', McpClient: 'type-mcp-client' },
        code: 'pub trait McpClientProvider: Send + Sync {\n    fn type_name(&self) -> &str;\n    fn create(&self, config: McpServerConfig) -> Arc<dyn McpClient>;\n}',
      },
    ],
    example: '// 自定义 provider 注册（宿主注入 SDK 版实现，覆盖内置）\n'
      + 'register_provider(Arc::new(MySdkSseProvider)); // type_name = "sse"\n'
      + '// 之后 has_provider("SSE") == true（查询大小写不敏感）',
  },

{
    id: 'fn-mcp-has-provider',
    module: '内部类',
    name: 'has_provider()（查询 provider 注册）',
    method: '函数',
    path: 'crates/openjiuwen-core/src/foundation/tool/mcp/mod.rs:251',
    summary: '查询某 client_type 是否有可用 provider：内置五类型恒 true，override 注册大小写不敏感。',
    detail: '查询某 client_type 是否有可用 provider。'
      + 'type_name 先归一化（小写；streamable-http → streamable_http）；内置五类型（stdio / streamable_http / sse / openapi / playwright）恒 true（注册表惰性初始化自动播种），override 注册则大小写不敏感。\n\n'
      + '当前生产无调用方（仅 provider.rs 测试使用）。',
    detailLinks: { streamable_http: { id: 'type-mcp-client-impls', def: 'StreamableHttpMcpClient' }, stdio: { id: 'type-mcp-client-impls', def: 'StdioMcpClient' }, sse: { id: 'type-mcp-client-impls', def: 'SseClient' }, openapi: { id: 'type-mcp-client-impls', def: 'OpenApiClient' }, playwright: { id: 'type-mcp-client-impls', def: 'PlaywrightClient' } },
    request: [
      { name: 'type_name', type: '&str', required: true, desc: '传输类型键（如 "sse"、"streamable_http"）' },
    ],
    response: [
      { name: '可用', type: 'bool', desc: 'true = 有可用 provider（内置类型恒 true；override 优先）' },
    ],
  },

{
    id: 'type-mcp-builtin-providers',
    module: '内部类',
    name: '内置 MCP client provider 合集',
    method: '类型',
    path: 'crates/openjiuwen-core/src/foundation/tool/mcp/provider.rs',
    summary: '五个内置 McpClientProvider（无字段单元结构体）：type_name → 具体 client 的一一映射。',
    detail: '五个内置 McpClientProvider 的合集：每个都是无字段的单元结构体，实现 McpClientProvider SPI'
      + '（type_name() 返回传输键，create() 用配置构建具体 McpClient）。\n\n'
      + '两个层次的关系：\n'
      + '1. McpClient 是协议 trait，StdioMcpClient / StreamableHttpMcpClient / SseClient / OpenApiClient / PlaywrightClient 是它的五个具体实现；\n'
      + '2. provider 是"查找键 + 工厂"：type_name() 只是注册键——create_client 按 config.client_type 查表匹配到 provider 后调 create()；每个 provider 的 create() 写死返回自己对应的那个 client（Arc<dyn McpClient>，具体类型擦除）。\n\n'
      + '因此不是"type_name 决定返回什么"——type_name 只是让 create_client 能找到对应工厂。\n\n'
      + '定位：五个 provider 由注册表惰性初始化（mod.rs provider_map）自动播种，'
      + 'create_client 单路径查表即可解析五种内置类型；'
      + '宿主 register_provider 的 override 会覆盖对应条目。',
    detailLinks: { McpClientProvider: { id: 'fn-mcp-register-provider', def: 'McpClientProvider' }, McpClient: 'type-mcp-client', StdioMcpClient: { id: 'type-mcp-client-impls', def: 'StdioMcpClient' }, StreamableHttpMcpClient: { id: 'type-mcp-client-impls', def: 'StreamableHttpMcpClient' }, SseClient: { id: 'type-mcp-client-impls', def: 'SseClient' }, OpenApiClient: { id: 'type-mcp-client-impls', def: 'OpenApiClient' }, PlaywrightClient: { id: 'type-mcp-client-impls', def: 'PlaywrightClient' } },
    request: [],
    response: [],
    defs: [
      {
        name: 'StdioMcpClientProvider',
        path: 'foundation/tool/mcp/provider.rs:28',
        desc: 'type_name "stdio" → StdioMcpClient：本地进程通信传输（npx 启动的 MCP server），params 为 {command, args, env, cwd}。',
        descLinks: { StdioMcpClient: { id: 'type-mcp-client-impls', def: 'StdioMcpClient' } },
        code: 'pub struct StdioMcpClientProvider;\n// type_name() = "stdio"\n// create(config) -> Arc<dyn McpClient>（StdioMcpClient::new(config)）',
        codeLinks: { StdioMcpClient: { id: 'type-mcp-client-impls', def: 'StdioMcpClient' }, McpClient: 'type-mcp-client' },
      },
      {
        name: 'StreamableHttpMcpClientProvider',
        path: 'foundation/tool/mcp/provider.rs:42',
        desc: 'type_name "streamable_http" → SdkMcpClient 门面（内包 StreamableHttpMcpClient）：门面覆盖 raw 条目，保留 task_client / lock / on_reconnect。',
        descLinks: { StreamableHttpMcpClient: { id: 'type-mcp-client-impls', def: 'StreamableHttpMcpClient' }, SdkMcpClient: 'type-sdk-mcp-client' },
        code: 'pub struct StreamableHttpMcpClientProvider;\n// type_name() = "streamable_http"\n// create(config) -> Arc<dyn McpClient>（SdkMcpClient::from_config(config) 门面，内包 StreamableHttpMcpClient）',
        codeLinks: { StreamableHttpMcpClient: { id: 'type-mcp-client-impls', def: 'StreamableHttpMcpClient' }, McpClient: 'type-mcp-client', SdkMcpClient: 'type-sdk-mcp-client' },
      },
      {
        name: 'SseMcpClientProvider',
        path: 'foundation/tool/mcp/provider.rs:55',
        desc: 'type_name "sse" → SdkMcpClient 门面（内包 SseClient）：门面覆盖 raw 条目，保留 task_client / lock / on_reconnect。',
        descLinks: { SseClient: { id: 'type-mcp-client-impls', def: 'SseClient' }, SdkMcpClient: 'type-sdk-mcp-client' },
        code: 'pub struct SseMcpClientProvider;\n// type_name() = "sse"\n// create(config) -> Arc<dyn McpClient>（SdkMcpClient::from_config(config) 门面，内包 SseClient）',
        codeLinks: { SseClient: { id: 'type-mcp-client-impls', def: 'SseClient' }, McpClient: 'type-mcp-client', SdkMcpClient: 'type-sdk-mcp-client' },
      },
      {
        name: 'OpenApiMcpClientProvider',
        path: 'foundation/tool/mcp/provider.rs:68',
        desc: 'type_name "openapi" → OpenApiClient：从 OpenAPI 描述驱动工具调用。注意 openapi 不读取 verify_ssl / ssl_cert。',
        descLinks: { OpenApiClient: { id: 'type-mcp-client-impls', def: 'OpenApiClient' } },
        code: 'pub struct OpenApiMcpClientProvider;\n// type_name() = "openapi"\n// create(config) -> Arc<dyn McpClient>（OpenApiClient::new(config)）',
        codeLinks: { OpenApiClient: { id: 'type-mcp-client-impls', def: 'OpenApiClient' }, McpClient: 'type-mcp-client' },
      },
      {
        name: 'PlaywrightMcpClientProvider',
        path: 'foundation/tool/mcp/provider.rs:81',
        desc: 'type_name "playwright" → PlaywrightClient：Playwright 浏览器自动化工具。',
        descLinks: { PlaywrightClient: { id: 'type-mcp-client-impls', def: 'PlaywrightClient' } },
        code: 'pub struct PlaywrightMcpClientProvider;\n// type_name() = "playwright"\n// create(config) -> Arc<dyn McpClient>（PlaywrightClient::new(config)）',
        codeLinks: { PlaywrightClient: { id: 'type-mcp-client-impls', def: 'PlaywrightClient' }, McpClient: 'type-mcp-client' },
      },
    ],
    example: '// 五个内置 provider 由注册表惰性初始化自动播种（mod.rs provider_map）\n'
      + '\n'
      + '// 各类型的配置经 create_client 单路径查表：\n'
      + '//   client_type = "stdio"           → StdioMcpClientProvider → StdioMcpClient（raw）\n'
      + '//   client_type = "streamable_http" → StreamableHttpMcpClientProvider → SdkMcpClient 门面（内包 StreamableHttpMcpClient）\n'
      + '//   client_type = "sse"             → SseMcpClientProvider → SdkMcpClient 门面（内包 SseClient）\n'
      + '//   client_type = "openapi"         → OpenApiMcpClientProvider → OpenApiClient（raw）\n'
      + '//   client_type = "playwright"      → PlaywrightMcpClientProvider → PlaywrightClient（raw）\n'
      + '\n'
      + 'let cfg = McpServerConfig { client_type: "sse".into(), /* ... */ };\n'
      + 'let client = create_client(cfg)?;  // 注册表命中 SseMcpClientProvider（门面，保留 task_client）\n'
      + '\n'
      + '// 未知类型：create_client 返回 Err(ToolMcpClientNotSupported)',
  },

{
    id: 'type-mcp-client-impls',
    module: '内部类',
    name: '内置 MCP client 实现合集',
    method: '类型',
    path: 'crates/openjiuwen-core/src/foundation/tool/mcp/',
    summary: '五个内置 MCP client 实现（McpClient trait 的具体实现）：stdio / streamable_http / sse / openapi / playwright。',
    detail: '五个内置 MCP client 实现合集：每个都是 McpClient trait 的具体实现，各自对应一种传输。'
      + '统一经 provider 的 create() 产出 Arc<dyn McpClient>（trait object），调用方按 McpClient 协议使用。\n\n'
      + '注意 SseClient 与 PlaywrightClient 是"包装型"实现：\n'
      + '1. SseClient 是 AbstractHttpMcpClient 的薄命名包装——HTTP JSON-RPC 行为全来自基类，存在意义是让注册表能区分命名 "sse" 传输；\n'
      + '2. PlaywrightClient 是纯委托——按 serverPath 是否以 "http" 开头选择 SseClient 或 StdioMcpClient，全量转发调用。',
    detailLinks: { McpClient: 'type-mcp-client', SseClient: { id: 'type-mcp-client-impls', def: 'SseClient' }, PlaywrightClient: { id: 'type-mcp-client-impls', def: 'PlaywrightClient' }, StdioMcpClient: { id: 'type-mcp-client-impls', def: 'StdioMcpClient' }, AbstractHttpMcpClient: { id: 'type-mcp-client-impls', def: 'AbstractHttpMcpClient' } },
    request: [],
    response: [],
    defs: [
      {
        name: 'AbstractHttpMcpClient',
        path: 'foundation/tool/mcp/abstract_http_client.rs:34',
        desc: 'HTTP JSON-RPC 客户端基类：config + reqwest client + 请求计数 + 连接标志。SseClient 内嵌它并把 McpClient impl 直接转用。',
        code: 'pub struct AbstractHttpMcpClient {\n    pub(crate) config: McpServerConfig,\n    pub(crate) http_client: reqwest::Client,\n    request_counter: AtomicU64,\n    connected: AtomicBool,\n}',
      },
      {
        name: 'StdioMcpClient',
        path: 'foundation/tool/mcp/stdio_client.rs:31',
        desc: 'stdio 传输实现：一个实例 = 一个 server 子进程 + 一个 rmcp session（Mutex<Option<Session>> 跨调用共享）。params 为 {command, args, env, cwd}。',
        code: 'pub struct StdioMcpClient {\n    // ... 子进程句柄 + 共享 rmcp session\n}\nimpl McpClient for StdioMcpClient { /* ... */ }',
        codeLinks: { McpClient: 'type-mcp-client' },
      },
      {
        name: 'StreamableHttpMcpClient',
        path: 'foundation/tool/mcp/streamable_http_client.rs:56',
        desc: 'MCP 流式 HTTP 传输实现：一个实例 = 一个远程 URL + 一个 rmcp session；running service 持有 peer + HTTP transport + JoinHandle。params 为 {url}。',
        code: 'pub struct StreamableHttpMcpClient {\n    // ... config + 共享 rmcp session + running service\n}\nimpl McpClient for StreamableHttpMcpClient { /* ... */ }',
        codeLinks: { McpClient: 'type-mcp-client' },
      },
      {
        name: 'SseClient',
        path: 'foundation/tool/mcp/sse_client.rs:17',
        desc: 'SSE 传输的薄命名包装：内嵌 AbstractHttpMcpClient，HTTP JSON-RPC 行为全来自基类；存在意义是让 provider 注册表能区分命名 "sse"。',
        descLinks: { AbstractHttpMcpClient: { id: 'type-mcp-client-impls', def: 'AbstractHttpMcpClient' } },
        code: 'pub struct SseClient {\n    pub(crate) inner: AbstractHttpMcpClient,\n}\nimpl McpClient for SseClient { /* 转发 inner */ }',
        codeLinks: { AbstractHttpMcpClient: { id: 'type-mcp-client-impls', def: 'AbstractHttpMcpClient' }, McpClient: 'type-mcp-client' },
      },
      {
        name: 'OpenApiClient',
        path: 'foundation/tool/mcp/openapi_client.rs:24',
        desc: 'OpenAPI 文件驱动实现：解析 JSON/YAML spec，每个 route 转 McpToolCard（参数/输出 schema），call_tool 经 reqwest 发真实 HTTP。能力：load_conf（拒 symlink）/ load_spec / resolve_ref / resolve_url / extract_base_url / call_tool。',
        code: 'pub struct OpenApiClient {\n    pub(crate) config: McpServerConfig,\n    pub(crate) http_client: reqwest::Client,\n    pub(crate) operations: Mutex<HashMap<String, Operation>>,\n}\nimpl McpClient for OpenApiClient { /* ... */ }',
        codeLinks: { McpClient: 'type-mcp-client' },
      },
      {
        name: 'PlaywrightClient',
        path: 'foundation/tool/mcp/playwright_client.rs:20',
        desc: '纯委托实现：按 serverPath 是否以 "http" 开头选择 delegate（SseClient 或 StdioMcpClient），全量转发 McpClient 调用（Box<dyn McpClient>）。',
        descLinks: { SseClient: { id: 'type-mcp-client-impls', def: 'SseClient' }, StdioMcpClient: { id: 'type-mcp-client-impls', def: 'StdioMcpClient' } },
        code: 'pub struct PlaywrightClient {\n    delegate: Box<dyn McpClient>,\n}\nimpl McpClient for PlaywrightClient { /* 全量转发 delegate */ }',
        codeLinks: { McpClient: 'type-mcp-client' },
      },
    ],
  },

{
    id: 'type-sdk-mcp-client',
    module: '内部类',
    name: 'SdkMcpClient（统一 MCP client 门面）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/foundation/tool/mcp/client/sdk_mcp_client.rs:43',
    summary: '统一 MCP client 门面（框架定义）：按 client_type 选内置传输 client 包在 inner，附加 task 能力、锁与重连回调。',
    detail: '统一 MCP client 门面（框架定义，非三方类型；三方是底层的 rmcp 协议库）。create_client 经 provider 组合的产物——streamable_http / sse 两类 provider 的 create() 产出本门面（内包 raw 传输）；stdio / openapi / playwright 产出 raw client。\n\n'
      + '内部组件：\n'
      + '1. inner：真正干活的传输 client（按 client_type 从五个内置实现里选一个）；\n'
      + '2. task_client：同一传输上的 task 能力适配（McpTaskClient）。注意"门面包装"与"task RPC 可用"是两个维度：本门面只包 sse / streamable_http 两种；task RPC 实际可用的是底层覆写 send_custom_request 的 sse / streamable_http（门面转发 inner，2026-09-13 补齐 sse 的覆写）与 stdio（raw 覆写、无门面；Java 的 stdio 无 task 能力，rust 超集、仅 stdio server 声明 taskSupport 时可观察）；openapi / playwright 不可用（与 Java 一致）；\n'
      + '3. lock：串行化操作的互斥锁；\n'
      + '4. on_reconnect：重连回调（默认回调调 Runner::resource_mgr 的 mark_mcp_tool_server_needs_refresh 标记刷新）。\n\n'
      + '构造流程（from_config）：normalize_client_type 归一 → match 五个内置类型构建 inner → 未知类型 Err(ToolMcpClientNotSupported)。\n\n'
      + '请求超时解析（request_timeout）：config 参数 request_timeout_seconds 优先 → JNI 注入属性覆盖 → 默认 45s。\n\n'
      + '自身实现 McpClient：作为门面把协议方法转发给 inner（因此 create_client 返回的 Arc<dyn McpClient> 直接可用）。\n\n'
      + '为什么 create 时要包门面：trait object 擦除的是类型信息、不是行为——create_client 返回的 Arc<dyn McpClient> 在运行时仍分发到 SdkMcpClient 的 impl，每个协议调用都享受门面的横切增强：\n'
      + '1. lock：所有操作串行化（raw client 无此保证，并发调用会竞争同一 rmcp session）；\n'
      + '2. effective_timeout：超时三级解析（config → JNI 注入 → 45s）并包 with_timeout；\n'
      + '3. 连接失败检测 + 自动重连：幂等方法（list_tools 等）失败后 reconnect_inner 并重放；非幂等（call_tool）只重连不重放；重连后触发 on_reconnect 标记工具列表刷新；\n'
      + '4. send_custom_request 同样覆写——McpTaskClient 重建 task 视图时，task RPC 也经门面的锁/重连层。\n\n'
      + '与 McpTaskClient 的分工：门面管传输健壮性（锁 / 超时 / 重连），McpTaskClient 管 task RPC 协议映射（翻译成底层 JSON-RPC），两层叠加不重复。\n\n'
      + '自身也实现 McpTaskClientCapabilities（374 行）：转发 task_client 字段并叠加 lock / 超时 / 重连。'
      + '注意 create_client 把类型擦成 Arc<dyn McpClient> 后调用方拿不到这个 impl——外部发动 task 能力的路径是'
      + ' McpTaskClient::new(Arc<dyn McpClient>) 重新包装（见 McpTaskClient 页）；直接调 from_config 的调用方持有具体类型，可以拿到。',
    detailLinks: { ToolMcpClientNotSupported: 'type-status-code', McpTaskClient: 'type-mcp-task-client', McpClient: 'type-mcp-client', mark_mcp_tool_server_needs_refresh: { id: 'type-resource-mgr', method: 'mark_mcp_tool_server_needs_refresh' } },
    request: [],
    response: [],
    fields: [
      { name: 'config', type: 'McpServerConfig', link: 'type-mcp-server-config', desc: 'server 配置' },
      { name: 'inner', type: 'Arc<dyn McpClient>', link: 'type-mcp-client', desc: '选中的内置传输 client' },
      { name: 'task_client', type: 'McpTaskClient', link: 'type-mcp-task-client', desc: '同一传输上的 task 能力适配' },
      { name: 'lock', type: 'Mutex<()>', desc: '串行化操作的互斥锁' },
      { name: 'on_reconnect', type: 'RwLock<Option<OnReconnect>>', typeLinks: { OnReconnect: { id: 'type-sdk-mcp-client', def: 'OnReconnect' } }, desc: '重连回调（默认标记 MCP 工具列表刷新）' },
    ],
    methods: [
      { name: 'from_config(config)', params: 'McpServerConfig', paramsLinks: { McpServerConfig: 'type-mcp-server-config' }, returns: 'Result<Arc<Self>, BaseError>', desc: '构造：归一 client_type + 五选一构建 inner + 默认重连回调' },
      { name: 'inner()', params: '无', returns: '&Arc<dyn McpClient>', returnsLinks: { McpClient: 'type-mcp-client' }, desc: '取底层传输 client' },
      { name: 'task_client()', params: '无', returns: '&McpTaskClient', returnsLinks: { McpTaskClient: 'type-mcp-task-client' }, desc: '取 task 能力适配' },
      { name: 'set_on_reconnect(callback)', params: 'Option<OnReconnect>', paramsLinks: { OnReconnect: { id: 'type-sdk-mcp-client', def: 'OnReconnect' } }, returns: '()', desc: '替换重连回调（async）' },
      { name: 'request_timeout()', params: '无', returns: 'Duration', desc: '解析请求超时：config 参数优先 → JNI 注入属性 → 默认 45s' },
    ],
    methodsTitle: '主要方法',
    defsTitle: '相关定义',
    defs: [
      {
        name: 'OnReconnect',
        path: 'foundation/tool/mcp/client/sdk_mcp_client.rs:40',
        desc: '重连回调的类型别名（sdk_mcp_client.rs 文件级定义，非 SdkMcpClient 内部）。含义：一个线程安全、可多处共享的回调函数——入参 server_id 字符串、无返回值（类比 Python 的 Callable[[str], None]，Arc = 共享指针，Send + Sync = 可跨线程）。from_config 注入的默认回调会调 Runner::resource_mgr 的 mark_mcp_tool_server_needs_refresh 标记该 server 工具列表刷新。',
        code: 'type OnReconnect = Arc<dyn Fn(String) + Send + Sync>;\n// 参数：server_id；调用时机：传输重连后',
      },
      {
        name: 'set_request_timeout_override_seconds(seconds)',
        path: 'foundation/tool/mcp/client/sdk_mcp_client.rs:220',
        desc: '模块函数：全局覆盖请求超时秒数。',
        code: 'pub fn set_request_timeout_override_seconds(seconds: u64)',
      },
    ],
  },

{
    id: 'type-mcp-task-client',
    module: '内部类',
    name: 'McpTaskClient（task 能力适配器）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/foundation/tool/mcp/task/mcp_task_client.rs:45',
    summary: '把任意 McpClient 包装成双 trait 视图：McpClient（转发）+ McpTaskClientCapabilities（task RPC 走 send_custom_request）。',
    detail: 'duplex task 能力适配器：包装一个底层 McpClient，同一实例暴露两个 trait 视图。\n\n'
      + '注意包装本身是无条件的——对任何 McpClient 都可执行 McpTaskClient::new(client)。'
      + '但 task RPC 的实际可用性取决于底层 client 是否覆写 send_custom_request：'
      + 'stdio / sse / streamable_http 覆写（task RPC 可用；sse 为 2026-09-13 补齐——对齐 Java 活接线里 sse 走 SDK SdkMcpClient 的任意方法 RPC）；'
      + 'openapi / playwright 走 McpClient 的默认实现，task 方法调用时返回 "send_custom_request is not supported" 错误（与 Java 一致）。\n\n'
      + '1. McpClient：全部方法转发给底层 rust client；\n'
      + '2. McpTaskClientCapabilities：task RPC（create_task / get_task / submit_task_result / fetch_final_result / call_tool_with_meta），每个 JSON-RPC 都经底层 client 的 send_custom_request 发出。\n\n'
      + 'SdkMcpClient.task_client 即本类型：门面构造时 McpTaskClient::new(inner)——结构镜像（Java 门面本身 implements McpTaskClientCapabilities），生产 task 流不消费它（门面类型创建后立即擦成 Arc<dyn McpClient>，无跨 trait downcast；实际由下面适配器现包）。\n\n'
      + '发动方式（生产调用点）：\n'
      + '1. AsyncMcpTool 构造（duplex_mcp_tool_adapter.rs:242）：resolve_duplex_mcp_tool 里 McpTaskClient::new(client) 包出 task 视图传给 AsyncMcpTool::new；\n'
      + '2. resume 时 getTask 探测（duplex_mcp_tool_adapter.rs:312）：resolve_task_client_capabilities 按工具名解析 McpTool → mcp_tool.client() → McpTaskClient::new。\n'
      + '即：task 视图不是从 SdkMcpClient 取出来的，是用同一个底层 Arc<dyn McpClient> 重新包装出来的。\n\n'
      + '类型细节：Arc<dyn McpTaskClientCapabilities> 变量里的实际对象是 McpTaskClient——本类型同时实现 McpClient 与 McpTaskClientCapabilities，'
      + 'Arc::new(McpTaskClient::new(...)) 赋给 trait object 变量时隐式强转（unsized coercion）擦除具体类型：'
      + '对象是 McpTaskClient，视图是 McpTaskClientCapabilities（只能调 task RPC，看不到 inner() 等特有方法），运行时仍分发到 McpTaskClient 的实现。',
    detailLinks: { McpClient: 'type-mcp-client', McpTaskClientCapabilities: 'type-mcp-task-client-capabilities', SdkMcpClient: 'type-sdk-mcp-client', AsyncMcpTool: 'type-async-mcp-tool', McpTool: 'type-mcp-tool', stdio: { id: 'type-mcp-client-impls', def: 'StdioMcpClient' }, streamable_http: { id: 'type-mcp-client-impls', def: 'StreamableHttpMcpClient' }, sse: { id: 'type-mcp-client-impls', def: 'SseClient' }, openapi: { id: 'type-mcp-client-impls', def: 'OpenApiClient' }, playwright: { id: 'type-mcp-client-impls', def: 'PlaywrightClient' } },
    request: [],
    response: [],
    fields: [
      { name: 'rust', type: 'Arc<dyn McpClient>', link: 'type-mcp-client', desc: '底层 client（双 trait 视图共享同一实例）' },
    ],
    methods: [
      { name: 'new(rust)', params: 'Arc<dyn McpClient>', paramsLinks: { McpClient: 'type-mcp-client' }, returns: 'Self', desc: '包装底层 client' },
      { name: 'inner()', params: '无', returns: '&Arc<dyn McpClient>', returnsLinks: { McpClient: 'type-mcp-client' }, desc: '取底层 client 引用' },
    ],
  },
{
    id: 'type-mcp-async-task-context',
    module: '内部类',
    name: 'McpAsyncTaskContext（异步 task 运行上下文）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/duplexagent/async_tasks/runner/mcp_async_task_context.rs:83',
    summary: '异步 MCP task 的运行上下文：工具名 + session + controller + 占位 task id + sink + prompts。',
    detail: '异步 MCP task 的运行上下文（maybe_invoke_async_task 创建）：\n'
      + '1. 占位 task id（pending-N）先行建立，远端真实 task id 到达后回填；\n'
      + '2. session 可为 None（每次 publish / stream 表面 no-op，不 fail-fast）；\n'
      + '3. 持有 controller / sink / prompts，驱动 task 轮询、进度发布与 deferred settle。',
    fresh: true,
    request: [],
    response: [],
    fields: [
      { name: 'tool_name', type: 'String', desc: 'MCP 工具名' },
      { name: 'session', type: 'Option<Arc<TaskScopedAgentSessionApi>>', desc: '会话（None 时发布面 no-op）', typeLinks: { TaskScopedAgentSessionApi: 'type-task-scoped-agent-session-api' } },
      { name: 'controller', type: 'Arc<DuplexController>', desc: 'duplex 控制器', typeLinks: { DuplexController: 'type-duplex-controller' } },
      { name: 'placeholder_task_id', type: 'Option<String>', desc: '占位 task id（远端 id 到达后回填）' },
      { name: 'sink', type: 'Option<Arc<dyn McpAsyncTaskResultSink>>', desc: '结果发布通道', typeLinks: { McpAsyncTaskResultSink: 'type-mcp-async-task-result-sink' } },
      { name: 'prompts', type: 'McpAsyncTaskPromptConfig', desc: '提示词模板配置', typeLinks: { McpAsyncTaskPromptConfig: 'type-mcp-async-task-prompt-config' } },
    ],
  },
{
    id: 'type-mcp-task-json-rpc',
    module: '内部类',
    name: 'McpTaskJsonRpc（MCP task JSON-RPC）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/foundation/tool/mcp/task/mcp_task_json_rpc.rs',
    summary: 'MCP task JSON-RPC 编解码：tasks RPC 的请求/响应（含旧服务端不带 Ms 后缀的容错）。',
    detail: 'MCP task JSON-RPC 编解码（task RPC 的协议层）：\n'
      + 'tasks/get、tasks/update 等 RPC 的请求构造与响应解析；旧服务端不带 Ms 后缀的 payload 容错解析（McpTaskState 页提到的容错层）。',
    fresh: true,
    request: [],
    response: [],
  },
];
