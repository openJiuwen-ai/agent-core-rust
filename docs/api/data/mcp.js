// MCP client 体系数据：client 协议 / 实现 / 工厂 / task / server 配置与资源
// 条目字段说明见 index.html 顶部数据模型注释。
const DOC_MCP = [
{
    id: 'type-mcp-tool-card',
    module: '外部数据结构',
    name: 'McpToolCard（MCP 工具卡）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/foundation/tool/mcp/mcp_tool_card.rs:32',
    summary: 'MCP 工具元数据卡：MCP client list_tools() 返回的原始卡片，携带 server_name / server_id 路由信息。',
    detail: 'MCP 工具元数据卡：MCP client 的 list_tools() 返回的原始卡片——McpClient trait 契约的返回类型就是 Vec<McpToolCard>，'
      + '五个内置实现（stdio / streamable_http / sse / openapi / playwright）都返回它（OpenApiClient 是从 spec 动态构建），'
      + '与注册表里的 ToolCard 是两条独立线路。\n\n'
      + '结构对比（与 ToolCard 的差异）：\n'
      + '1. ToolCard 的身份字段封装在 base: BaseCard 子结构里（serde(flatten) 序列化时平铺到 JSON 顶层），另带 properties 附加属性；\n'
      + '2. McpToolCard 同样内嵌 base: BaseCard（serde(flatten) 平铺），多出 server_name / server_id 两个路由字段，没有 properties；另带 id() / name() / description() 三个访问器；\n'
      + '3. 语义差异：tool_info() 的 name 为空时，McpToolCard 回退空串（卡片的 name 即工具名，无语义上的 id 回退），ToolCard 回退 id。\n\n'
      + '路由信息：\n'
      + '1. server_name = MCP server 名，server_id = server 标识（client 的 list_tools 从 config.server_id 回填，宿主按 server 路由）；\n'
      + '2. id 为复合 id serverId.serverName.toolName（ToolMgr 注册时设置，刚列出的卡片为空）；\n'
      + '3. id / server_id 为空时序列化跳过该 key。\n\n'
      + 'tool_info() 生成 McpToolInfo（带 server_name 的 function 描述）。',
    highlight: true,
    detailLinks: { ToolCard: 'type-tool-card', BaseCard: 'type-base-card', McpToolInfo: { id: 'type-tool-info', def: 'McpToolInfo' }, McpClient: 'type-mcp-client', stdio: { id: 'type-mcp-client-impls', def: 'StdioMcpClient' }, streamable_http: { id: 'type-mcp-client-impls', def: 'StreamableHttpMcpClient' }, sse: { id: 'type-mcp-client-impls', def: 'SseClient' }, openapi: { id: 'type-mcp-client-impls', def: 'OpenApiClient' }, playwright: { id: 'type-mcp-client-impls', def: 'PlaywrightClient' }, OpenApiClient: { id: 'type-mcp-client-impls', def: 'OpenApiClient' } },
    request: [],
    response: [],
    fields: [
      { name: 'base', type: 'BaseCard', link: 'type-base-card', desc: '身份基卡（id / name / description；serde(flatten) 平铺到 JSON 顶层——id 为复合 id serverId.serverName.toolName，注册时设置、刚列出为空且空则跳过 key）' },
      { name: 'server_name', type: 'String', desc: 'MCP server 名（MCP 特有）' },
      { name: 'server_id', type: 'String', desc: 'server 标识（client list_tools 从 config.server_id 回填，宿主按 server 路由；空则序列化跳过）' },
      { name: 'input_params', type: 'serde_json::Value', desc: '参数 JSON Schema（wire key input_params）' },
    ],
    methods: [
      { name: 'id()', params: '无', returns: '&str', desc: '读 base.id（复合 id）' },
      { name: 'name()', params: '无', returns: '&str', desc: '读 base.name（工具名）' },
      { name: 'description()', params: '无', returns: '&str', desc: '读 base.description' },
      { name: 'tool_info()', params: '无', returns: 'McpToolInfo', returnsLinks: { McpToolInfo: { id: 'type-tool-info', def: 'McpToolInfo' } }, desc: '生成 LLM 视角 function 描述（+server_name）；name 空回退空串' },
    ],
    methodsNote: '方法数量差异分析：ToolCard 有 6 个方法而 McpToolCard 是 4 个——两侧定位不同：ToolCard 是注册表侧身份卡（字段私有 → getter + new/with_params 工厂），McpToolCard 是传输侧原始快照卡（base 组合 + 字段 pub 直接访问、serde/字面量构造），getter 只补 Java 继承形态的访问路径。',
    java: {
      name: 'McpToolCard（类，extends ToolCard）',
      location: 'MCP client listTools() 返回值（JNI nativeListTools 路径）',
      def: 'openjiuwen_src/.../core/foundation/tool/mcp/McpToolCard.java:26',
      note: 'Java 侧继承 ToolCard（Java 类，无对应页面）；Rust 侧以 base: BaseCard 组合 + serde(flatten) 平铺镜像继承链，字段与 JSON 键一一对应。',
      noteLinks: { BaseCard: 'type-base-card' },
    },
  },

{
    id: 'type-mcp-tool',
    module: '外部接口',
    name: 'McpTool（MCP 工具实现）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/foundation/tool/mcp/mod.rs:349',
    summary: 'Tool trait 的 MCP 实现：包装 MCP client 的工具为标准 Tool，invoke 走 call_tool，不支持流式。',
    detail: 'McpTool 是 Tool trait 的 MCP 实现：把 MCP client 的工具包装成注册表可用的标准 Tool。\n\n'
      + '内部持有四个组件：\n'
      + '1. client：存活的 MCP client（invoke 最终走 call_tool）；\n'
      + '2. tool_card：注册表用的 ToolCard（复合 tool_id serverId.serverName.toolName 作 id，name / description / input_params 来自原始卡）；\n'
      + '3. mcp_card：原始 McpToolCard——flatten 后的 ToolCard 会丢掉 server_id / server_name，保留原卡供 duplex mcp.task 直连链路构建 AsyncMcpTool 包装（McpTaskToolCards::upgrade + requires_task_mode 需要正确的 server_id）；\n'
      + '4. task_client：注册点携带的 task 能力视图（Option）——sse / streamable_http 门面路径为 Some（门面自身的 McpTaskClientCapabilities impl，带 lock / 超时 / 重连 + 读重放）；其余 provider 为 None，duplex 适配器现包 McpTaskClient fallback。\n\n'
      + '执行语义：\n'
      + '1. invoke：input_params 非空时先 format_with_schema 校验/格式化入参，然后 client.call_tool(name, args)，返回 {"result": <text>}；失败报 ToolMcpExecutionError；\n'
      + '2. invoke_as_stream：不支持流式，返回 ToolStreamNotSupported；\n'
      + '3. as_mcp_tool()：返回 Some(self)——Tool trait 受控下转的 MCP 覆写点。',
    highlight: true,
    detailLinks: { Tool: 'type-tool-trait', ToolCard: 'type-tool-card', McpToolCard: 'type-mcp-tool-card', McpTaskToolCards: 'type-mcp-task-tool-cards', AsyncMcpTool: 'type-async-mcp-tool', ToolMcpExecutionError: 'type-status-code', ToolStreamNotSupported: 'type-status-code', McpClient: 'type-mcp-client' },
    request: [],
    response: [],
    fields: [
      { name: 'client', type: 'Arc<dyn McpClient>', typeLinks: { McpClient: 'type-mcp-client' }, desc: '存活的 MCP client，invoke 走 call_tool' },
      { name: 'tool_card', type: 'ToolCard', link: 'type-tool-card', desc: '注册表身份卡（复合 tool_id 作 id）' },
      { name: 'mcp_card', type: 'McpToolCard', link: 'type-mcp-tool-card', desc: '原始 MCP 卡，保留 server_id / server_name' },
      { name: 'task_client', type: 'Option<Arc<dyn McpTaskClientCapabilities>>', typeLinks: { McpTaskClientCapabilities: 'type-mcp-task-client-capabilities' }, desc: '注册点携带的 task 视图（门面路径 Some，其余 None）' },
    ],
    methodsTitle: 'McpTool 自有方法',
    methods: [
      { name: 'new(client, card, tool_id, task_client)', params: 'Arc<dyn McpClient>, McpToolCard, String, Option<Arc<dyn McpTaskClientCapabilities>>', paramsLinks: { McpClient: 'type-mcp-client', McpToolCard: 'type-mcp-tool-card', McpTaskClientCapabilities: 'type-mcp-task-client-capabilities' }, returns: 'Self', desc: '构造：ToolCard 以复合 tool_id 作 id，input_params 从原卡复制；task_client 为注册点携带的 task 视图（无则 None）', descLinks: { ToolCard: 'type-tool-card' } },
      { name: 'client()', params: '无', returns: '&Arc<dyn McpClient>', returnsLinks: { McpClient: 'type-mcp-client' }, desc: '取底层 MCP client' },
      { name: 'task_client()', params: '无', returns: 'Option<&Arc<dyn McpTaskClientCapabilities>>', returnsLinks: { McpTaskClientCapabilities: 'type-mcp-task-client-capabilities' }, desc: '取注册点携带的 task 视图（门面路径 Some；None 时 duplex 适配器现包 McpTaskClient）', descLinks: { McpTaskClient: 'type-mcp-task-client' } },
      { name: 'mcp_card()', params: '无', returns: '&McpToolCard', returnsLinks: { McpToolCard: 'type-mcp-tool-card' }, desc: '取原始 MCP 卡' },
    ],
    methodsGroups: [
      {
        title: 'Tool trait 实现（impl Tool for McpTool）',
        rows: [
          { name: 'card()', params: '无', returns: '&ToolCard', returnsLinks: { ToolCard: 'type-tool-card' }, desc: '返回注册表身份卡（trait 无默认实现，必须提供）', descLinks: { Tool: 'type-tool-trait' } },
          { name: 'invoke(inputs)', params: 'serde_json::Value', returns: 'Result<serde_json::Value, BaseError>', desc: 'schema 校验后 call_tool，返回 {"result": <text>}；失败报 ToolMcpExecutionError（trait 无默认实现，必须提供）', descLinks: { call_tool: { id: 'type-mcp-client', method: 'call_tool(tool_name, arguments, timeout)' }, ToolMcpExecutionError: 'type-status-code' } },
          { name: 'invoke_as_stream(inputs)', params: 'serde_json::Value', returns: 'Vec<Result<serde_json::Value, BaseError>>', desc: '不支持流式，返回 ToolStreamNotSupported（覆写 trait 默认实现）', descLinks: { ToolStreamNotSupported: 'type-status-code' } },
          { name: 'as_mcp_tool()', params: '无', returns: 'Option<&McpTool>', desc: '受控下转覆写：Some(self)（覆写 trait 默认 None）' },
        ],
      },
    ],
    examples: [
      {
        text: '真实调用点：jiuwen-va/crates/jiuwenva-host/src/tools/mcp.rs:98-107（connect_one 内）。list_tools 拿到原始卡片后逐工具包装为 McpTool（Tool trait 的 MCP 实现）。复合 id = serverId.serverName.toolName：跨 server 同名工具也能唯一寻址。第 4 参 None：宿主路径无注册点 task 视图，duplex 适配器 fallback 现包。',
        links: { Tool: 'type-tool-trait' },
        code: 'let mut tools = Vec::new();\nfor card in cards {\n    let tool_id = format!("{}.{}.{}", server_id, server_name, card.name());\n    let mcp_tool = McpTool::new(Arc::clone(&client), card, tool_id, None);\n    log::info!("[mcp]   + tool \'{}\' from \'{server_name}\'", mcp_tool.card().name());\n    tools.push(Arc::new(mcp_tool) as Arc<dyn Tool>);\n}\nOk(tools)',
      },
      {
        text: '之后 bbp_demo 把 tools 挂入 Runner::global()（add_tool / add_tool_with_id）与 agent.add_tool_shared(card)；执行时经 duplex 适配器按需升级 AsyncMcpTool。',
        links: { AsyncMcpTool: 'type-async-mcp-tool' },
      },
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
    highlight: true,
    top: true,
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
    detailLinks: { McpTaskToolCard: 'type-mcp-task-tool-card', McpClient: 'type-mcp-client', McpTaskClientCapabilities: 'type-mcp-task-client-capabilities', ToolCard: 'type-tool-card', McpAsyncTaskContext: 'type-mcp-async-task-context', Tool: 'type-tool-trait', McpTool: 'type-mcp-tool', ToolStreamNotSupported: 'type-status-code' },
    request: [],
    response: [],
    fields: [
      { name: 'card', type: 'McpTaskToolCard', link: 'type-mcp-task-tool-card', desc: '扩展卡（携带 task_support）' },
      { name: 'tool_card', type: 'ToolCard', link: 'type-tool-card', desc: 'LLM / 注册表视角卡' },
      { name: 'client', type: 'Arc<dyn McpClient>', typeLinks: { McpClient: 'type-mcp-client' }, desc: '基础 client 视图（直连 tools/call）' },
      { name: 'task_client', type: 'Arc<dyn McpTaskClientCapabilities>', typeLinks: { McpTaskClientCapabilities: 'type-mcp-task-client-capabilities' }, desc: 'task 能力视图（step-wise task RPC）' },
    ],
    methodsTitle: 'AsyncMcpTool 自有方法',
    methods: [
      { name: 'new(client, card, task_client)', params: 'Arc<dyn McpClient>, McpTaskToolCard, Option<Arc<dyn McpTaskClientCapabilities>>', paramsLinks: { McpClient: 'type-mcp-client', McpTaskToolCard: 'type-mcp-task-tool-card', McpTaskClientCapabilities: 'type-mcp-task-client-capabilities' }, returns: 'Result<Self, BaseError>', desc: '构造：require_capabilities 校验 task 能力；tool_id 取 card.base.id（空则 name）' },
      { name: 'client()', params: '无', returns: '&Arc<dyn McpClient>', returnsLinks: { McpClient: 'type-mcp-client' }, desc: '取基础 client 视图' },
      { name: 'task_client()', params: '无', returns: '&Arc<dyn McpTaskClientCapabilities>', returnsLinks: { McpTaskClientCapabilities: 'type-mcp-task-client-capabilities' }, desc: '取 task 能力视图' },
      { name: 'invoke_with_kwargs(inputs, kwargs)', params: 'Value, AsyncTaskKwargs', paramsLinks: { AsyncTaskKwargs: { id: 'type-async-mcp-tool', def: 'AsyncTaskKwargs' } }, returns: 'Result<Value, BaseError>', desc: '完整入口：task/直连分支 + 归一 + response_meta 回灌' },
      { name: 'maybe_invoke_async_task(arguments, request_meta, kwargs, controller, sink, timeout)', nameLinks: { 'maybe_invoke_async_task(arguments, request_meta, kwargs, controller, sink, timeout)': { id: 'type-async-mcp-tool', ex: 'miat-1' } }, params: 'Value, Option<&Value>, AsyncTaskKwargs, Arc<DuplexController>, Option<Arc<dyn McpAsyncTaskResultSink>>, f32', paramsLinks: { AsyncTaskKwargs: { id: 'type-async-mcp-tool', def: 'AsyncTaskKwargs' }, McpAsyncTaskResultSink: 'type-mcp-async-task-result-sink' }, returns: 'Result<Value, BaseError>', desc: '【私有】task 模式入口：构造 McpAsyncTaskContext（占位 pending-N 任务 id、可选 session/sink/prompts）→ 接委派桥 → 发动 step-wise task RPC（方法名可点，跳下方 ①-④ 分步详解）', descLinks: { McpAsyncTaskContext: 'type-mcp-async-task-context' } },
      { name: 'bind_delegation_bridge_if_needed(ctx, kwargs)', params: '&Arc<McpAsyncTaskContext>, &AsyncTaskKwargs', paramsLinks: { McpAsyncTaskContext: 'type-mcp-async-task-context', AsyncTaskKwargs: { id: 'type-async-mcp-tool', def: 'AsyncTaskKwargs' } }, returns: '()', desc: '【私有】session id 携带 delegate 中缀时接线委派桥' },
      { name: 'call_tool_direct(request_meta, arguments, timeout)', params: 'Option<&Value>, &Value, f32', returns: 'Result<Value, BaseError>', desc: '【私有】直连 tools/call：走 task_client 的 call_tool_with_meta，让 _meta 往返' },
      { name: 'requires_task_mode(kwargs)', params: '&AsyncTaskKwargs', paramsLinks: { AsyncTaskKwargs: { id: 'type-async-mcp-tool', def: 'AsyncTaskKwargs' } }, returns: 'bool', desc: '【私有】force_mcp_tasks 或 card.task_support=required 时走任务模式' },
      { name: 'drain_into_sink(kwargs, response_meta)', params: '&AsyncTaskKwargs, &Value', paramsLinks: { AsyncTaskKwargs: { id: 'type-async-mcp-tool', def: 'AsyncTaskKwargs' } }, returns: '()', desc: '【私有】response_meta 写回共享 sink map（无 sink 或 meta 为空则跳过；若 mutex 被 panic 线程污染（poisoned）——lock 返回 Err——记 warn 日志并跳过写入）' },
      { name: 'resolve_normalized_invoke_result(normalized, kwargs)', params: 'normalizer::Normalized, &AsyncTaskKwargs', paramsLinks: { AsyncTaskKwargs: { id: 'type-async-mcp-tool', def: 'AsyncTaskKwargs' } }, returns: 'Result<Value, BaseError>', desc: '【私有】先 drain_into_sink；normalized.error 时转 ToolMcpExecutionError，否则返回归一 content', descLinks: { ToolMcpExecutionError: 'type-status-code' } },
    ],
    methodsGroups: [
      {
        title: 'Tool trait 实现（impl Tool for AsyncMcpTool）',
        rows: [
          { name: 'card()', params: '无', returns: '&ToolCard', returnsLinks: { ToolCard: 'type-tool-card' }, desc: '返回注册表视角卡（trait 无默认实现，必须提供）', descLinks: { Tool: 'type-tool-trait' } },
          { name: 'as_async_mcp_tool()', params: '无', returns: 'Option<&AsyncMcpTool>', desc: '受控下转覆写：Some(self)（覆写 trait 默认 None）' },
          { name: 'invoke(inputs)', params: 'Value', returns: 'Result<Value, BaseError>', desc: '默认 kwargs = 直连模式（trait 无默认实现，必须提供）', descLinks: { Tool: 'type-tool-trait' } },
          { name: 'invoke_as_stream(inputs)', params: 'Value', returns: 'Vec<Result<Value, BaseError>>', desc: '不支持流式，返回 ToolStreamNotSupported（覆写 trait 默认实现）', descLinks: { ToolStreamNotSupported: 'type-status-code' } },
        ],
      },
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
    examplesTitle: '详解',
    foldCode: true,
    examples: [
      {
        text: 'invoke_with_kwargs 是 AsyncMcpTool 的核心入口（Tool trait 的 invoke() 用默认 kwargs 委托进来）。第 1-2 步：入参归一（null/非对象 → 空 Map）+ schema 校验/格式化——card.base.input_params 非空时 format_with_schema_full 做校验/格式化（失败回退原值）；skip_none_value 再清掉 None 字段（缺省 true 即清理）。',
        links: { Tool: 'type-tool-trait' },
        code: 'let inputs_ref = if inputs.is_null() || !inputs.is_object() {\n    Value::Object(Map::new())\n} else {\n    inputs\n};\n\nlet mut arguments = inputs_ref;\nlet input_params = &self.card.base.input_params;\nif !input_params.is_null() && input_params.is_object() {\n    if !input_params.as_object().unwrap().is_empty() {\n        let skip_validate = kwargs.skip_inputs_validate;\n        let formatted =\n            format_with_schema_full(&arguments, input_params, false, skip_validate)\n                .unwrap_or_else(|_| arguments.clone());\n        arguments = if formatted.is_null() || !formatted.is_object() {\n            Value::Object(Map::new())\n        } else {\n            formatted\n        };\n        if kwargs.skip_none_value {\n            let cleaned = remove_none_values(&arguments);\n            arguments = if cleaned.is_null() || !cleaned.is_object() {\n                Value::Object(Map::new())\n            } else {\n                cleaned\n            };\n        }\n    }\n}',
      },
      {
        text: '第 3 步：requires_task_mode 分支——force_mcp_tasks 或 card.task_support=required → task 模式：强制要 controller（缺失报 ToolMcpExecutionError），然后 maybe_invoke_async_task（构造 McpAsyncTaskContext 占位 pending-N → 接委派桥 → spawn step-wise task RPC，展开见下面两段），返回 null 视为启动失败；否则直连 call_tool_direct（task_client.call_tool_with_meta，让 _meta 往返）。',
        links: { ToolMcpExecutionError: 'type-status-code', McpAsyncTaskContext: 'type-mcp-async-task-context', maybe_invoke_async_task: { id: 'type-async-mcp-tool', method: 'maybe_invoke_async_task(arguments, request_meta, kwargs, controller, sink, timeout)' }, call_tool_direct: { id: 'type-async-mcp-tool', method: 'call_tool_direct(request_meta, arguments, timeout)' } },
        code: 'let request_meta = kwargs.request_meta.clone();\nlet timeout = kwargs.timeout\n    .unwrap_or(crate::foundation::tool::mcp::NO_TIMEOUT);\n\nlet raw_result = if self.requires_task_mode(&kwargs) {\n    let controller = kwargs.controller.as_ref().ok_or_else(|| {\n        build_error(\n            StatusCode::ToolMcpExecutionError,\n            format!(\n                "reason=taskSupport requires async MCP task configuration (controller), method=invoke, card={}",\n                self.card.base.name()\n            ),\n        )\n    })?;\n    let async_result = self\n        .maybe_invoke_async_task(\n            arguments,\n            request_meta.as_ref(),\n            kwargs.clone(),\n            controller.clone(),\n            kwargs.sink.clone(),\n            timeout,\n        )\n        .await?;\n    if async_result.is_null() {\n        return Err(build_error(\n            StatusCode::ToolMcpExecutionError,\n            format!(\n                "reason=async MCP task launch failed, method=invoke, card={}",\n                self.card.base.name()\n            ),\n        ));\n    }\n    async_result\n} else {\n    self.call_tool_direct(request_meta.as_ref(), &arguments, timeout)\n        .await?\n};',
      },
      {
        exId: 'miat-1',
        text: 'maybe_invoke_async_task 展开（①-④）\n\n**① 构造任务上下文**\n占位 pending-N 任务 id 构造 McpAsyncTaskContext（session / sink 可选，缺省时各发布面空转，不 fail-fast）。',
        links: { McpAsyncTaskContext: 'type-mcp-async-task-context', maybe_invoke_async_task: { id: 'type-async-mcp-tool', method: 'maybe_invoke_async_task(arguments, request_meta, kwargs, controller, sink, timeout)' } },
        code: 'let prompts = kwargs.prompts.clone();\nlet session = kwargs.session.clone();\n\nlet placeholder_task_id = format!("pending-{}", new_placeholder_id());\nlet ctx = McpAsyncTaskContext::new(\n    self.card.base.name().to_string(),\n    session,\n    controller,\n    Some(placeholder_task_id.clone()),\n    sink,\n    prompts,\n);',
      },
      {
        exId: 'miat-2',
        text: '**② 接委派桥**\n按需 bind_delegation_bridge_if_needed 接委派桥（桥字段语义见 AsyncDelegationBridge 页）。',
        links: { bind_delegation_bridge_if_needed: { id: 'type-async-mcp-tool', method: 'bind_delegation_bridge_if_needed(ctx, kwargs)' }, AsyncDelegationBridge: 'type-async-delegation-bridge' },
        code: 'Self::bind_delegation_bridge_if_needed(&ctx, &kwargs).await;',
      },
      {
        exId: 'miat-3',
        text: '**③ 创建任务**\ncreate_task 创建任务——失败记 error 日志、ctx.unregister() 后返回 Ok(null)，由调用方转"launch failed"错误。',
        links: { create_task: { id: 'type-mcp-task-client-capabilities', method: 'create_task(tool_name, arguments, meta, timeout)' } },
        code: 'let initial_task = match self\n    .task_client\n    .create_task(self.card.base.name(), &arguments, request_meta, timeout)\n    .await\n{\n    Ok(t) => t,\n    Err(e) => {\n        log::error!(\n            "[MCP-ASYNC] createTask failed tool={}: {}",\n            self.card.base.name(),\n            e\n        );\n        ctx.unregister().await;\n        return Ok(Value::Null);\n    }\n};',
      },
      {
        exId: 'miat-4',
        text: '**④ 终态快路径**\ncreate 返回即终态且带 final_result 时不再 spawn 后台轮询，直接 unregister + resolve_normalized_invoke_result 归一返回（null 内容给空 ANSWER 信封）。',
        links: { resolve_normalized_invoke_result: { id: 'type-async-mcp-tool', method: 'resolve_normalized_invoke_result(normalized, kwargs)' } },
        code: 'if initial_task.status.is_terminal() && initial_task.final_result.is_some() {\n    ctx.unregister().await;\n    let direct_content = self.resolve_normalized_invoke_result(\n        normalizer::normalize(initial_task.final_result.as_ref().unwrap()),\n        &kwargs,\n    )?;\n    return Ok(if direct_content.is_null() {\n        serde_json::json!({"output": "", "result_type": ResultTypeKeys::ANSWER})\n    } else {\n        direct_content\n    });\n}',
      },
      {
        exId: 'miat-5',
        text: '**⑤ 换真实任务 id**\nctx.rebind_task_id 换成真实 task id。',
        code: 'let mcp_task_id = initial_task.task_id.clone();\nctx.rebind_task_id(Some(mcp_task_id.clone())).await;',
      },
      {
        exId: 'miat-6',
        text: '**⑥ 后台 runner**\ntokio::spawn 后台 runner——mcp_async_task_runner::poll_until_terminal 轮询到终态，finally unregister；handle 存 ctx 供 cancel 时 abort。',
        links: { mcp_async_task_runner: 'type-mcp-async-task-runner' },
        code: 'let task_client = Arc::clone(&self.task_client);\nlet ctx_clone = Arc::clone(&ctx);\nlet tool_name = self.card.base.name().clone();\nlet join = tokio::spawn(async move {\n    mcp_async_task_runner::poll_until_terminal(\n        task_client.as_ref(),\n        initial_task,\n        Arc::clone(&ctx_clone),\n        timeout,\n    )\n    .await;\n    ctx_clone.unregister().await;\n});\nctx.bind_executor_thread(join).await;\n\nlog::info!(\n    "[MCP-ASYNC] launched task={} tool={} in background",\n    mcp_task_id,\n    tool_name\n);',
      },
      {
        exId: 'miat-7',
        text: '**⑦ 返回占位信封**\ndelegated 模式（A2A 通道）注册 deferred handoff settle 并返回 async_handoff_placeholder（"进度将通过 A2A 通道送达"）；否则 async_placeholder（"结果将通过独立通道送达"）。',
        code: 'if ctx.is_delegated_mode().await {\n    if let Some(a2a_task_id) = deferred_a2a_handoff_settle::current_a2a_task_id() {\n        if !a2a_task_id.trim().is_empty() {\n            deferred_a2a_handoff_settle::register(&a2a_task_id);\n        }\n    }\n    return Ok(async_handoff_placeholder(\n        &mcp_task_id,\n        &format!(\n            "异步 MCP 任务已启动，进度将通过 A2A 通道送达。任务ID: {}",\n            mcp_task_id\n        ),\n    ));\n}\nOk(async_placeholder(\n    Some(&mcp_task_id),\n    &format!(\n        "异步任务已启动，结果将通过独立通道送达。任务ID: {}",\n        mcp_task_id\n    ),\n    false,\n))',
      },
      {
        text: '第 4-5 步：result_mapper::map 把 SDK CallToolResult 映射成归一契约（tool_name/text/content/structured_content/is_error/_meta；聚合 text 让多块结果拼成 joined text；非 CallToolResult 形态原样透传）→ normalizer::normalize → resolve_normalized_invoke_result：先 drain_into_sink 回灌 response_meta，error 转 ToolMcpExecutionError，否则返回归一 content。',
        links: { CallToolResult: { id: 'type-mcp-task-json-rpc', def: 'CallToolResult' }, ToolMcpExecutionError: 'type-status-code', resolve_normalized_invoke_result: { id: 'type-async-mcp-tool', method: 'resolve_normalized_invoke_result(normalized, kwargs)' }, drain_into_sink: { id: 'type-async-mcp-tool', method: 'drain_into_sink(kwargs, response_meta)' } },
        code: 'let raw_result = result_mapper::map(self.card.base.name(), &raw_result);\nlet normalized = normalizer::normalize(&raw_result);\nself.resolve_normalized_invoke_result(normalized, &kwargs)',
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
    path: 'crates/openjiuwen-core/src/foundation/tool/mcp/mod.rs:98',
    summary: '基础 MCP client trait：连接/断开、工具列举（McpToolCard）、工具调用（call_tool）、资源读写。',
    detail: 'McpClient 是基础 MCP client 协议 trait：连接管理、工具列举与调用、资源读写。\n\n'
      + '默认实现：get_tool_info 扫描 list_tools 找同名工具；list_resources 返回空；read_resource 返回不支持错误。\n\n'
      + '传输实现：五个内置实现（stdio / streamable_http / sse / openapi / playwright，见内置 MCP client 实现合集）；宿主可经 register_provider 注入 SDK override。\n\n'
      + 'Provider 注册表（模块函数）：register_provider / has_provider / create_client——注册表是 OnceLock 惰性初始化：第一次查表时由 provider_map 的初始化闭包硬编码 insert 五个内置 provider（不经过 register_provider），内置类型（stdio / streamable_http / sse / openapi / playwright）由此解析；register_provider 是独立的 override SPI（宿主覆盖/添加条目用，当前生产无调用方、JNI 桥也未暴露注册入口），未知类型报 ToolMcpClientNotSupported。\n\n'
      + '关系：McpTool.invoke 通过本 trait 的 call_tool 执行；list_tools 返回原始 McpToolCard（ToolMgr 再包装为 McpTool 注册）。\n\n'
      + '九方法覆盖矩阵：\n'
      + '1. 必实现 5 个（connect / disconnect / list_tools / call_tool / server_path）——trait 无默认体，五个实现各自独立写自己的实现（编译强制，如 connect：stdio 是 spawn 子进程 + rmcp 握手，sse 是 HTTP 建连）\n'
      + '2. list_resources / read_resource（MCP Resources 特性：server 暴露的可读数据对象——如文件 file:///workspace/config.yaml、日志 file:///logs/app.log、数据库记录 db://users/42 等，只读不执行；URI 寻址，resources/list 列举、resources/read 读内容）由 HTTP 系覆写——sse 系走真实 RPC，openapi 覆写为恒空占位，playwright 转发 delegate；stdio / streamable_http 走默认（空 / 不支持）\n'
      + '3. send_custom_request 由 rmcp 系（stdio / streamable_http）与补齐后的 sse 覆写，openapi 默认不支持，playwright 转发 delegate（能力取决于 delegate）\n'
      + '4. get_tool_info 全部走默认（扫 list_tools）。',
    highlight: true,
    detailLinks: { create_client: 'fn-mcp-client-factory', register_provider: 'fn-mcp-register-provider', has_provider: 'fn-mcp-client-factory', McpTool: 'type-mcp-tool', McpToolCard: 'type-mcp-tool-card', ToolMcpClientNotSupported: 'type-status-code', stdio: { id: 'type-mcp-client-impls', def: 'StdioMcpClient' }, streamable_http: { id: 'type-mcp-client-impls', def: 'StreamableHttpMcpClient' }, sse: { id: 'type-mcp-client-impls', def: 'SseClient' }, openapi: { id: 'type-mcp-client-impls', def: 'OpenApiClient' }, playwright: { id: 'type-mcp-client-impls', def: 'PlaywrightClient' } },
example: '// 真实调用点：jiuwen-va/crates/jiuwenva-host/src/tools/mcp.rs:80-96（connect_one 内）\n// create_client 产出 Arc<dyn McpClient> 后按协议建连与列举\nlet client = create_client(cfg).map_err(|e| {\n    anyhow::anyhow!(\"server \'{server_name}\' create_client error: {e}\")\n})?;\n// retry=1, timeout=30s（npx stdio 冷启动较慢）\nmatch client.connect(1, 30.0).await {\n    Ok(true) => {}\n    Ok(false) => anyhow::bail!(\"server \'{server_name}\' connect returned false\"),\n    Err(e) => anyhow::bail!(\"server \'{server_name}\' connect error: {e}\"),\n}\n\nlet cards = client\n    .list_tools(NO_TIMEOUT)\n    .await\n    .map_err(|e| anyhow::anyhow!(\"server \'{server_name}\' list_tools error: {e}\"))?;\n// cards: Vec<McpToolCard> → 逐工具包装 McpTool 挂入注册表',
    request: [],
    response: [],
    methods: [
      { name: 'connect(retry_times, timeout)', params: 'u32, f32', returns: 'Result<bool, BaseError>', desc: '连接 MCP server，成功返回 true' },
      { name: 'disconnect(timeout)', params: 'f32', returns: 'Result<bool, BaseError>', desc: '断开连接' },
      { name: 'list_tools(timeout)', params: 'f32', returns: 'Result<Vec<McpToolCard>, BaseError>', returnsLinks: { McpToolCard: 'type-mcp-tool-card' }, desc: '列举 server 暴露的全部工具（原始卡片）' },
      { name: 'call_tool(tool_name, arguments, timeout)', params: '&str, &serde_json::Value, f32', returns: 'Result<McpToolResult, BaseError>', returnsLinks: { McpToolResult: 'type-mcp-tool-result' }, desc: '按名调用工具，返回紧凑结果内容' },
      { name: 'server_path()', params: '无', returns: '&str', desc: 'server 路径 / 标识（日志用；无默认实现，具体 client 必须提供）' },
      { name: 'get_tool_info(tool_name, timeout)', params: '&str, f32', returns: 'Result<Option<McpToolCard>, BaseError>', returnsLinks: { McpToolCard: 'type-mcp-tool-card' }, desc: '单工具信息；默认实现扫描 list_tools 找同名' },
      { name: 'list_resources(timeout)', params: 'f32', returns: 'Result<Vec<serde_json::Value>, BaseError>', desc: '列举资源；默认实现返回空' },
      { name: 'read_resource(uri, timeout)', params: '&str, f32', returns: 'Result<Vec<serde_json::Value>, BaseError>', desc: '按 URI 读资源；默认实现返回不支持' },
      { name: 'send_custom_request(method, params, timeout)', params: '&str, &serde_json::Value, f32', returns: 'Result<serde_json::Value, BaseError>', desc: '任意 MCP JSON-RPC 请求（tasks/get、tasks/update 等扩展方法；core 不解释 task 语义）；默认实现返回不支持，具体 client 需覆写 opt-in' },
    ],
    java: {
      name: 'McpClient（interface）',
      location: 'McpTool / ToolMgr / ResourceMgr 的 MCP 资源链路',
      def: 'openjiuwen_src/.../core/foundation/tool/mcp/McpClient.java:17',
      note: '方法集对应；provider 注册表对应 McpClientFactory（Rust 显式注册替代 ServiceLoader 发现）。',
    },
  },

{
    id: 'type-mcp-task-state',
    module: '内部数据结构',
    name: 'McpTaskState（MCP task 快照）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/foundation/tool/mcp/task/mcp_task_state.rs:15',
    summary: 'MCP task 状态快照（tasks/get 或任务创建返回）：状态 + 轮询间隔 + 输入请求 + 最终结果。',
    highlight: true,
    detail: 'MCP task 状态快照——tasks/get 或 create_task 的返回类型。'
      + '字段名跟随 MCP Tasks 扩展规范（io.modelcontextprotocol/tasks）；早期草案服务端返回的是不带 Ms 后缀的旧字段名 pollInterval / ttl（规范名为 pollIntervalMs / ttlMs），由 McpTaskJsonRpc 容错解析（两套都认，新名优先、旧名回退）。\n\n'
      + 'pending_user_choice：完成后进度应结算为 input_required 的标志（用户选择场景）。',
    detailLinks: { McpTaskJsonRpc: 'type-mcp-task-json-rpc' },
    request: [],
    response: [],
    fields: [
      { name: 'task_id', type: 'String', desc: '任务标识（构造时不可为空）' },
      { name: 'status', type: 'McpTaskStatus', link: { id: 'type-mcp-task-state', def: 'McpTaskStatus' }, desc: '任务状态：working / input_required / completed / failed / cancelled' },
      { name: 'status_message', type: 'Option<String>', desc: '状态附加消息（None 不序列化）' },
      { name: 'poll_interval_ms', type: 'u64', desc: '建议轮询间隔；new() 里 0 → 1000' },
      { name: 'ttl_ms', type: 'Option<u64>', desc: '任务存活时长（None 不序列化）' },
      { name: 'input_requests', type: 'serde_json::Value', desc: '输入请求（elicitation）；new() 里 null → 空 object' },
      { name: 'final_result', type: 'Option<serde_json::Value>', desc: '最终结果（完成时）' },
      { name: 'pending_user_choice', type: 'Option<bool>', desc: '完成后进度应结算为 input_required 的标志' },
    ],
    methods: [
      { name: 'new(task_id, status, status_message, poll_interval_ms, ttl_ms, input_requests, final_result)', params: 'String, McpTaskStatus, Option<String>, u64, Option<u64>, Value, Option<Value>', paramsLinks: { McpTaskStatus: { id: 'type-mcp-task-state', def: 'McpTaskStatus' } }, returns: 'Self', desc: '构造：task_id 空则 panic；poll_interval_ms==0 → 1000；input_requests null → 空 object' },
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
    id: 'type-mcp-tool-result',
    module: '内部数据结构',
    name: 'McpToolResult（MCP 工具紧凑结果）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/foundation/tool/mcp/mod.rs:77',
    summary: 'MCP 工具调用的紧凑结果表示（untagged 枚举）：Text 纯文本 / Other 已字符串化的非文本。',
    detail: 'MCP 工具调用的紧凑结果表示（untagged serde 枚举，JSON 上就是裸字符串）：\n'
      + '1. Text(String)：纯文本结果（最常见）；\n'
      + '2. Other(String)：非文本结果（图片占位、原始数据等），已经字符串化。\n\n'
      + 'into_string() 统一取出字符串——McpClient::call_tool 的返回值类型，McpTool.invoke 用它拼出 {"result": <text>}。',
    highlight: true,
    detailLinks: { McpClient: 'type-mcp-client', McpTool: 'type-mcp-tool' },
    request: [],
    response: [],
    methods: [
      { name: 'into_string()', params: '无', returns: 'String', desc: '两个变体统一取字符串（Text / Other 都直接解出 s）' },
    ],
  },


{
    id: 'type-mcp-task-tool-cards',
    highlight: true,
    module: '内部类',
    name: 'McpTaskToolCards（task 卡升级与注册表）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/foundation/tool/mcp/task/mcp_task_tool_cards.rs:15',
    summary: 'task 卡工具集：TASK_SUPPORT_BY_TOOL_ID 注册表 + register_task_support + upgrade。',
    detail: 'task 卡工具集（无字段，函数面）：\n'
      + '1. register_task_support(tool_id, task_support)：登记 taskSupport（StdioMcpClient / StreamableHttpMcpClient 的 list_tools 实现以复合 id 注册——非 McpClient trait 本身，而是这两个覆写 send_custom_request、task RPC 可用的具体 client）；\n'
      + '2. upgrade(base)：McpToolCard → McpTaskToolCard（从注册表按 base.id 回填 task_support，无登记则为 None）；\n'
      + '3. TASK_SUPPORT_BY_TOOL_ID：进程级注册表（OnceLock<Mutex<HashMap>>）。\n\n'
      + '消费点：McpTool 保留 mcp_card 正是为了 upgrade 时能带上正确的 server_id；bbp_demo 用它校验 ui_agent 的 taskSupport=required。',
    detailLinks: { StdioMcpClient: { id: 'type-mcp-client-impls', def: 'StdioMcpClient' }, StreamableHttpMcpClient: { id: 'type-mcp-client-impls', def: 'StreamableHttpMcpClient' }, register_task_support: { id: 'type-mcp-task-tool-cards', method: 'register_task_support(tool_id, task_support)' }, McpClient: 'type-mcp-client' },
    fresh: true,
    request: [],
    response: [],
    methods: [
      { name: 'register_task_support(tool_id, task_support)', params: '&str, &str', returns: '无', desc: '登记 taskSupport（空值忽略）' },
      { name: 'upgrade(base)', params: 'McpToolCard', returns: 'McpTaskToolCard', desc: '升级为 task 卡（注册表回填 task_support）', paramsLinks: { McpToolCard: 'type-mcp-tool-card' }, returnsLinks: { McpTaskToolCard: 'type-mcp-task-tool-card' } },
    ],
    defsTitle: '相关结构定义',
    defs: [
      {
        name: 'TASK_SUPPORT_BY_TOOL_ID',
        path: 'foundation/tool/mcp/task/mcp_task_tool_cards.rs:16',
        desc: '进程级 taskSupport 注册表（镜像 Java McpTaskToolCards.TASK_SUPPORT_BY_TOOL_ID，ConcurrentHashMap）：key = 复合 tool_id（serverId.serverName.toolName），value = "required"/"optional"/"forbidden"。StdioMcpClient / StreamableHttpMcpClient 的 list_tools 实现经 register_task_support 写入（非 McpClient trait 本身——写入方是这两个覆写了 send_custom_request、task RPC 可用的具体 client）；upgrade(base) 按 base.id 查询回填。',
        descLinks: { StdioMcpClient: { id: 'type-mcp-client-impls', def: 'StdioMcpClient' }, StreamableHttpMcpClient: { id: 'type-mcp-client-impls', def: 'StreamableHttpMcpClient' }, register_task_support: { id: 'type-mcp-task-tool-cards', method: 'register_task_support(tool_id, task_support)' }, McpClient: 'type-mcp-client' },
        code: 'static TASK_SUPPORT_BY_TOOL_ID: OnceLock<Mutex<HashMap<String, String>>> = OnceLock::new();',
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
    highlight: true,
    detail: '统一 MCP client 门面（框架定义，非三方类型；三方是底层的 rmcp 协议库）。create_client 经 provider 组合的产物——streamable_http / sse 两类 provider 的 create() 产出本门面（内包 raw 传输）；stdio / openapi / playwright 产出 raw client。\n\n'
      + '内部组件：\n'
      + '1. inner：真正干活的传输 client（按 client_type 从五个内置实现里选一个）；\n'
      + '2. task_client：同一传输上的 task 能力适配（McpTaskClient）。注意"门面包装"与"task RPC 可用"是两个维度：本门面只包 sse / streamable_http 两种；task RPC 实际可用的是底层覆写 send_custom_request 的 sse / streamable_http（门面转发 inner）与 stdio（raw 覆写、无门面；仅 stdio server 声明 taskSupport 时可观察）；openapi / playwright 不可用；\n'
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
      + '这个 impl 现在有生产调用方：sse / streamable_http 两个 provider 的 create_with_task_view 在类型擦除前同时产出两个视图，'
      + 'create_client_with_task_view 把它随 client 一起存进 McpServerResource → McpTool（task_client 字段）；duplex 工具升级与 resume 探测优先用这个携带视图，'
      + '拿不到时（stdio / openapi / playwright / 自定义 provider）才 McpTaskClient::new(Arc<dyn McpClient>) 现包（见 McpTaskClient 页）。',
    detailLinks: { ToolMcpClientNotSupported: 'type-status-code', McpTaskClient: 'type-mcp-task-client', McpClient: 'type-mcp-client', McpTaskClientCapabilities: 'type-mcp-task-client-capabilities', mark_mcp_tool_server_needs_refresh: { id: 'type-resource-mgr', method: 'mark_mcp_tool_server_needs_refresh' }, stdio: { id: 'type-mcp-client-impls', def: 'StdioMcpClient' }, streamable_http: { id: 'type-mcp-client-impls', def: 'StreamableHttpMcpClient' }, sse: { id: 'type-mcp-client-impls', def: 'SseClient' }, openapi: { id: 'type-mcp-client-impls', def: 'OpenApiClient' }, playwright: { id: 'type-mcp-client-impls', def: 'PlaywrightClient' } },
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
    methodsNote: '协议方法（connect / disconnect / list_tools / call_tool / get_tool_info / list_resources / read_resource / server_path / send_custom_request）见 McpClient 页；task 方法（create_task / get_task / submit_task_result / fetch_final_result / call_tool_with_meta）见 McpTaskClientCapabilities 页。',
    methodsNoteLinks: { McpClient: 'type-mcp-client', McpTaskClientCapabilities: 'type-mcp-task-client-capabilities' },
    privateMethodsTitle: '内部方法（私有）',
    privateMethods: [
      { name: 'request_timeout_secs()', params: '无', returns: 'f32', desc: 'request_timeout() 的秒级 f32 视图，供协议方法取默认超时用' },
      { name: 'effective_timeout(requested)', params: 'requested: f32', returns: 'f32', desc: 'Java 语义：显式正超时优先；requested ≤ 0 或等于 NO_TIMEOUT 时落回 request_timeout_secs()' },
      { name: 'with_timeout(seconds, future)', params: 'seconds: f32, future: Future<Result<T, BaseError>>', returns: 'Result<T, BaseError>', desc: 'tokio::time::timeout 包装；超时构造 ToolExecutionError（含 server 名与秒数）' },
      { name: 'is_connection_failure(error)', params: 'error: &BaseError', returns: 'bool', desc: '判断错误是否为连接失败类（触发自动重连的判据）' },
      { name: 'reconnect_inner()', params: '无', returns: 'Result<(), BaseError>', desc: '断开后重连底层 inner（MCP-RECONNECT 日志），重连后触发 on_reconnect 刷新回调' },
    ],
    defsTitle: '相关定义',
    defs: [
      {
        name: 'OnReconnect',
        path: 'foundation/tool/mcp/client/sdk_mcp_client.rs:40',
        desc: '重连回调的类型别名（sdk_mcp_client.rs 文件级定义，非 SdkMcpClient 内部）。含义：一个线程安全、可多处共享的回调函数——入参 server_id 字符串、无返回值（类比 Python 的 Callable[[str], None]，Arc = 共享指针，Send + Sync = 可跨线程）。from_config 注入的默认回调会调 Runner::resource_mgr 的 mark_mcp_tool_server_needs_refresh 标记该 server 工具列表刷新。',
        descLinks: { mark_mcp_tool_server_needs_refresh: { id: 'type-resource-mgr', method: 'mark_mcp_tool_server_needs_refresh' } },
        code: 'type OnReconnect = Arc<dyn Fn(String) + Send + Sync>;\n// 参数：server_id；调用时机：传输重连后',
      },
      {
        name: 'set_request_timeout_override_seconds(seconds)',
        path: 'foundation/tool/mcp/client/sdk_mcp_client.rs:220',
        desc: '模块函数：全局覆盖请求超时秒数。',
        code: 'pub fn set_request_timeout_override_seconds(seconds: u64)',
      },
    ],
    analysisTitle: '设计分析（为什么两类并存、双 impl 不冗余）',
    analysis: 'SdkMcpClient 与 McpTaskClient 各自实现 McpClient + McpTaskClientCapabilities 两个 trait，不是冗余，而是"镜像 Java 两个类 + Rust 类型系统的必然"：\n\n'
      + '1. 两个 trait 互相独立，双 impl 是 Rust 的 downcast 替代：McpClient 与 McpTaskClientCapabilities 没有继承关系（都是独立 trait object）。Java 里 client instanceof McpTaskClientCapabilities 一句话就能从同一个对象拿到两个接口视图；Rust 没有跨 trait downcast，Arc<dyn McpClient> 与 Arc<dyn McpTaskClientCapabilities> 互不相通。要让"同一个客户端"同时以两个视图递给调用方（AsyncMcpTool::new 就同时接收 McpClient 视图与 task 能力视图），唯一办法就是同一个具体类型把两个 trait 都 impl 了。\n\n'
      + '2. 两类的分工不同，各自镜像一个 Java 类：SdkMcpClient = 策略门面（镜像 Java SdkMcpClient）——McpClient impl 在委托之外包 lock 串行化 + effective_timeout + 连接失败重连（幂等重放、call_tool 非幂等只重连不重放）；McpTaskClientCapabilities impl 委托给内部 task_client，但同样包 lock / 超时 / 重连——删掉这个 impl 让调用方直接拿 task_client()，等于把重连/超时策略整个绕过去，行为就变了。McpTaskClient = 裸 task RPC 适配器（镜像 Java RustTaskMcpClient，JNI 反射桥）——Capabilities impl 是唯一业务实现点（经 send_custom_request 走 McpTaskRpcSteps）；McpClient impl 是纯 1:1 委托、零策略，这是"一对象两视图"在 Rust 里的实现成本，不是冗余。\n\n'
      + '3. 接线分工：provider（sse / streamable_http）注册的是 SdkMcpClient 门面（镜像 Java McpTaskClientRegistrar 的 live wiring）；注册点在类型擦除前通过 create_with_task_view 同时产出两个视图，随 client 存进 McpServerResource → McpTool——duplex 工具升级与 resume 探测优先用这个携带视图（即门面自身的 task impl），拿不到时（stdio / openapi / playwright / 自定义 provider）才 McpTaskClient::new 现包。\n\n'
      + '唯一"看起来像冗余"的是 McpTaskClient 的 McpClient 纯委托 impl——但它是 Rust 没有 instanceof 的替代方案，删掉它 duplex 就无法给 AsyncMcpTool 同时递两个视图；另一个可能的改法是让 McpTaskClientCapabilities 继承 McpClient（supertrait），但那会偏离 Java 两个接口互相独立的形态，现在的拆法正是逐行镜像 Java 的结果。',
    analysisLinks: { McpClient: 'type-mcp-client', McpTaskClientCapabilities: 'type-mcp-task-client-capabilities', SdkMcpClient: 'type-sdk-mcp-client', McpTaskClient: 'type-mcp-task-client', AsyncMcpTool: 'type-async-mcp-tool', McpTaskRpcSteps: 'type-mcp-task-rpc-steps' },
  },



{
    id: 'type-mcp-task-client',
    module: '内部类',
    name: 'McpTaskClient（task 能力适配器）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/foundation/tool/mcp/task/mcp_task_client.rs:53',
    summary: '把任意 McpClient 包装成双 trait 视图：McpClient（转发）+ McpTaskClientCapabilities（task RPC 走 send_custom_request）。',
    highlight: true,
    detail: 'duplex task 能力适配器：包装一个底层 McpClient，同一实例暴露两个 trait 视图。\n\n'
      + '注意包装本身是无条件的——对任何 McpClient 都可执行 McpTaskClient::new(client)。'
      + '但 task RPC 的实际可用性取决于底层 client 是否覆写 send_custom_request：'
      + 'stdio / sse / streamable_http 覆写（task RPC 可用）；'
      + 'openapi / playwright 走 McpClient 的默认实现，task 方法调用时返回 "send_custom_request is not supported" 错误。\n\n'
      + '1. McpClient：全部方法转发给底层 client 字段（Arc<dyn McpClient>）；\n'
      + '2. McpTaskClientCapabilities：task RPC（create_task / get_task / submit_task_result / fetch_final_result / call_tool_with_meta）——call_tool_with_meta 内联（Java SdkMcpClient.callToolOnce 同款，无 rpc_steps 对应）；其余 4 个委托 McpTaskRpcSteps 的唯一实现（fetch_final_result 先 get_task 再取结果，failed/cancelled → isError、优先内联 final_result）。\n\n'
      + 'SdkMcpClient.task_client 即本类型：门面构造时 McpTaskClient::new(inner)——门面的 task impl 委托它；注册点携带视图后，sse / streamable_http 的生产 task 流走门面自身的 task impl（间接消费本字段）；本类型直接实例化仅在非门面 client 的 fallback 现包路径。\n\n'
      + '发动方式（生产调用点）：\n'
      + '1. AsyncMcpTool 构造（duplex_mcp_tool_adapter.rs）：resolve_duplex_mcp_tool 优先取 McpTool 携带的 task 视图（注册点 create_with_task_view 产出、门面自身的 impl），拿不到时才 McpTaskClient::new(client) 现包（stdio / openapi / playwright / 自定义 provider）；\n'
      + '2. resume 时 getTask 探测（resolve_task_client_capabilities）：同款优先携带、fallback 现包。\n'
      + '即：门面路径（sse / streamable_http）的 task 视图直接来自 SdkMcpClient；只有非门面 client 才用本类型现包。\n\n'
      + '类型细节：Arc<dyn McpTaskClientCapabilities> 变量里的实际对象是 McpTaskClient——本类型同时实现 McpClient 与 McpTaskClientCapabilities，'
      + 'Arc::new(McpTaskClient::new(...)) 赋给 trait object 变量时隐式强转（unsized coercion）擦除具体类型：'
      + '对象是 McpTaskClient，视图是 McpTaskClientCapabilities（只能调 task RPC，看不到 client() 等特有方法），运行时仍分发到 McpTaskClient 的实现。',
    detailLinks: { McpClient: 'type-mcp-client', McpTaskClientCapabilities: 'type-mcp-task-client-capabilities', SdkMcpClient: 'type-sdk-mcp-client', AsyncMcpTool: 'type-async-mcp-tool', McpTool: 'type-mcp-tool', stdio: { id: 'type-mcp-client-impls', def: 'StdioMcpClient' }, streamable_http: { id: 'type-mcp-client-impls', def: 'StreamableHttpMcpClient' }, sse: { id: 'type-mcp-client-impls', def: 'SseClient' }, openapi: { id: 'type-mcp-client-impls', def: 'OpenApiClient' }, playwright: { id: 'type-mcp-client-impls', def: 'PlaywrightClient' } },
    request: [],
    response: [],
    fields: [
      { name: 'client', type: 'Arc<dyn McpClient>', link: 'type-mcp-client', desc: '底层 client（双 trait 视图共享同一实例）' },
    ],
    methods: [
      { name: 'new(client)', params: 'Arc<dyn McpClient>', paramsLinks: { McpClient: 'type-mcp-client' }, returns: 'Self', desc: '包装底层 client' },
      { name: 'client()', params: '无', returns: '&Arc<dyn McpClient>', returnsLinks: { McpClient: 'type-mcp-client' }, desc: '取底层 client 引用' },
    ],
    analysisTitle: '设计分析（为什么两类并存、双 impl 不冗余）',
    analysis: 'SdkMcpClient 与 McpTaskClient 各自实现 McpClient + McpTaskClientCapabilities 两个 trait，不是冗余，而是"镜像 Java 两个类 + Rust 类型系统的必然"：\n\n'
      + '1. 两个 trait 互相独立，双 impl 是 Rust 的 downcast 替代：McpClient 与 McpTaskClientCapabilities 没有继承关系（都是独立 trait object）。Java 里 client instanceof McpTaskClientCapabilities 一句话就能从同一个对象拿到两个接口视图；Rust 没有跨 trait downcast，Arc<dyn McpClient> 与 Arc<dyn McpTaskClientCapabilities> 互不相通。要让"同一个客户端"同时以两个视图递给调用方（AsyncMcpTool::new 就同时接收 McpClient 视图与 task 能力视图），唯一办法就是同一个具体类型把两个 trait 都 impl 了。\n\n'
      + '2. 两类的分工不同，各自镜像一个 Java 类：SdkMcpClient = 策略门面（镜像 Java SdkMcpClient）——McpClient impl 在委托之外包 lock 串行化 + effective_timeout + 连接失败重连（幂等重放、call_tool 非幂等只重连不重放）；McpTaskClientCapabilities impl 委托给内部 task_client，但同样包 lock / 超时 / 重连——删掉这个 impl 让调用方直接拿 task_client()，等于把重连/超时策略整个绕过去，行为就变了。McpTaskClient = 裸 task RPC 适配器（镜像 Java RustTaskMcpClient，JNI 反射桥）——Capabilities impl 是唯一业务实现点（经 send_custom_request 走 McpTaskRpcSteps）；McpClient impl 是纯 1:1 委托、零策略，这是"一对象两视图"在 Rust 里的实现成本，不是冗余。\n\n'
      + '3. 接线分工：provider（sse / streamable_http）注册的是 SdkMcpClient 门面（镜像 Java McpTaskClientRegistrar 的 live wiring）；注册点在类型擦除前通过 create_with_task_view 同时产出两个视图，随 client 存进 McpServerResource → McpTool——duplex 工具升级与 resume 探测优先用这个携带视图（即门面自身的 task impl），拿不到时（stdio / openapi / playwright / 自定义 provider）才 McpTaskClient::new 现包。\n\n'
      + '唯一"看起来像冗余"的是 McpTaskClient 的 McpClient 纯委托 impl——但它是 Rust 没有 instanceof 的替代方案，删掉它 duplex 就无法给 AsyncMcpTool 同时递两个视图；另一个可能的改法是让 McpTaskClientCapabilities 继承 McpClient（supertrait），但那会偏离 Java 两个接口互相独立的形态，现在的拆法正是逐行镜像 Java 的结果。',
    analysisLinks: { McpClient: 'type-mcp-client', McpTaskClientCapabilities: 'type-mcp-task-client-capabilities', SdkMcpClient: 'type-sdk-mcp-client', McpTaskClient: 'type-mcp-task-client', AsyncMcpTool: 'type-async-mcp-tool', McpTaskRpcSteps: 'type-mcp-task-rpc-steps' },
  },

{
    id: 'type-mcp-task-rpc-steps',
    module: '内部类',
    name: 'McpTaskRpcSteps（task RPC 步骤）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/foundation/tool/mcp/task/mcp_task_rpc_steps.rs',
    summary: 'step-wise task RPC 原语：RPC 生命周期 4 步 + elicitation 辅助 6 函数 + 直接结果折叠。',
    highlight: true,
    detail: 'step-wise task RPC 原语（McpTaskJsonRpc 的上层）：每个函数 = 一次 build_* 参数构造 + send_custom_request 发出 + parse / 折叠响应。\n\n'
      + 'RPC 生命周期（4 个 async）：create_task 建任务（direct 结果折叠为终态）、get_task 轮询、submit_task_update 提交输入响应、fetch_final_result 取最终结果（failed/cancelled → isError 结果；优先内联 final_result）。\n\n'
      + 'elicitation 辅助（6 个）：build_elicit_request 生成提问表单（服务端没给可用 params 时回退通用文案 + 空 schema）、first_elicitation / has_outstanding_elicitation / first_elicitation_key 定位首个待答请求、input_responses_for_elicit_result / elicit_response_for_key 按 key 回填答案。\n\n'
      + '与 McpTaskClientCapabilities 的关系（对齐 Java 三层结构）：trait 的 McpTaskClient 实现委托本模块，本模块是 4 个 RPC 体的唯一实现：\n'
      + '1. create_task / get_task：trait 直接委托；\n'
      + '2. 提交输入响应：trait 的 submit_task_result = submit_task_update + 追拉 get_task（两连发，Java SdkMcpClient.submitTaskResult 同款）；\n'
      + '3. fetch_final_result：trait 版先 get_task 取状态再委托本模块（Java SdkMcpClient.fetchFinalResult 同款）——failed/cancelled → isError 特判、优先内联 final_result、最后 fallback tasks/result。\n'
      + 'normalize_response（null → {}，镜像 McpSdkRpcSupport.sendRequest 的 null→空 map）统一在本模块的解析路径上。生产链路：AsyncMcpTool → McpTaskClient（trait）→ 本模块；elicitation 辅助 6 函数被 runner 使用。',
    detailLinks: { McpTaskJsonRpc: 'type-mcp-task-json-rpc', McpClient: 'type-mcp-client', McpTaskState: 'type-mcp-task-state', McpTaskClientCapabilities: 'type-mcp-task-client-capabilities', McpTaskClient: 'type-mcp-task-client', SdkMcpClient: 'type-sdk-mcp-client', McpSdkRpcSupport: { id: 'type-mcp-task-rpc-steps', def: 'McpSdkRpcSupport' }, AsyncMcpTool: 'type-async-mcp-tool' },
    request: [],
    response: [],
    methodsGroups: [
      {
        title: 'RPC 生命周期（4 个 async）',
        rows: [
          { name: 'create_task(client, tool_name, arguments, meta, timeout)', params: '&dyn McpClient, &str, &Value, Option<&Value>, f32', paramsLinks: { McpClient: 'type-mcp-client' }, returns: 'Result<McpTaskState, BaseError>', returnsLinks: { McpTaskState: 'type-mcp-task-state' }, desc: 'task-augmented tools/call 建任务；直接 CallToolResult（服务端跳过任务生命周期）折叠为终态 completed 状态' },
          { name: 'get_task(client, task_id)', params: '&dyn McpClient, &str', paramsLinks: { McpClient: 'type-mcp-client' }, returns: 'Result<McpTaskState, BaseError>', returnsLinks: { McpTaskState: 'type-mcp-task-state' }, desc: 'tasks/get 轮询任务状态' },
          { name: 'submit_task_update(client, task_id, input_responses)', params: '&dyn McpClient, &str, &Value', paramsLinks: { McpClient: 'type-mcp-client' }, returns: 'Result<(), BaseError>', desc: 'tasks/update 提交 inputResponses（服务端返回空确认，只暴露传输错误）' },
          { name: 'fetch_final_result(client, task)', params: '&dyn McpClient, &McpTaskState', paramsLinks: { McpClient: 'type-mcp-client', McpTaskState: 'type-mcp-task-state' }, returns: 'Result<Value, BaseError>', desc: '取最终 CallToolResult：failed/cancelled → 状态消息作 isError 结果；否则优先内联 final_result（对象紧凑化、标量转 text content），无则 tasks/result' },
        ],
      },
      {
        title: 'elicitation 辅助（6 个）',
        rows: [
          { name: 'build_elicit_request(task)', params: '&McpTaskState', paramsLinks: { McpTaskState: 'type-mcp-task-state' }, returns: 'ElicitFormRequest', returnsLinks: { ElicitFormRequest: { id: 'type-mcp-elicit-support', def: 'ElicitFormRequest' } }, desc: '从任务首个待答 elicitation 生成提问表单（message + requestedSchema）；服务端没给可用 params 时回退通用文案 + 空 schema' },
          { name: 'first_elicitation(task)', params: '&McpTaskState', paramsLinks: { McpTaskState: 'type-mcp-task-state' }, returns: 'Option<InputRequestEntry>', returnsLinks: { InputRequestEntry: { id: 'type-mcp-task-json-rpc', def: 'InputRequestEntry' } }, desc: '任务首个待答 elicitation 条目，无则 None' },
          { name: 'has_outstanding_elicitation(task)', params: '&McpTaskState', paramsLinks: { McpTaskState: 'type-mcp-task-state' }, returns: 'bool', desc: '任务是否在等 elicitation 响应' },
          { name: 'first_elicitation_key(task)', params: '&McpTaskState', paramsLinks: { McpTaskState: 'type-mcp-task-state' }, returns: 'Option<String>', desc: '首个待答 elicitation 的 key（回填对齐用）' },
          { name: 'input_responses_for_elicit_result(task, result)', params: '&McpTaskState, &ElicitResult', paramsLinks: { McpTaskState: 'type-mcp-task-state', ElicitResult: { id: 'type-mcp-elicit-support', def: 'ElicitResult' } }, returns: 'Value', desc: '任务首个 elicitation 的完整 inputResponses payload；无待答时防御返回 {}' },
          { name: 'elicit_response_for_key(elicitation, result)', params: '&InputRequestEntry, &ElicitResult', paramsLinks: { InputRequestEntry: { id: 'type-mcp-task-json-rpc', def: 'InputRequestEntry' }, ElicitResult: { id: 'type-mcp-elicit-support', def: 'ElicitResult' } }, returns: 'Value', desc: '单 key 的 inputResponses：{<key>: {action, content?}}' },
        ],
      },
      {
        title: '其他（5 个）',
        rows: [
          { name: 'normalize_response(response)', params: 'Value', returns: 'Value', desc: 'null 响应归一 {}（镜像 Java McpSdkRpcSupport.sendRequest 的 null→空 map）；本模块解析路径统一过它（pub(crate)）' },
          { name: 'direct_as_completed_state(direct_response)', params: 'Value', returns: 'McpTaskState', returnsLinks: { McpTaskState: 'type-mcp-task-state' }, desc: '直接 CallToolResult 折叠为 completed 状态（合成 direct- 前缀 task_id，结果内联 final_result）' },
          { name: 'deterministic_hash(s)', params: '&str', returns: 'u64', desc: '稳定哈希（DefaultHasher 固定种子，同输入同输出）——direct_as_completed_state 合成 direct- 前缀 task id 用（私有）' },
          { name: 'is_java_blank(s)', params: '&str', returns: 'bool', desc: 'Java String.isBlank() 语义：空串或全空白（私有）' },
          { name: 'scalar_text_content(value)', params: '&Value', returns: 'String', desc: 'Java String.valueOf 语义：JSON 字符串去引号原样、其他 to_string——标量 final_result 转 text content 用（私有）' },
        ],
      },
    ],
    examples: [
      { text: '6 个函数的生产调用点全在 mcp_async_task_runner.rs handle_input_required（任务 input_required 时的处理链）：\n① has_outstanding_elicitation 判定有无待答请求（无 → fail）→ ② build_elicit_request 生成提问表单 → ③ first_elicitation_key 取回填对齐用的 key，\n表单与 key 登记进 McpPendingInputRegistry 并发布 input_required 进度事件 → 等 input_resp 到达 → ④ input_responses_for_elicit_result 把 LLM 答复转成回填 payload → 提交 tasks/update。', links: { McpPendingInputRegistry: 'type-mcp-pending-input-registry' }, code: '// mcp_async_task_runner.rs handle_input_required（:183-339 简化）\nif !rpc_steps::has_outstanding_elicitation(&task) {\n    // 无待答 elicitation 条目：无法路由异步响应 → fail\n}\nlet elicit_request = rpc_steps::build_elicit_request(&task);      // 提问表单\nlet elicitation_key = rpc_steps::first_elicitation_key(&task);    // 回填对齐用 key\nMcpPendingInputRegistry::instance().register(PendingMcpInput::new(\n    correlation_id, task.task_id.clone(), session_id, tool_name,\n    elicitation_key.unwrap_or_default(), elicit_request.clone(), Some(response_tx),\n));\npublish_input_required_notification(ctx, &task.task_id, &correlation_id, &tool_name, &elicit_request).await;\n\n// …await_input_content 等到用户答复 content…\nlet result = elicit_accept(content);\nlet input_responses = rpc_steps::input_responses_for_elicit_result(&task, &result);\nmcp_client.submit_task_result(&task.task_id, &input_responses).await?;   // tasks/update' },
      { text: 'first_elicitation 与 elicit_response_for_key 没有独立调用方——它们是被其余函数内部复用的底层：\nhas_outstanding_elicitation / first_elicitation_key / input_responses_for_elicit_result 都以 first_elicitation(task) 开头；\ninput_responses_for_elicit_result 命中条目后把 result 交给 elicit_response_for_key 生成单 key payload。', code: '// rpc_steps 内部实现（mcp_task_rpc_steps.rs:197-234 简化）\npub fn has_outstanding_elicitation(task: &McpTaskState) -> bool {\n    first_elicitation(task).is_some()\n}\npub fn first_elicitation_key(task: &McpTaskState) -> Option<String> {\n    first_elicitation(task).map(|e| e.key)\n}\npub fn input_responses_for_elicit_result(task: &McpTaskState, result: &ElicitResult) -> Value {\n    match first_elicitation(task) {\n        None => json!({}),                          // 防御：无待答 → 空对象\n        Some(entry) => elicit_response_for_key(&entry, result),   // {<key>: {action, content?}}\n    }\n}' },
    ],
    defs: [
      {
        name: 'McpSdkRpcSupport',
        path: 'openjiuwen_extension/.../core/foundation/tool/mcp/task/McpSdkRpcSupport.java:24',
        desc: 'Java 侧反射支持（Jiuwen-BBP 自有类，非三方 SDK）：经已初始化的 McpSyncClient 发自定义 JSON-RPC——sendRequest 返回 Map（null → 空 map）、sendToolResultRequest 返回 CallToolResult；实现靠反射钻进 SDK 的 delegate/initializer/mcpSession 调 sendRequest。rust 侧不需要它：send_custom_request 是真 trait 方法，直发即可。',
        code: 'static Map<String, Object> sendRequest(McpSyncClient, String method, Object params)\nstatic McpSchema.CallToolResult sendToolResultRequest(McpSyncClient, String method, Object params)',
      },
    ],
    java: {
      name: 'McpTaskRpcSteps（final class，静态方法）',
      location: 'AsyncMcpTool / runner 的 RPC 步骤集',
      def: 'openjiuwen_extension/.../core/foundation/tool/mcp/task/McpTaskRpcSteps.java:20',
      note: '方法一一对应；Java 经 McpSyncClient + 反射（McpSdkRpcSupport），rust 经 send_custom_request 直发，传输层解耦。',
    },
  },


{
    id: 'type-mcp-task-json-rpc',
    module: '内部类',
    name: 'McpTaskJsonRpc（MCP task JSON-RPC）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/foundation/tool/mcp/task/mcp_task_json_rpc.rs',
    summary: 'MCP task JSON-RPC 编解码：tasks RPC 的请求/响应（容错早期草案服务端的 pollInterval / ttl 旧字段名）。',
    highlight: true,
    detail: 'MCP task JSON-RPC 编解码（task RPC 的协议层）：tasks/get、tasks/update 等 RPC 的请求构造与响应解析；并容错解析早期草案服务端的旧字段名——规范把时间字段定名为 pollIntervalMs / ttlMs（Ms = 毫秒后缀），早期服务端返回不带 Ms 的 pollInterval / ttl，本模块两套都认（McpTaskState 页提到的容错层）。\n\n'
      + '线缆方法名（MCP Tasks 扩展规范 io.modelcontextprotocol/tasks 定义的 JSON-RPC method 字符串，经 McpClient 的 send_custom_request 发出）：\n'
      + '· tools/call——标准工具调用；加 task:{ttl} 与 _meta 能力声明即 task 形式调用，返回任务状态（供轮询）或直接 CallToolResult；\n'
      + '· tasks/get——查询任务当前状态（working / input_required / completed / ...）；\n'
      + '· tasks/update——任务挂起（input_required）时提交用户对 inputRequests 的响应；\n'
      + '· tasks/result——任务完成后取最终 CallToolResult。\n\n'
      + 'elicitation（征询输入）说明：MCP Tasks 术语——任务 input_required 时，服务端在 inputRequests 里挂出待处理的输入请求，每个条目带 method 声明回应协议；elicitation/create 即"向用户/LLM 发起结构化提问"，params 携带 message（提问文案）与 requestedSchema（表单 schema）。客户端收集答案后按同 key 回填 tasks/update 的 inputResponses，server 靠 key 对齐是哪条请求的答案（完整流程见"示例"）。\n\n'
      + '12 个公开项分四组：\n'
      + '1. 请求构造（4 个 build_*）：tools/call（task 增强）/ tasks/get / tasks/result / tasks/update 的参数拼装；\n'
      + '2. 响应判定与解析（4 个）：is_direct_tool_result 判定直接 CallToolResult、parse_task_state 解析任务状态、extract_task_map 提取 task map、to_call_tool_result 折叠 tasks/result；\n'
      + '3. elicitation 输入（2 个）：first_elicitation_request 取首个 elicitation/create 请求、elicit_result_to_input_response 把 LLM 结果转 inputResponse；\n'
      + '4. 常量与结构（2 个）：CLIENT_CAPABILITIES_META_KEY 能力声明键、InputRequestEntry 输入请求条目。\n\n'
      + '关键语义：_meta 合并用户覆盖（user intent wins）；字段名容错 pollIntervalMs→pollInterval、ttlMs→ttl（firstPresent：JSON null 算缺失）；result 优先、仅 result 为 null 才取 error。\n\n'
      + 'input_resp 信封的校验与示例工具见 McpInputRespJsonUtil。',
    detailLinks: { McpTaskState: 'type-mcp-task-state', McpClient: 'type-mcp-client', CallToolResult: { id: 'type-mcp-task-json-rpc', def: 'CallToolResult' }, McpInputRespJsonUtil: 'type-mcp-input-resp-json-util' },
    fresh: true,
    request: [],
    response: [],
    methodsTitle: '相关函数',
    methods: [
      { name: 'build_task_tool_call_params(tool_name, arguments, ttl_ms, meta)', params: '&str, &Value, u64, Option<&Value>', returns: 'Value', desc: '构造 task-augmented tools/call 参数 {name, arguments, task:{ttl}, _meta}；_meta 恒带 tasks 能力声明，用户键覆盖（user intent wins）；arguments 为 null 时归一为空对象' },
      { name: 'build_get_task_params(task_id)', params: '&str', returns: 'Value', desc: '构造 tasks/get 参数 {taskId}' },
      { name: 'build_task_result_params(task_id)', params: '&str', returns: 'Value', desc: '构造 tasks/result 参数 {taskId}' },
      { name: 'build_task_update_params(task_id, input_responses)', params: '&str, &Value', returns: 'Value', desc: '构造 tasks/update 参数 {taskId, inputResponses}；input_responses 为 null 时归一为空对象' },
      { name: 'is_direct_tool_result(response)', params: '&Value', returns: 'bool', desc: '判定响应是否为直接 CallToolResult（带 content 或 isError=true）；task 包裹或顶层 taskId+status 视为任务状态而非直接结果', descLinks: { CallToolResult: { id: 'type-mcp-task-json-rpc', def: 'CallToolResult' } } },
      { name: 'parse_task_state(response)', params: '&Value', returns: 'Result<McpTaskState, String>', returnsLinks: { McpTaskState: 'type-mcp-task-state' }, desc: '解析任务状态：taskId 必填（缺失报错）；status 经 McpTaskStatus::from_value；pollIntervalMs 回退 pollInterval、ttlMs 回退 ttl；inputRequests 非对象归一 {}；pending_user_choice 大小写不敏感', descLinks: { McpTaskStatus: { id: 'type-mcp-task-state', def: 'McpTaskStatus' } } },
      { name: 'extract_task_map(response)', params: '&Value', returns: 'Value', desc: '提取 task map：响应带 task 对象包裹则解出；否则整响应即 task map（spec 在 tasks/get / CreateTaskResult 顶层内联 task 字段）' },
      { name: 'to_call_tool_result(response)', params: '&Value', returns: 'Value', desc: 'tasks/result 响应转 CallToolResult 形 JSON；空对象/null → {isError:true, content:[Empty tool result]}', descLinks: { CallToolResult: { id: 'type-mcp-task-json-rpc', def: 'CallToolResult' } } },
      { name: 'first_elicitation_request(input_requests)', params: '&Value', returns: 'Option<InputRequestEntry>', returnsLinks: { InputRequestEntry: { id: 'type-mcp-task-json-rpc', def: 'InputRequestEntry' } }, desc: '从 inputRequests（input_required 状态挂出的输入请求 map）取第一个 method=elicitation/create 的条目，返回 key（回填答案时对齐用）+ params（message / requestedSchema）；跳过其他 method 的条目；params 缺失/非对象归一 {}' },
      { name: 'elicit_result_to_input_response(result)', params: '&ElicitResult', paramsLinks: { ElicitResult: { id: 'type-mcp-elicit-support', def: 'ElicitResult' } }, returns: 'Value', desc: 'ElicitResult 转单个 elicitation 的 inputResponse {action, content?}；content 为 null/空数组时不写入；结果配合 first_elicitation_request 返回的 key 回填 inputResponses' },
    ],
    privateMethodsTitle: '私有辅助（不对外，共 5 个）',
    privateMethods: [
      { name: 'build_merged_meta(user_meta)', params: 'Option<&Value>', returns: 'Value', desc: '能力声明与用户 _meta 合并：恒插 CLIENT_CAPABILITIES_META_KEY（tasks 扩展声明），用户键覆盖（user intent wins）', descLinks: { CLIENT_CAPABILITIES_META_KEY: { id: 'type-mcp-task-json-rpc', def: 'CLIENT_CAPABILITIES_META_KEY' } } },
      { name: 'value_to_string(v)', params: '&Value', returns: 'Option<String>', desc: '宽容字符串化：String 原样返回、Null → None、其他类型 to_string' },
      { name: 'long_value(v)', params: '&Value', returns: 'Option<u64>', desc: 'u64 容错解析：u64 直取；i64 ≥0 转 u64；f64 as u64（负值饱和 0）；字符串 parse' },
      { name: 'first_present(obj, keys)', params: '&Map<String, Value>, &[&str]', returns: 'Option<&Value>', desc: '多键取首个非 null 值（JSON null 算缺失继续找下一个）' },
      { name: 'boolean_or_none(v)', params: 'Option<&Value>', returns: 'Option<bool>', desc: '大小写不敏感布尔：Bool 直取；字符串/其他按 eq_ignore_ascii_case("true") 判定' },
    ],
    examples: [
      { text: '分工：LLM 负责"看懂用户话 + 按 schema 示例生成 JSON"；rail 是纯代码护栏（无 LLM），只做结构校验（缺必填键就拦截，把理由回给对话让 LLM 重试）。', links: { rail: 'type-mcp-input-resp-rail' } },
      { text: '① 服务端在 input_required 任务状态里返回的 inputRequests——客户端经 tasks/get 轮询拿到，\nparse_task_state 原样解析进 McpTaskState.input_requests（null/非对象才归一 {}），内容全部是服务端原文，客户端不编造；\n任务字段在线缆上可顶层内联或被 task 对象包裹（extract_task_map 两种都认）。\n本例键名（req-1/req-2）与文案（"请选择目的地"）为演示，结构按规范：两个请求，一个 elicitation、一个其他协议', links: { parse_task_state: { id: 'type-mcp-task-json-rpc', method: 'parse_task_state' }, McpTaskState: 'type-mcp-task-state', extract_task_map: { id: 'type-mcp-task-json-rpc', method: 'extract_task_map' } }, code: '{\n  "taskId": "task-9",\n  "status": "input_required",\n  "inputRequests": {\n    "req-1": {\n      "method": "elicitation/create",\n      "params": {\n        "message": "请选择目的地",\n        "requestedSchema": { "type": "object", "properties": { "city": { "type": "string" } }, "required": ["city"] }\n      }\n    },\n    "req-2": { "method": "url/verify", "params": { "url": "https://..." } }   // 非 elicitation，被跳过\n  }\n}' },
      { text: '② first_elicitation_request 返回第一个 elicitation/create 条目（key + params）', links: { first_elicitation_request: { id: 'type-mcp-task-json-rpc', method: 'first_elicitation_request' } }, code: 'let entry = first_elicitation_request(&state.input_requests);\n// Some(InputRequestEntry { key: "req-1", params: {message, requestedSchema} })' },
      { text: '③ build_elicit_request(task) 把任务首个待答请求包装成提问表单（入参是 McpTaskState 任务快照，不是 entry）。\n内部过程：先调 first_elicitation_request(&task.input_requests) 取首个 elicitation 条目（InputRequestEntry {key, params}）；\n再从 entry.params 提取 message（空/缺失回退"MCP task {taskId} requires input"）与 requestedSchema（非对象回退 {}），\n经 form_request 包装成 ElicitFormRequest；无待答请求（None）时直接用通用文案 + 空 schema 构造。\nform 两个用途：发布 input_required 进度事件给宿主 UI 渲染提问（stage/message/requestedSchema）；\n登记进 McpPendingInputRegistry 留 schema 供 rail 校验答案', links: { build_elicit_request: { id: 'type-mcp-task-rpc-steps', method: 'build_elicit_request' }, first_elicitation_request: { id: 'type-mcp-task-json-rpc', method: 'first_elicitation_request' }, InputRequestEntry: { id: 'type-mcp-task-json-rpc', def: 'InputRequestEntry' }, ElicitFormRequest: { id: 'type-mcp-elicit-support', def: 'ElicitFormRequest' }, McpTaskState: 'type-mcp-task-state', McpPendingInputRegistry: 'type-mcp-pending-input-registry', rail: 'type-mcp-input-resp-rail', form_request: { id: 'type-mcp-elicit-support', method: 'form_request' } }, code: '// mcp_task_rpc_steps.rs:142——入参 task: McpTaskState，内部两步：提取 → 包装\npub fn build_elicit_request(task: &McpTaskState) -> ElicitFormRequest {\n    match first_elicitation_request(&task.input_requests) {\n        // ① 先取首个 elicitation 条目（InputRequestEntry { key, params }）\n        None => {\n            // ② 无待答请求 → 通用文案 + 空 schema\n            form_request(&format!("MCP task {} requires input", task.task_id), json!({}))\n        }\n        Some(entry) => {\n            // ③ 从 entry.params 提取；message 空/缺失回退通用文案，requestedSchema 非对象回退 {}\n            let message = entry.params.get("message").and_then(|v| v.as_str())\n                .filter(|m| !m.trim().is_empty())\n                .map(String::from)\n                .unwrap_or_else(|| format!("MCP task {} requires input", task.task_id));\n            let requested_schema = entry.params.get("requestedSchema")\n                .filter(|v| v.is_object()).cloned().unwrap_or_else(|| json!({}));\n            // ④ form_request 包装成 ElicitFormRequest（message + requestedSchema）\n            form_request(&message, requested_schema)\n        }\n    }\n}' },
      { text: '④ 用户答复"我选择陆家嘴中心店" → 答案的产生（rail 上游，有 LLM）：\n代理会话的 LLM 调用虚拟工具 submit_mcp_input_resp，按 resume hint 注入的 schema 示例（build_example_content_json）生成工具参数；\n宿主 UI 表单路径直接产出，同样不经过 rail 内的模型', links: { rail: 'type-mcp-input-resp-rail', build_example_content_json: { id: 'type-mcp-input-resp-json-util', method: 'build_example_content_json' } }, code: 'tool_args = { "content": { "city": "陆家嘴中心店" } }' },
      { text: '⑤ rail 校验（McpInputRespRail::before_tool_call，纯代码无 LLM）：\nparse_content_object 把 content 结构规整为 Map（容忍 JSON 字符串/null/非对象）；\nmissing_required_keys 对照 requestedSchema.required 检查键存在性，缺键拒绝并回\n"content 缺少 requestedSchema 必填字段: city"——LLM 看到后重试；通过后组装完成 pending registry', links: { McpInputRespRail: 'type-mcp-input-resp-rail', parse_content_object: { id: 'type-mcp-input-resp-json-util', method: 'parse_content_object' }, missing_required_keys: { id: 'type-mcp-input-resp-json-util', method: 'missing_required_keys' } }, code: '// 校验通过后组装的 input_resp：\n{ "mcp_task_id": "task-9", "correlation_id": "…", "content": { "city": "陆家嘴中心店" } }' },
      { text: '⑥ 回填：runner 拿到 content → elicit_accept → elicit_result_to_input_response', links: { elicit_accept: { id: 'type-mcp-elicit-support', method: 'accept' }, elicit_result_to_input_response: { id: 'type-mcp-task-json-rpc', method: 'elicit_result_to_input_response' } }, code: 'let result = elicit_accept(content);                  // {action: Accept, content: {city: "陆家嘴中心店"}}\nlet resp = elicit_result_to_input_response(&result);  // { "action": "accept", "content": { "city": "陆家嘴中心店" } }' },
      { text: '⑦ 按同 key 回填——server 靠 key 对齐是哪条请求的答案', code: '// tasks/update 参数：\n{ "taskId": "task-9", "inputResponses": { "req-1": { "action": "accept", "content": { "city": "陆家嘴中心店" } } } }' },
    ],
    defs: [
      {
        name: 'CLIENT_CAPABILITIES_META_KEY',
        path: 'foundation/tool/mcp/task/mcp_task_json_rpc.rs:20',
        desc: '放在 _meta 下的 tasks 扩展能力声明键——build_task_tool_call_params 恒写入，服务端据此识别 task-augmented 请求。',
        code: "pub const CLIENT_CAPABILITIES_META_KEY: &str =\n    \"io.modelcontextprotocol/clientCapabilities\";",
      },
      {
        name: 'InputRequestEntry',
        path: 'foundation/tool/mcp/task/mcp_task_json_rpc.rs:250',
        desc: '单个待处理输入请求：key（提交 inputResponses 时对齐用）+ params（携带 message / requestedSchema）。',
        code: 'pub struct InputRequestEntry {\n    pub key: String,    // inputRequests 里的键\n    pub params: Value,  // 反序列化的 params（message / requestedSchema）\n}',
      },
      {
        name: 'CallToolResult（线缆形）',
        path: 'foundation/tool/mcp/task/mcp_task_json_rpc.rs（rust 侧为裸 JSON，无结构体）',
        desc: 'MCP 工具调用结果的线缆形状——直接 tools/call 的响应与 tasks/result 的返回值；rust 侧用 serde_json::Value 透传，is_direct_tool_result / to_call_tool_result 按此形状判定与折叠。',
        code: '// 正常：\n{ "content": [ { "type": "text", "text": "..." } ] }\n// 错误（折叠空 tasks/result 时也产出此形）：\n{ "isError": true, "content": [ { "type": "text", "text": "Empty tool result" } ] }',
      },
    ],
  },



{
    id: 'type-mcp-input-resp-json-util',
    module: '内部类',
    name: 'McpInputRespJsonUtil（input_resp JSON 工具）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/duplexagent/async_tasks/input/mcp_input_resp_json_util.rs',
    summary: 'input_resp 解析工具集：校验/提取/示例 JSON/必填键检查（Path A/B 路由与 Path C 虚拟工具共用）。',
    highlight: true,
    detail: 'input_resp 解析工具集（镜像 Java McpInputRespJsonUtil，静态方法 → 自由函数）：rail 拦截 submit_mcp_input_resp 与 resume 提示注入共用。\n\n'
      + '核心流程（try_complete_pending）：校验 input_resp 的 correlation_id / mcp_task_id → 查 registry 挂起条目 →（可选）resume 目标探活 → 完成条目并返回三态结果。\n'
      + 'resume hint 支持（build_example_content_json）：按 schema properties 生成占位示例 JSON（string→"<string>"、integer/number→0、boolean→false、array→[]、object→{}、其他→"<value>"），注入 system 消息教 LLM 怎么填。\n'
      + 'content 校验（parse_content_object + missing_required_keys）：content 参数规整为 JSON 对象（对象直取 / JSON 字符串解析），再对照 schema.required 查缺失键。\n\n'
      + '模型侧视角（hint 追加到 messages 末尾的消息数组图示与守卫说明）见 resume hint 注入后的模型视角问题点。',
    detailLinks: { McpPendingInputRegistry: 'type-mcp-pending-input-registry', McpInputRespRail: 'type-mcp-input-resp-rail', McpTaskClientCapabilities: 'type-mcp-task-client-capabilities', 'resume hint 注入后的模型视角': 'qa-resume-hint-model-view' },
    request: [],
    response: [],
    methodsTitle: '相关函数',
    methods: [
      { name: 'try_complete_pending(input_resp, session_id, task_client)', params: '&Value, &str, Option<&dyn McpTaskClientCapabilities>', paramsLinks: { McpTaskClientCapabilities: 'type-mcp-task-client-capabilities' }, returns: 'McpInputRespCompletion', returnsLinks: { McpInputRespCompletion: { id: 'type-mcp-input-resp-json-util', def: 'McpInputRespCompletion' } }, desc: '校验 input_resp 并完成 registry 挂起条目：无匹配 → no_match；resume 目标探活失败 → rejected；成功 → success(content)' },
      { name: 'validate_and_extract_content(input_resp, expected_correlation_id, expected_mcp_task_id)', params: '&Value, Option<&str>, Option<&str>', returns: 'Option<Value>', desc: '校验 correlation_id / mcp_task_id 与期望值匹配（None 期望跳过），匹配则取 content' },
      { name: 'extract_content(input_resp)', params: '&Value', returns: 'Value', desc: '取 input_resp 的 content 字段（parse_content_object 规整）；缺失/非对象 → {}' },
      { name: 'build_example_content_json(requested_schema)', params: '&Value', returns: 'String', desc: '按 schema properties 生成占位示例 JSON 字符串（string→"<string>"、integer/number→0、boolean→false、array→[]、object→{}、其他→"<value>"）；空/缺 schema → {}' },
      { name: 'string_field(map, key)', params: '&Value, &str', returns: 'Option<String>', desc: '字段作字符串；缺失/JSON null → None' },
      { name: 'resume_text_from_user_message(user_text)', params: '&str', returns: 'Option<String>', desc: '取真实用户答复文本；跳过 MCP 进度合成消息（MCP 异步任务进度通知 前缀）；空 → None' },
      { name: 'parse_content_object(content_arg)', params: '&Value', returns: 'Option<Map<String, Value>>', desc: 'content 参数转 JSON 对象：对象直取 / JSON 字符串解析 / 其他 → None' },
      { name: 'missing_required_keys(requested_schema, content)', params: '&Value, &Map<String, Value>', returns: 'Vec<String>', desc: 'schema.required 里 content 缺失的键列表（schema 非对象或无 required → 空）' },
    ],
    examples: [
      { text: 'input_resp 是"答复信封"——不是用户答复本身，而是对齐挂起请求的三键 JSON：\ncorrelation_id（挂起条目登记的关联 id）、mcp_task_id（MCP 任务 id）、\ncontent（用户答复的结构化 JSON，按 requestedSchema）。\nrust 侧唯一生产点是 McpInputRespRail::before_tool_call：拦截 submit_mcp_input_resp 虚拟工具 →\nparse_content_object / missing_required_keys 校验 tool_args.content → 组装信封 → try_complete_pending 完成 registry。', links: { McpInputRespRail: 'type-mcp-input-resp-rail', parse_content_object: { id: 'type-mcp-input-resp-json-util', method: 'parse_content_object' }, missing_required_keys: { id: 'type-mcp-input-resp-json-util', method: 'missing_required_keys' } }, code: '// input_resp 信封（rail 组装后交给 try_complete_pending）\n{\n  "correlation_id": "8f2c…",                // 挂起条目登记的关联 id（对齐用）\n  "mcp_task_id": "task-9",                  // MCP 任务 id\n  "content": { "city": "陆家嘴中心店" }      // 用户答复（按 requestedSchema 的结构化 JSON）\n}' },
      { text: '这是 try_complete_pending 的唯一生产调用点：McpInputRespRail::before_tool_call（mcp_input_resp_rail.rs:272）。\ninput_resp 信封由 pending 组装——pending 是 registry.list_open_by_session_id 返回的 Arc<PendingMcpInput>（挂起输入条目）：\n· mcp_task_id / correlation_id 两个键取自 pending.mcp_task_id() / pending.correlation_id()（runner 登记挂起时写入）；\n· content 是 LLM 填的虚拟工具参数（校验用 schema 来自 pending.elicit() 的 requestedSchema）；\n· 第三个参数 client 是 Option<&dyn McpTaskClientCapabilities>，resume 目标探活用。\n三态分支：Rejected → 拒绝并 skip 虚拟工具（理由回给 LLM 重试）；NoMatch → 罕见竞态静默放行；Success → 组装虚拟工具输出（after_tool_call 后续 settle）。', links: { McpInputRespRail: 'type-mcp-input-resp-rail', PendingMcpInput: { id: 'type-mcp-pending-input-registry', def: 'PendingMcpInput' }, McpPendingInputRegistry: 'type-mcp-pending-input-registry', try_complete_pending: { id: 'type-mcp-input-resp-json-util', method: 'try_complete_pending' }, McpTaskClientCapabilities: 'type-mcp-task-client-capabilities' }, code: '// try_complete_pending 唯一生产调用点：rail 拦截虚拟工具后组装信封（mcp_input_resp_rail.rs:237-285 简化）\nlet opens = registry.list_open_by_session_id(session_id);   // Vec<Arc<PendingMcpInput>>\nlet pending = &opens[0];                                    // Arc<PendingMcpInput>，runner 登记时写入\n// …parse_content_object + missing_required_keys 校验 content（schema 来自 pending.elicit()）…\nlet mut input_resp = Map::new();\ninput_resp.insert("mcp_task_id", Value::String(pending.mcp_task_id().to_string()));\ninput_resp.insert("correlation_id", Value::String(pending.correlation_id().to_string()));\ninput_resp.insert("content", Value::Object(content));\n\nmatch mcp_input_resp_json_util::try_complete_pending(\n    &Value::Object(input_resp),\n    session_id,\n    client.as_deref(),   // Option<&dyn McpTaskClientCapabilities>：resume 目标探活\n)\n.await\n{\n    McpInputRespCompletion::Rejected(reason) => /* 拒绝并 skip 虚拟工具，理由回给 LLM 重试 */,\n    McpInputRespCompletion::NoMatch => /* 罕见竞态（挂起消失/不匹配）：静默放行 */,\n    McpInputRespCompletion::Success(_) => /* 组装虚拟工具输出，after_tool_call 后续 settle */,\n}' },
      { text: '这是 build_example_content_json 的唯一生产调用点：McpInputRespRail::before_model_call（mcp_input_resp_rail.rs:171）——resume hint 注入链：\n取挂起条目的 schema → build_example_content_json 生成示例 JSON → 连同 task id / correlation id / message / schema 原文装进 McpPendingInputSnapshot，\n经 prompt_builder 生成 system hint 追加到本次模型调用的 messages 末尾（不删除/修改原有 system 与历史，也不 commit 进对话历史，只对下一次调用可见）。\n**模型看到的是：[S 原始 system prompt,  U, A, T, U, A, …(历史),  S resume hint(新加的)]\n↑ 头部，不变                                    ↑ 尾部，本次追加**\n守卫：每个 resume 链只在首轮迭代（llm_iteration==1）注入一次（MCP_RESUME_HINT_INJECTED flag 防同迭代重入重复注入），\n且该 session 恰好只有 1 条挂起输入时才注入（0 条无意义、多条歧义）。\n示例输出：schema {"properties":{"city":{"type":"string"}}} → {"city":"<string>"}', links: { McpInputRespRail: 'type-mcp-input-resp-rail', '模型看到的是': 'qa-resume-hint-model-view', build_example_content_json: { id: 'type-mcp-input-resp-json-util', method: 'build_example_content_json' } }, code: '// rail 注入 resume hint 时生成示例（mcp_input_resp_rail.rs:147-188 简化）\n// 守卫 1+2：flag 已注入 / llm_iteration != 1 → 直接 return\n// 守卫 3：registry.list_open_by_session_id(session_id).len() == 1 才注入\nlet schema = requested_schema(pending.elicit());\nlet snapshot = McpPendingInputSnapshot::new(\n    pending.mcp_task_id(),\n    pending.correlation_id(),\n    mcp_input_resp_json_util::build_example_content_json(&schema),  // ← 调用点\n    pending.elicit().message.as_str(),\n    serde_json::to_string(&schema).unwrap_or_else(|_| "{}".to_string()),\n);\nlet hint = prompt_builder::build_delegate_resume_hint(&prompt_config, &snapshot);\ninputs.messages.push(json!({ "role": "system", "content": hint }));  // 追加，不删原有 system\n\n// 示例输出（占位规则见方法表）：\n// {"properties":{"city":{"type":"string"}}}                       → {"city":"<string>"}\n// {"properties":{"age":{"type":"integer"},"vip":{"type":"boolean"}}} → {"age":0,"vip":false}' },
    ],
    defs: [
      {
        name: 'McpInputRespCompletion',
        path: 'duplexagent/async_tasks/input/mcp_input_resp_completion.rs:7',
        desc: 'try_complete_pending 的三态结果：NoMatch（无挂起/不匹配）、Rejected（带拒绝原因）、Success（带 content）。构造：no_match() / rejected(reason) / success(content)；判读：succeeded() / is_rejected() / reject_reason() / content()。',
        code: 'pub enum McpInputRespCompletion {\n    NoMatch,\n    Rejected(String),\n    Success(Value),\n}',
      },
    ],
    java: {
      name: 'McpInputRespJsonUtil（final class，静态方法）',
      location: 'rail / resume 提示的 input_resp 工具',
      def: 'openjiuwen_extension/.../core/duplexagent/async/input/McpInputRespJsonUtil.java:22',
      note: '函数一一对应；Java 用 ObjectMapper 与 LinkedHashMap（插入序），rust 用 serde_json（Map 为 BTreeMap，键序不保——值比较不受影响）。',
    },
  },


{
    id: 'type-mcp-elicit-support',
    module: '内部类',
    name: 'McpElicitSupport（elicitation 类型与构造）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/foundation/tool/mcp/task/mcp_elicit_support.rs',
    summary: 'elicitation 轻量类型集：ElicitFormRequest（提问表单）/ ElicitResult（答复结果）+ 3 个构造函数。',
    highlight: true,
    detail: 'elicitation 轻量类型集（镜像 Java McpElicitSupport，不绑定 MCP SDK 的 McpSchema 类型）：\n'
      + '1. ElicitFormRequest——提问表单（message + requestedSchema），build_elicit_request 的返回类型，发布给宿主 UI 渲染提问；\n'
      + '2. ElicitResult——用户/LLM 答复结果（action + 可选 content），elicit_result_to_input_response 的入参，转成 inputResponse 回填；\n'
      + '3. ElicitAction——答复动作枚举：accept / decline。\n\n'
      + '3 个构造函数：form_request（建表单）、requested_schema（取表单 schema）、accept（包装"接受"答复）。\n\n'
      + '为什么不绑定 SDK 类型：\n'
      + '1. McpSchema 是 Java SDK（io.modelcontextprotocol）的类，rust 侧对应物在 rmcp——rmcp 1.8 只有 ElicitationSchema 强类型 builder / ElicitationTaskCapability / ElicitationResponseNotificationParam，没有 ElicitResult / ElicitFormRequest 对等类型；\n'
      + '2. 传输层解耦：task RPC 全走 send_custom_request 直发（rmcp 只当管道），不引入 SDK 类型就不会把 rmcp 锁进公共 API——任何覆写 send_custom_request 的 client 都可用 task 能力；\n'
      + '3. 只需透传：requestedSchema 原样透传 + 拼 {action, content} 回填，serde_json::Value 直传零转换，强类型 builder 用不上还可能在序列化往返中丢字段。',
    detailLinks: { McpTaskJsonRpc: 'type-mcp-task-json-rpc', McpTaskRpcSteps: 'type-mcp-task-rpc-steps' },
    request: [],
    response: [],
    methodsTitle: '相关函数',
    methods: [
      { name: 'form_request(message, requested_schema)', params: '&str, Value', returns: 'ElicitFormRequest', returnsLinks: { ElicitFormRequest: { id: 'type-mcp-elicit-support', def: 'ElicitFormRequest' } }, desc: '构造提问表单（message + requestedSchema）' },
      { name: 'requested_schema(request)', params: '&ElicitFormRequest', paramsLinks: { ElicitFormRequest: { id: 'type-mcp-elicit-support', def: 'ElicitFormRequest' } }, returns: 'Value', desc: '取表单的 requestedSchema（非表单请求返回空）' },
      { name: 'accept(content)', params: 'Value', returns: 'ElicitResult', returnsLinks: { ElicitResult: { id: 'type-mcp-elicit-support', def: 'ElicitResult' } }, desc: '包装"接受"答复：action=Accept，content 透传（runner 侧以 elicit_accept 别名导入，mcp_async_task_runner.rs:57）' },
    ],
    defs: [
      {
        name: 'ElicitResult',
        path: 'foundation/tool/mcp/task/mcp_elicit_support.rs:28',
        desc: '用户/LLM 答复结果——elicit_result_to_input_response 的入参：action（accept/decline）+ content（可选，按 requestedSchema 的 JSON）。',
        code: 'pub struct ElicitResult {\n    pub action: ElicitAction,\n    pub content: Option<Value>,\n}',
      },
      {
        name: 'ElicitFormRequest',
        path: 'foundation/tool/mcp/task/mcp_elicit_support.rs:36',
        desc: '提问表单——build_elicit_request 的返回类型：message（提问文案）+ requested_schema（表单 schema）。',
        code: 'pub struct ElicitFormRequest {\n    pub message: String,\n    pub requested_schema: Value,\n}',
      },
      {
        name: 'ElicitAction',
        path: 'foundation/tool/mcp/task/mcp_elicit_support.rs:12',
        desc: '答复动作枚举，as_str() 输出线缆值。',
        code: 'pub enum ElicitAction {\n    Accept,   // "accept"\n    Decline,  // "decline"\n}',
      },
    ],
    java: {
      name: 'McpElicitSupport（final class）',
      location: 'runner / rpc_steps 的 elicitation 类型集',
      def: 'openjiuwen_extension/.../core/foundation/tool/mcp/task/McpElicitSupport.java:15',
      note: 'Java 直接绑定 MCP SDK 的 McpSchema.ElicitResult / ElicitFormRequest；rust 用轻量镜像类型，线缆形态一致。',
    },
  },
{
    id: 'type-mcp-input-resp-rail',
    module: '内部类',
    name: 'McpInputRespRail（MCP 续答 rail，Path C）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/duplexagent/async_tasks/rails/mcp_input_resp_rail.rs:40',
    summary: 'Path C rail：resume 时注入提示、拦截 submit_mcp_input_resp 虚拟工具并路由回挂起 MCP 任务。',
    detail: 'Rust Path C rail——route submit_mcp_input_resp（Java 保留的唯一 MCP input_resp 路径）回到等待中的 MCP 任务。三个钩子：\n'
      + '1. before_model_call：resume 链每轮首次（llm_iteration==1 且未注入）注入 resume hint system 消息——含 schema 示例 JSON（build_example_content_json）与任务 message，教 LLM 怎么填 submit_mcp_input_resp；\n'
      + '2. before_tool_call：拦截 submit_mcp_input_resp——无挂起条目则拒绝（"本 session 没有等待续答的 MCP 任务"）；单条目时 parse_content_object 规整 content、missing_required_keys 对照 schema 查缺必填键（缺则拒绝让 LLM 重试），通过后组装 {mcp_task_id, correlation_id, content} → try_complete_pending 完成 registry；\n'
      + '3. after_tool_call：续答成功后注册 deferred A2A settle、重指 MCP↔A2A bridge 与活任务上下文到当前 A2A task id、force-finish 宿主回合——插话/多窗口路由继续跟随续答流。\n\n'
      + 'rail 内无 LLM：只做纯代码校验与路由，LLM 在 rail 上游按 hint 生成答复。',
    detailLinks: { McpPendingInputRegistry: 'type-mcp-pending-input-registry', McpTaskClientCapabilities: 'type-mcp-task-client-capabilities', McpInputRespJsonUtil: 'type-mcp-input-resp-json-util' },
    request: [],
    response: [],
    methods: [
      { name: 'before_model_call(ctx)', params: '&AgentCallbackContext', returns: '无', desc: '注入 resume hint（每轮一次，MCP_RESUME_HINT_INJECTED flag + llm_iteration==1 双守卫）' },
      { name: 'before_tool_call(ctx)', params: '&AgentCallbackContext', returns: '无', desc: '拦截 submit_mcp_input_resp：校验 pending / content 必填键，组装 input_resp 并 try_complete_pending；失败拒绝（skip 虚拟工具）' },
      { name: 'after_tool_call(ctx)', params: '&AgentCallbackContext', returns: '无', desc: '续答成功后：注册 deferred A2A settle、重指 bridge 与活任务上下文、force-finish 宿主回合' },
    ],
    java: {
      name: 'McpInputRespRail（final class extends AgentRail）',
      location: 'Rails 管道（duplex 会话）',
      def: 'openjiuwen_extension/.../core/duplexagent/async/rails/McpInputRespRail.java:58',
      note: 'rust AgentRail 钩子不可变：效果经 rail_writeback（stash_inputs / stash_extra）暂存，AgentCallbackManager 在每个 rail 后应用。',
    },
  },
{
    id: 'type-mcp-pending-input-registry',
    module: '内部类',
    name: 'McpPendingInputRegistry（挂起输入登记表）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/duplexagent/async_tasks/input/mcp_pending_input_registry.rs:32',
    summary: '进程级单例登记表：登记 input_required 挂起的 MCP 输入请求，等 input_resp 到达后完成并按 correlation / session / task 检索。',
    detail: '进程级单例登记表（instance()）——MCP 任务挂起等输入期间，登记 PendingMcpInput 条目；用户答复（input_resp）到达时按 correlation_id 查找并完成，把 content 交还 runner。\n\n'
      + '登记时机：runner 的 handle_input_required 在发布 input_required 进度事件前 register（含提问表单 elicit、响应用 watch channel）。\n'
      + '完成时机：rail 拦截 submit_mcp_input_resp 虚拟工具，组装 input_resp 后 complete；runner 侧 await_input_content 经 get_completed_content 取 content（registry 完成值优先于 watch 原始值）。\n'
      + '清理时机：任务失败 discard_by_mcp_task_id；服务端先终态 release_by_mcp_task_id；resume 守卫校验失败时同样丢弃。',
    detailLinks: { McpInputRespRail: 'type-mcp-input-resp-rail', ElicitFormRequest: { id: 'type-mcp-elicit-support', def: 'ElicitFormRequest' } },
    request: [],
    response: [],
    methods: [
      { name: 'instance()', params: '无', returns: '&McpPendingInputRegistry', desc: '进程级单例（OnceLock）' },
      { name: 'register(pending)', params: 'PendingMcpInput', paramsLinks: { PendingMcpInput: { id: 'type-mcp-pending-input-registry', def: 'PendingMcpInput' } }, returns: '无', desc: '登记一条挂起输入（按 correlation_id 索引）' },
      { name: 'find_by_correlation(correlation_id)', params: '&str', returns: 'Option<Arc<PendingMcpInput>>', returnsLinks: { PendingMcpInput: { id: 'type-mcp-pending-input-registry', def: 'PendingMcpInput' } }, desc: '按 correlation_id 查找' },
      { name: 'find_by_mcp_task_id(mcp_task_id)', params: '&str', returns: 'Option<Arc<PendingMcpInput>>', returnsLinks: { PendingMcpInput: { id: 'type-mcp-pending-input-registry', def: 'PendingMcpInput' } }, desc: '按 MCP 任务 id 查找' },
      { name: 'has_waiting_for_session(session_id)', params: '&str', returns: 'bool', desc: '该 session 是否有挂起输入' },
      { name: 'find_open_by_session_id(session_id)', params: '&str', returns: 'Option<Arc<PendingMcpInput>>', returnsLinks: { PendingMcpInput: { id: 'type-mcp-pending-input-registry', def: 'PendingMcpInput' } }, desc: '该 session 单条未完成条目（存在多条时按 Java 语义取一条）' },
      { name: 'list_open_by_session_id(session_id)', params: '&str', returns: 'Vec<Arc<PendingMcpInput>>', returnsLinks: { PendingMcpInput: { id: 'type-mcp-pending-input-registry', def: 'PendingMcpInput' } }, desc: '该 session 全部未完成条目（rail 注入 resume hint 时要求恰 1 条）' },
      { name: 'complete(correlation_id, content)', params: '&str, Value', returns: 'bool', desc: '完成条目并写入 content（触发 watch 通知）；条目不存在返回 false' },
      { name: 'get_completed_content(correlation_id)', params: '&str', returns: 'Option<Value>', desc: '取已完成条目的 content（runner await_input_content 优先取它）' },
      { name: 'remove(correlation_id)', params: 'Option<&str>', returns: '无', desc: '移除条目（None 按空串处理）' },
      { name: 'discard_by_mcp_task_id(mcp_task_id)', params: '&str', returns: '无', desc: '任务失败后丢弃其全部条目' },
      { name: 'release_by_mcp_task_id(mcp_task_id)', params: '&str', returns: '无', desc: '服务端先终态时释放条目（不触发完成）' },
    ],
    defs: [
      {
        name: 'PendingMcpInput',
        path: 'duplexagent/async_tasks/input/mcp_pending_input_registry.rs:275',
        desc: '单条挂起输入：correlation_id（答复对齐）、mcp_task_id、session_id、tool_name、elicitation_key、elicit（提问表单，rail 取 schema 校验答案）、响应用 watch channel。',
        code: 'pub struct PendingMcpInput {\n    // correlation_id / mcp_task_id / session_id / tool_name\n    // elicitation_key + elicit: ElicitFormRequest（schema 供 rail 校验）\n    // response_tx: watch::Sender（答复到达时通知 runner）\n}',
      },
    ],
    java: {
      name: 'McpPendingInputRegistry（final class）',
      location: 'runner / rail 的挂起输入登记表',
      def: 'openjiuwen_extension/.../core/duplexagent/async/input/McpPendingInputRegistry.java:24',
      note: '结构一致；Java 用 CompletableFuture 作响应信号，rust 用 tokio watch channel。',
    },
  },

{
    id: 'type-mcp-task-client-capabilities',
    module: '内部类',
    name: 'McpTaskClientCapabilities（task RPC 扩展）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/foundation/tool/mcp/task/mcp_task_client_capabilities.rs:20',
    summary: '可选 MCP client 扩展 trait：step-wise task RPC 五方法（call_tool_with_meta / create_task / get_task / submit_task_result / fetch_final_result），由 AsyncMcpTool + 后台 runner 驱动。',
    highlight: true,
    detail: '可选 MCP client 扩展 trait：step-wise task RPC。\n\n'
      + '上游 McpClient 不声明这些方法；duplex 扩展层消费本 trait 而不修改核心 client。两个实现：\n'
      + '1. McpTaskClient——直连适配器，每个方法经底层 client 的 send_custom_request 发对应 JSON-RPC（tools/call / tasks/get / tasks/update / tasks/result）；\n'
      + '2. SdkMcpClient——包装层，叠全局锁 / 有效超时 / 连接失败重连（get_task / fetch_final_result 重连后重试一次，其余三个重连后直接报错）。\n\n'
      + 'AsyncMcpTool 持有一个本 trait 的视图（task_client），task 模式的分支全部经它执行：'
      + 'call_tool_with_meta 带 _meta 直调、create_task 建任务并返回初始状态、get_task 拉状态、submit_task_result 提交结果/elicitation 响应、fetch_final_result 取完成任务的最终 CallToolResult。',
    detailLinks: { McpClient: 'type-mcp-client', AsyncMcpTool: 'type-async-mcp-tool' },
    examples: [
      { text: '总览：5 个方法由 duplex 层驱动，宿主（bbp_demo）不直接调用。\n消费方：AsyncMcpTool 持 task_client: Arc<dyn McpTaskClientCapabilities>，任务生命周期由它 + mcp_async_task_runner 后台轮询驱动。\n实现方：McpTaskClient 委托 McpTaskRpcSteps（4 个 RPC 体的唯一实现）；SdkMcpClient 包装层叠锁 / 超时 / 重连（差异见最后一段）。', links: { AsyncMcpTool: 'type-async-mcp-tool', McpTaskClient: 'type-mcp-task-client', McpTaskRpcSteps: 'type-mcp-task-rpc-steps', SdkMcpClient: 'type-sdk-mcp-client' } },
      { text: '① call_tool_with_meta —— 唯一内联方法（不经 rpc_steps，Java SdkMcpClient.callToolOnce 同款）。\n调用方 AsyncMcpTool::call_tool_direct（async_mcp_tool.rs:418-432）：requires_task_mode == false 走这里，空 _meta 剥掉不传。\n实现用的三个 wire 函数——build_task_tool_call_params / is_direct_tool_result / parse_task_state——都来自 McpTaskJsonRpc（mcp_task_json_rpc.rs，可点跳）。\n底层 wire：tools/call 带 task.ttl + _meta；响应是直接 CallToolResult → 原样返回；是 task state → 返回 state.final_result（unwrap_or_default）。', links: { SdkMcpClient: 'type-sdk-mcp-client', AsyncMcpTool: 'type-async-mcp-tool', CallToolResult: { id: 'type-mcp-task-json-rpc', def: 'CallToolResult' }, McpTaskJsonRpc: 'type-mcp-task-json-rpc', build_task_tool_call_params: { id: 'type-mcp-task-json-rpc', method: 'build_task_tool_call_params' }, is_direct_tool_result: { id: 'type-mcp-task-json-rpc', method: 'is_direct_tool_result' }, parse_task_state: { id: 'type-mcp-task-json-rpc', method: 'parse_task_state' } }, code: '// 调用方（async_mcp_tool.rs:418-432 简化）\nlet meta = if meta_empty { None } else { request_meta };\nself.task_client\n    .call_tool_with_meta(self.card.base.name(), arguments, meta, timeout)\n    .await?;\n\n// 实现（mcp_task_client.rs:130-147 简化）\nlet params = build_task_tool_call_params(tool_name, arguments, DEFAULT_TASK_TTL_MS, meta);\nlet response = rpc_steps::normalize_response(\n    self.client.send_custom_request("tools/call", &params, timeout).await?,\n);\nif is_direct_tool_result(&response) {\n    return Ok(response);                       // 直接 CallToolResult 原样返回\n}\nlet state = parse_task_state(&response).map_err(|e| build_error(StatusCode::ToolMcpExecutionError, e))?;\nOk(state.final_result.unwrap_or_default())    // task state → 取 final_result' },
      { text: '② create_task —— 委托 rpc_steps::create_task（task-augmented tools/call 建任务）。\n调用方 AsyncMcpTool::maybe_invoke_async_task（async_mcp_tool.rs:302-317）：失败 → ctx.unregister() 返回 Null；\n已终态且带 final_result → 快速路径直接结算；否则 rebind mcp_task_id、tokio::spawn(poll_until_terminal) 后台轮询并 bind_executor_thread，\ndelegated 模式回 A2A handoff 占位、普通模式回异步占位。', links: { AsyncMcpTool: 'type-async-mcp-tool' }, code: '// trait 实现：委托（mcp_task_client.rs:157-162）\nrpc_steps::create_task(self.client.as_ref(), tool_name, arguments, meta, timeout).await\n\n// rpc_steps::create_task 体（mcp_task_rpc_steps.rs）\nlet params = json_rpc::build_task_tool_call_params(tool_name, arguments, DEFAULT_TASK_TTL_MS, meta);\nlet response = client.send_custom_request("tools/call", &params, timeout).await?;\nif json_rpc::is_direct_tool_result(&response) {\n    return Ok(direct_as_completed_state(response));   // 直接结果 → 合成 completed（direct- 前缀）\n}\njson_rpc::parse_task_state(&response).map_err(|e| build_error(StatusCode::ToolMcpExecutionError, e))' },
      { text: '③ get_task —— 委托 rpc_steps::get_task（tasks/get，NO_TIMEOUT）。\n调用方 5 处：主轮询循环（mcp_async_task_runner.rs:156）、working 首次进度发布前校验（:132）、\n等 input_resp 时的周期终态检查（:424）、输入超时兜底（:273/314）、resume 守卫（mcp_pending_input_resume_guard.rs:33：恢复前校验仍在 input_required，否则 TASK_UNAVAILABLE）。', code: '// trait 实现：委托（mcp_task_client.rs:167-169）\nrpc_steps::get_task(self.client.as_ref(), task_id).await\n\n// rpc_steps::get_task 体（mcp_task_rpc_steps.rs）\nlet params = json_rpc::build_get_task_params(task_id);\nlet response = client.send_custom_request("tasks/get", &params, NO_TIMEOUT).await?;\njson_rpc::parse_task_state(&response).map_err(|e| build_error(StatusCode::ToolMcpExecutionError, e))\n\n// 主轮询（mcp_async_task_runner.rs:156）\nlet next = mcp_client.get_task(&task.task_id).await?;' },
      { text: '④ submit_task_result —— submit_task_update + 追拉 get_task（两连发，返回更新后状态）。\n调用方 mcp_async_task_runner.rs handle_input_required 两条路径（委托 :288 / 本机 :337）：\nelicit_accept(content) → input_responses_for_elicit_result(&task, &result) → 提交。', links: { elicit_accept: { id: 'type-mcp-elicit-support', method: 'accept' }, input_responses_for_elicit_result: { id: 'type-mcp-task-rpc-steps', method: 'input_responses_for_elicit_result' } }, code: '// 调用方（mcp_async_task_runner.rs:334-338 简化）\nlet result = elicit_accept(content);\nlet input_responses = rpc_steps::input_responses_for_elicit_result(&task, &result);\nmcp_client.submit_task_result(&task.task_id, &input_responses).await?;\n\n// trait 实现：两连发（mcp_task_client.rs:175-181）\nrpc_steps::submit_task_update(self.client.as_ref(), task_id, response_payload).await?;\nself.get_task(task_id).await   // tasks/update → tasks/get\n\n// rpc_steps::submit_task_update 体\nlet params = json_rpc::build_task_update_params(task_id, input_responses);\nclient.send_custom_request("tasks/update", &params, NO_TIMEOUT).await?;' },
      { text: '⑤ fetch_final_result —— 先 get_task 取状态，再委托 rpc_steps::fetch_final_result(client, &task)：\nfailed/cancelled → 状态消息作 isError 结果；优先内联 final_result（对象紧凑化、标量转 text content）；最后 fallback tasks/result。\n调用方 mcp_async_task_runner.rs on_terminal（:505）仅 status == Completed：isError → ctx.fail，否则取文本 → ctx.complete（最后一轮 LLM + SSE 发布）。', code: '// trait 实现（mcp_task_client.rs:186-190）\nlet task = self.get_task(task_id).await?;\nrpc_steps::fetch_final_result(self.client.as_ref(), &task).await\n\n// 调用方（mcp_async_task_runner.rs:505-528 简化）\nmatch mcp_client.fetch_final_result(&task.task_id).await {\n    Ok(final_result) => {\n        if call_tool_result_is_error(&final_result) {\n            ctx.fail(Some(&err)).await;                    // isError=true → 失败事件\n        } else {\n            let text = extract_result_text(&final_result);\n            ctx.complete(Some(&text), task.pending_user_choice).await;\n        }\n    }\n    Err(err) => ctx.fail(Some(&err)).await,\n}' },
      { text: '包装层差异（SdkMcpClient，sdk_mcp_client.rs:374-479）：\nget_task / fetch_final_result 连接失败 → 重连后重试一次；\ncall_tool_with_meta / create_task / submit_task_result 连接失败 → 重连后直接返回错误。', links: { SdkMcpClient: 'type-sdk-mcp-client' } },
      { text: '生命周期：create_task → get_task 轮询 →（input_required）submit_task_result → 轮询至完成 → fetch_final_result；\nrequires_task_mode 为 false 时走 ① 直连。' },
    ],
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
    path: 'crates/openjiuwen-core/src/runner/resource.rs:235',
    summary: 'ResourceMgr.mcp_server_resources 的条目：配置 + 存活 client + 已发现工具 id + 刷新时机。',
    detail: '注册的 MCP server 资源条目（ResourceMgr.mcp_server_resources 按 server_id 存）。\n\n'
      + 'get_mcp_tools / get_mcp_tool_infos 按它的 tool_ids 从 tools 注册表取工具；'
      + '重连后 mark_mcp_tool_server_needs_refresh 置位，下次查询时触发 tools/list 刷新。',
    request: [],
    response: [],
    fields: [
      { name: 'config', type: 'McpServerConfig', link: 'type-mcp-server-config', desc: 'server 配置' },
      { name: 'client', type: 'Arc<dyn McpClient>', link: 'type-mcp-client', desc: '存活 MCP client' },
      { name: 'task_client', type: 'Option<Arc<dyn McpTaskClientCapabilities>>', typeLinks: { McpTaskClientCapabilities: 'type-mcp-task-client-capabilities' }, desc: '创建点携带的 task 视图（sse / streamable_http 门面路径 Some；随工具刷新传入 McpTool）', descLinks: { McpTool: 'type-mcp-tool' } },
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
    highlight: true,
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
    path: 'crates/openjiuwen-core/src/foundation/tool/mcp/mod.rs:295',
    summary: 'MCP client 唯一工厂入口：归一化 client_type → 查注册表（内置 provider 自动播种）→ provider.create；未知类型报错。',
    detail: 'MCP client 的唯一工厂入口，单路径：\n'
      + '1. client_type 归一化（小写；streamable-http → streamable_http）；\n'
      + '2. 查 provider 注册表——注册表惰性初始化时已播种五个内置 provider，宿主 register_provider 的 override 会覆盖；\n'
      + '3. 命中 → provider.create(config)；未命中 → Err(ToolMcpClientNotSupported)。\n\n'
      + '内置组合：sse / streamable_http → SdkMcpClient 门面（内包 raw 传输；lock / on_reconnect / 请求超时 + task 视图）；stdio / openapi / playwright → raw 具体 client。'
      + '注意：门面包装与 task RPC 可用是两个维度——task RPC 实际可用的是底层覆写 send_custom_request 的三个：sse / streamable_http（经门面转发 inner）与 stdio（raw 覆写，duplex 适配器用 McpTaskClient 包 raw client；仅当 stdio server 声明 taskSupport 才可观察）；openapi / playwright 不可用。\n\n'
      + '返回类型说明：签名是 Result<Arc<dyn McpClient>, BaseError>——sse / streamable_http 路径实际构造的是 Arc<SdkMcpClient>，返回时隐式强转（unsized coercion）擦除具体类型。调用方只能按 McpClient 协议使用，看不到 SdkMcpClient 特有方法（inner() / task_client() 等）；需要连同 task 视图一起拿到时用 create_client_with_task_view（sse / streamable_http 返回 Some，其余 None）。\n\n'
      + '调用方：JNI JniMcpClient.nativeCreate / napi mcpCreate / PyO3 PyMcpClient（三个桥都走 create_client）；'
      + 'core 内部 ResourceMgr（runner/resource.rs inner_add_mcp_server，走 create_client_with_task_view 并把 task 视图存进 McpServerResource）。',
    highlight: true,
    detailLinks: { McpTaskJsonRpc: 'type-mcp-task-json-rpc', ResourceMgr: 'type-resource-mgr', SdkMcpClient: 'type-sdk-mcp-client', ToolMcpClientNotSupported: 'type-status-code', McpClient: 'type-mcp-client', register_provider: 'fn-mcp-register-provider', McpTaskClient: 'type-mcp-task-client', stdio: { id: 'type-mcp-client-impls', def: 'StdioMcpClient' }, streamable_http: { id: 'type-mcp-client-impls', def: 'StreamableHttpMcpClient' }, sse: { id: 'type-mcp-client-impls', def: 'SseClient' }, openapi: { id: 'type-mcp-client-impls', def: 'OpenApiClient' }, playwright: { id: 'type-mcp-client-impls', def: 'PlaywrightClient' } },
    request: [
      { name: 'config', type: 'McpServerConfig', link: 'type-mcp-server-config', required: true, desc: 'server 配置：server_id / server_name / server_path / client_type / params / auth / ssl' },
    ],
    response: [
      { name: 'client', type: 'Result<Arc<dyn McpClient>, BaseError>', typeLinks: { McpClient: 'type-mcp-client', BaseError: 'type-base-error' }, desc: 'override 或内置传输构建的 client；未知类型 Err(ToolMcpClientNotSupported)', descLinks: { ToolMcpClientNotSupported: 'type-status-code' } },
    ],
    methodsTitle: '相关函数',
    methods: [
      { name: 'create_client_with_task_view(config)', params: 'McpServerConfig', paramsLinks: { McpServerConfig: 'type-mcp-server-config' }, returns: 'Result<(Arc<dyn McpClient>, Option<Arc<dyn McpTaskClientCapabilities>>), BaseError>', returnsLinks: { McpClient: 'type-mcp-client', McpTaskClientCapabilities: 'type-mcp-task-client-capabilities' }, desc: '同 create_client 的注册路径，但一次性产出双视图：provider 覆写 create_with_task_view（sse / streamable_http 门面）时 task 视图为 Some（同一 SdkMcpClient 的两次 coercion）；其余 provider 为 None（调用方用 McpTaskClient 现包）', descLinks: { create_with_task_view: { id: 'fn-mcp-register-provider', def: 'McpClientProvider' }, McpTaskClient: 'type-mcp-task-client' } },
      { name: 'register_provider(provider)', nameLinks: { register_provider: 'fn-mcp-register-provider' }, params: 'Arc<dyn McpClientProvider>', paramsLinks: { McpClientProvider: { id: 'fn-mcp-register-provider', def: 'McpClientProvider' } }, returns: '无', desc: '注册 override provider（type_name 小写归一，streamable-http → streamable_http）' },
      { name: 'has_provider(type_name)', nameLinks: { has_provider: 'fn-mcp-has-provider' }, params: '&str', returns: 'bool', desc: '该类型是否有可用 provider（内置类型恒 true；override 大小写不敏感）' },
    ],
    java: {
      name: 'McpClientFactory（类）',
      location: 'JniMcpClient.nativeCreate / ToolMgr 建连路径',
      def: 'openjiuwen_src/.../core/foundation/tool/mcp/McpClientFactory.java:26',
      note: 'create/register/hasProvider 三入口对应；Rust 显式注册替代 ServiceLoader 类路径发现；未知类型：Java throw UnsupportedOperationException ↔ Rust Err(ToolMcpClientNotSupported)。',
    },
    examples: [
      {
        text: '真实调用点：jiuwen-va/crates/jiuwenva-host/src/tools/mcp.rs connect_one()（节选；实际为 McpServerEntry 解构 + params JSON 对象转 map）。第 1 步：组装 McpServerConfig（streamable_http 传输）。',
        links: { McpServerConfig: 'type-mcp-server-config' },
        code: 'let cfg = McpServerConfig {\n    server_id: "media-agent-mcp".into(),\n    server_name: "media-agent-mcp".into(),\n    server_path: "http://127.0.0.1:8099/mcp/general".into(),\n    client_type: "streamable_http".into(),\n    params: [("url".into(), json!("http://127.0.0.1:8099/mcp/general"))]\n        .into_iter().collect(),\n    auth_headers: Default::default(),\n    auth_query_params: Default::default(),\n    verify_ssl: false,\n    ssl_cert: None,\n};',
      },
      {
        text: '第 2 步：构建 client——唯一工厂入口；未知类型返回 Err（节选省略 anyhow 错误包装，实际为 create_client(cfg).map_err(...)）。',
        code: 'let client = create_client(cfg)?;',
      },
      {
        text: '第 3 步：连接（retry=1, timeout=30s）+ 列举工具 + 逐工具包装为 McpTool（复合 id；第 4 参 None 表示宿主路径无注册点 task 视图，duplex 适配器 fallback 现包）。',
        links: { McpTool: 'type-mcp-tool' },
        code: 'client.connect(1, 30.0).await?;\nlet cards = client.list_tools(NO_TIMEOUT).await?;\nfor card in cards {\n    let tool_id = format!("{}.{}.{}", server_id, server_name, card.name());\n    let mcp_tool = McpTool::new(Arc::clone(&client), card, tool_id, None);\n    tools.push(Arc::new(mcp_tool) as Arc<dyn Tool>);\n}',
      },
    ],
  },

{
    id: 'fn-mcp-register-provider',
    module: '内部类',
    name: 'register_provider()（注册 client provider）',
    method: '函数',
    path: 'crates/openjiuwen-core/src/foundation/tool/mcp/mod.rs:260',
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
        path: 'foundation/tool/mcp/mod.rs:186',
        desc: 'provider SPI：type_name() 为传输键（如 "streamable_http"、"sse"）；create() 从配置构建 client；create_with_task_view() 可选覆写——具体 client 同时实现 McpTaskClientCapabilities 时（sse / streamable_http 的 SdkMcpClient 门面），从同一个 Arc<SdkMcpClient> 在类型擦除前产出双视图（Java 一个对象即两个接口 instanceof 的 Rust 替代），默认 None（调用方 McpTaskClient 现包 fallback）。内置五条由注册表惰性初始化播种；register_provider 是预留 override 入口（当前生产无调用方、JNI 桥未暴露注册函数）。',
        codeLinks: { McpServerConfig: 'type-mcp-server-config', McpClient: 'type-mcp-client', McpTaskClientCapabilities: 'type-mcp-task-client-capabilities', SdkMcpClient: 'type-sdk-mcp-client', McpTaskClient: 'type-mcp-task-client' },
        code: 'pub trait McpClientProvider: Send + Sync {\n    fn type_name(&self) -> &str;\n    fn create(&self, config: McpServerConfig) -> Arc<dyn McpClient>;\n    fn create_with_task_view(\n        &self,\n        config: McpServerConfig,\n    ) -> Option<(Arc<dyn McpClient>, Arc<dyn McpTaskClientCapabilities>)> {\n        None\n    }\n}',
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
    path: 'crates/openjiuwen-core/src/foundation/tool/mcp/mod.rs:271',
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
        path: 'foundation/tool/mcp/provider.rs:38',
        desc: 'type_name "stdio" → StdioMcpClient：本地进程通信传输（npx 启动的 MCP server），params 为 {command, args, env, cwd}。',
        descLinks: { StdioMcpClient: { id: 'type-mcp-client-impls', def: 'StdioMcpClient' } },
        code: 'pub struct StdioMcpClientProvider;\n// type_name() = "stdio"\n// create(config) -> Arc<dyn McpClient>（StdioMcpClient::new(config)）',
        codeLinks: { StdioMcpClient: { id: 'type-mcp-client-impls', def: 'StdioMcpClient' }, McpClient: 'type-mcp-client' },
      },
      {
        name: 'StreamableHttpMcpClientProvider',
        path: 'foundation/tool/mcp/provider.rs:53',
        desc: 'type_name "streamable_http" → SdkMcpClient 门面（内包 StreamableHttpMcpClient）：门面覆盖 raw 条目，保留 task_client / lock / on_reconnect；并覆写 create_with_task_view——同一个 Arc<SdkMcpClient> 在类型擦除前产出 McpClient 与 McpTaskClientCapabilities 双视图（create_client_with_task_view 的 Some 来源）。',
        descLinks: { StreamableHttpMcpClient: { id: 'type-mcp-client-impls', def: 'StreamableHttpMcpClient' }, SdkMcpClient: 'type-sdk-mcp-client', McpTaskClientCapabilities: 'type-mcp-task-client-capabilities', create_client_with_task_view: 'fn-mcp-client-factory' },
        code: 'pub struct StreamableHttpMcpClientProvider;\n// type_name() = "streamable_http"\n// create(config) -> Arc<dyn McpClient>（SdkMcpClient::from_config(config) 门面，内包 StreamableHttpMcpClient）\n// create_with_task_view(config) -> Some((Arc<dyn McpClient>, Arc<dyn McpTaskClientCapabilities>))\n//   同一 Arc<SdkMcpClient> 两次 unsized coercion，擦除前双视图同源',
        codeLinks: { StreamableHttpMcpClient: { id: 'type-mcp-client-impls', def: 'StreamableHttpMcpClient' }, McpClient: 'type-mcp-client', SdkMcpClient: 'type-sdk-mcp-client', McpTaskClientCapabilities: 'type-mcp-task-client-capabilities' },
      },
      {
        name: 'SseMcpClientProvider',
        path: 'foundation/tool/mcp/provider.rs:89',
        desc: 'type_name "sse" → SdkMcpClient 门面（内包 SseClient）：门面覆盖 raw 条目，保留 task_client / lock / on_reconnect；并覆写 create_with_task_view——同一个 Arc<SdkMcpClient> 在类型擦除前产出 McpClient 与 McpTaskClientCapabilities 双视图（create_client_with_task_view 的 Some 来源）。',
        descLinks: { SseClient: { id: 'type-mcp-client-impls', def: 'SseClient' }, SdkMcpClient: 'type-sdk-mcp-client', McpTaskClientCapabilities: 'type-mcp-task-client-capabilities', create_client_with_task_view: 'fn-mcp-client-factory' },
        code: 'pub struct SseMcpClientProvider;\n// type_name() = "sse"\n// create(config) -> Arc<dyn McpClient>（SdkMcpClient::from_config(config) 门面，内包 SseClient）\n// create_with_task_view(config) -> Some((Arc<dyn McpClient>, Arc<dyn McpTaskClientCapabilities>))\n//   同一 Arc<SdkMcpClient> 两次 unsized coercion，擦除前双视图同源',
        codeLinks: { SseClient: { id: 'type-mcp-client-impls', def: 'SseClient' }, McpClient: 'type-mcp-client', SdkMcpClient: 'type-sdk-mcp-client', McpTaskClientCapabilities: 'type-mcp-task-client-capabilities' },
      },
      {
        name: 'OpenApiMcpClientProvider',
        path: 'foundation/tool/mcp/provider.rs:122',
        desc: 'type_name "openapi" → OpenApiClient：从 OpenAPI 描述驱动工具调用。注意 openapi 不读取 verify_ssl / ssl_cert。',
        descLinks: { OpenApiClient: { id: 'type-mcp-client-impls', def: 'OpenApiClient' } },
        code: 'pub struct OpenApiMcpClientProvider;\n// type_name() = "openapi"\n// create(config) -> Arc<dyn McpClient>（OpenApiClient::new(config)）',
        codeLinks: { OpenApiClient: { id: 'type-mcp-client-impls', def: 'OpenApiClient' }, McpClient: 'type-mcp-client' },
      },
      {
        name: 'PlaywrightMcpClientProvider',
        path: 'foundation/tool/mcp/provider.rs:135',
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
      + '2. PlaywrightClient 是纯委托——按 serverPath 是否以 "http" 开头选择 SseClient 或 StdioMcpClient，全量转发调用。\n\n'
      + 'McpClient 九方法覆盖矩阵：\n'
      + '1. 必实现 5 个（connect / disconnect / list_tools / call_tool / server_path）——trait 无默认体，五个实现各自独立写自己的实现（编译强制，如 connect：stdio 是 spawn 子进程 + rmcp 握手，sse 是 HTTP 建连）\n'
      + '2. list_resources / read_resource（MCP Resources 特性：server 暴露的可读数据对象——如文件 file:///workspace/config.yaml、日志 file:///logs/app.log、数据库记录 db://users/42 等，只读不执行；URI 寻址，resources/list 列举、resources/read 读内容）由 HTTP 系覆写——sse 系走真实 RPC，openapi 覆写为恒空占位，playwright 转发 delegate；stdio / streamable_http 走默认（空 / 不支持）\n'
      + '3. send_custom_request 由 rmcp 系（stdio / streamable_http）与补齐后的 sse 覆写，openapi 默认不支持，playwright 转发 delegate（能力取决于 delegate）\n'
      + '4. get_tool_info 全部走默认（扫 list_tools）。',
    detailLinks: { McpClient: 'type-mcp-client', SseClient: { id: 'type-mcp-client-impls', def: 'SseClient' }, PlaywrightClient: { id: 'type-mcp-client-impls', def: 'PlaywrightClient' }, StdioMcpClient: { id: 'type-mcp-client-impls', def: 'StdioMcpClient' }, AbstractHttpMcpClient: { id: 'type-mcp-client-impls', def: 'AbstractHttpMcpClient' }, stdio: { id: 'type-mcp-client-impls', def: 'StdioMcpClient' }, streamable_http: { id: 'type-mcp-client-impls', def: 'StreamableHttpMcpClient' }, sse: { id: 'type-mcp-client-impls', def: 'SseClient' }, openapi: { id: 'type-mcp-client-impls', def: 'OpenApiClient' }, playwright: { id: 'type-mcp-client-impls', def: 'PlaywrightClient' } },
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
      {
        name: 'resolve_tool_task_support',
        path: 'stdio_client.rs:335 / streamable_http_client.rs:449（两份拷贝，私有）',
        desc: '私有自由函数（非 McpClient trait 方法）：解析 rmcp Tool 的 taskSupport——优先 execution.taskSupport；fallback _meta.execution.taskSupport（部分服务器/Java SDK 发出的位置，serde_json 反序列化成 rmcp TaskSupport）。两个 task-capable 具体 client（StdioMcpClient / StreamableHttpMcpClient）的 list_tools 经各自的 register_native_task_support 调用它，再把结果登记进 TASK_SUPPORT_BY_TOOL_ID。',
        descLinks: { McpClient: 'type-mcp-client', Tool: { id: 'type-rmcp-tool-execution', def: 'Tool' }, StdioMcpClient: { id: 'type-mcp-client-impls', def: 'StdioMcpClient' }, StreamableHttpMcpClient: { id: 'type-mcp-client-impls', def: 'StreamableHttpMcpClient' }, TaskSupport: { id: 'type-rmcp-tool-execution', def: 'TaskSupport' }, TASK_SUPPORT_BY_TOOL_ID: { id: 'type-mcp-task-tool-cards', def: 'TASK_SUPPORT_BY_TOOL_ID' } },
        code: 'fn resolve_tool_task_support(tool: &Tool) -> Option<TaskSupport> {\n    if let Some(task_support) = tool\n        .execution\n        .as_ref()\n        .and_then(|execution| execution.task_support)\n    {\n        return Some(task_support);\n    }\n    let meta = tool.meta.as_ref()?;\n    let execution = meta.0.get("execution")?;\n    let raw = execution.get("taskSupport")?;\n    serde_json::from_value(raw.clone()).ok()\n}',
        codeLinks: { Tool: { id: 'type-rmcp-tool-execution', def: 'Tool' }, TaskSupport: { id: 'type-rmcp-tool-execution', def: 'TaskSupport' } },
      },
    ],
  },


{
    id: 'type-deferred-a2a-handoff-settle',
    module: '内部类',
    name: 'DeferredA2aHandoffSettle（deferred A2A 交接结算）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/duplexagent/schema/deferred_a2a_handoff_settle.rs:25',
    summary: 'deferred A2A 交接结算：进程级 pending 槽 map（a2a_task_id → watch channel）+ task-local 当前任务号 + 超时控制（默认 600s）。',
    detail: 'deferred A2A 交接结算（镜像 Java DeferredA2aHandoffSettle）：A2A handler 可以先返回 provisional answer（占位信封），后台委派完成后宿主把真实结果 settle 进 deferred 槽，等待方拿到补发结果。\n\n'
      + '1. 存储：进程级 pending 槽 map——RwLock<HashMap<String, watch::Sender<Option<Value>>>>（Java CompletableFuture 的镜像；watch 多消费者满足 complete / await 语义）；\n'
      + '2. 当前任务号：task_local CURRENT_A2A_TASK_ID（handler invoke 期间绑定；另有 host-task 映射兜底——JNI rail 在 A2A poll task_local 之外也能解析）；\n'
      + '3. 超时：默认 600s，JNI 属性（openjiuwen.a2a.deferred-handoff-timeout-seconds）/ 环境变量（OPENJIUWEN_A2A_DEFERRED_HANDOFF_TIMEOUT_SECONDS）可覆盖。\n\n'
      + '生命周期：register（开槽，幂等）→ await 等待（带超时）→ complete / fail 结算（槽关闭、等待方收到结果/失败）→ clear_all 清场。delegation_progress 结果类型判定（is_delegation_progress_type）决定进度 vs 终态。',
    request: [],
    response: [],
    methods: [
      { name: 'bind_for_host_task(host_task_id, a2a_task_id)', params: '&str, Option<&str>', returns: '()', desc: '宿主 React 任务号 ↔ A2A 任务号映射登记（barge 后 JNI rail 解析回退用，:62）' },
      { name: 'set_current_a2a_task_id(a2a_task_id) / clear_current_a2a_task_id()', params: 'Option<String> / 无', returns: '()', desc: '当前 A2A 任务号 set / clear（同时登记 host-task 映射，:100 / :108）' },
      { name: 'current_a2a_task_id()', params: '无', returns: 'Option<String>', desc: '取当前任务号：task_local 优先，回退宿主 React 任务映射（:116）' },
      { name: 'register(a2a_task_id)', params: '&str', returns: 'watch::Receiver<Option<Value>>', desc: '开 deferred 槽（幂等），返回等待 receiver；空 id 返回已完成的空对象 receiver（:130）' },
      { name: 'has_pending(a2a_task_id)', params: '&str', returns: 'bool', desc: '槽是否仍挂起（:154）' },
      { name: 'complete(a2a_task_id, result)', params: '&str, Option<Value>', returns: 'bool', desc: '结算：把结果发给等待方并关闭槽（:160）' },
      { name: 'fail(a2a_task_id, error)', params: '&str, Option<&str>', returns: '()', desc: '失败结算：error 信封发给等待方（:199）' },
      { name: 'clear_all()', params: '无', returns: '()', desc: '清空全部槽（:267）' },
      { name: 'is_delegation_progress_type(result_type)', params: 'Option<&Value>', returns: 'bool', desc: '结果类型是否 delegation_progress（进度 vs 终态判定，:274）' },
      { name: 'set_deferred_handoff_timeout_override(seconds) / resolve_deferred_handoff_timeout_seconds()', params: 'u64 / 无', returns: '() / u64', desc: 'JNI 属性超时覆盖注入与解析（默认 600s，:289 / :297）' },
    ],
    examplesTitle: '详解',
    examples: [
      {
        exId: 'complete-detail',
        text: 'complete(a2a_task_id, result) 详解（:160-194）\n**① 空白 id → false**：trim 为空直接返回；\n**② 查槽**：pending map 有该 a2a_task_id 才继续；\n**③ payload 兜底**：result 为 None → 空对象 {}（信封不为空，等待方总拿到 JSON）；\n**④ 日志**：[DEFERRED-SETTLE] complete slot taskId={} resultType={} outputLen={}——resultType 取 payload.result_type（无则 "null"）；outputLen 只统计 output 键（不回退 response，Java 同款）；\n**⑤ tx.send(Some(payload))**：等待方（await_result 的 watch receiver）收到结果——槽不在此删除，移除由等待方在收结果/超时后做（Java complete 镜像语义）；\n**⑥ 槽不存在 → false**：warn "No deferred A2A handoff settle pending for taskId={}"。\n\n返回 bool 供调用方判断「结算是否命中」——settle_deferred_a2a_handoff 末步依赖它把 react 结果沿正确流送达宿主。',
        code: 'pub fn complete(a2a_task_id: &str, result: Option<Value>) -> bool {\n    if a2a_task_id.trim().is_empty() {\n        return false;\n    }\n    let map = pending().read().unwrap();\n    if let Some(tx) = map.get(a2a_task_id) {\n        let payload = result.unwrap_or_else(|| serde_json::json!({}));\n        let result_type = match payload.get("result_type") {\n            Some(Value::String(s)) => s.clone(),\n            Some(other) => other.to_string(),\n            None => "null".to_string(),\n        };\n        let output_len = match payload.get("output") {\n            Some(Value::String(s)) => s.len(),\n            Some(other) => other.to_string().len(),\n            None => 0,\n        };\n        log::info!(\n            "[DEFERRED-SETTLE] complete slot taskId={} resultType={} outputLen={}",\n            a2a_task_id, result_type, output_len\n        );\n        let _ = tx.send(Some(payload));\n        true\n    } else {\n        log::warn!("No deferred A2A handoff settle pending for taskId={}", a2a_task_id);\n        false\n    }\n}',
      },
    ],
  },

{
    id: 'type-async-delegation-bridge',
    module: '内部数据结构',
    name: 'AsyncDelegationBridge（异步委派桥）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/duplexagent/schema/async_delegation_bridge.rs:20',
    summary: '委派身份映射值对象：宿主会话 ↔ 委派会话 ↔ 远程 agent ↔ A2A 任务 ↔ MCP 任务；进程级注册表登记，进度/结果沿正确 A2A 通道回流。',
    detail: '不可变值对象：登记"这个委派会话属于哪个宿主、对应哪个远程 agent、对哪个 A2A 任务"的身份映射；进程级注册表在兄弟模块 async_delegation_bridge_registry，后台 MCP 任务的进度/结果靠桥沿正确 A2A 通道回流宿主。\n\n'
      + '值语义三类：身份值（sa / delegate / remote，bind 后不变）；任务身份（mcp_task_id，创建后补写）；路由指针（a2a_task_id，随流重指向）；预留槽（delegate_call_id，生产恒 None）。详解见下方示例块。\n\n'
      + '序列化：serde snake_case（None 字段 skip）；to_map 无条件带 6 个 key。',
    detailLinks: { AsyncMcpTool: 'type-async-mcp-tool', McpAsyncTaskContext: 'type-mcp-async-task-context' },
    request: [],
    response: [],
    fields: [
      { name: 'sa_session_id', type: 'Option<String>', desc: '宿主会话 id（如 sa-1001）' },
      { name: 'delegate_session_id', type: 'Option<String>', desc: '委派会话全名（sa-1001:delegate:media-agent）' },
      { name: 'remote_agent_id', type: 'Option<String>', desc: '远程 agent id（media-agent）' },
      { name: 'a2a_task_id', type: 'Option<String>', desc: '当前 A2A 任务号（路由指针，随流重指向）' },
      { name: 'mcp_task_id', type: 'Option<String>', desc: 'MCP 任务号（任务创建后补写）' },
      { name: 'delegate_call_id', type: 'Option<String>', desc: '宿主发起委派的 tool_call id（预留槽，生产恒 None）' },
    ],
    methods: [
      { name: 'is_delegated()', params: '无', returns: 'bool', desc: 'sa 与 delegate 都非空为委派模式（:37）' },
      { name: 'to_map()', params: '无', returns: 'Map<String, Value>', desc: '序列化为 map（无条件带 6 个 key，:46）' },
      { name: 'resolve_sa_session_id(delegate_session_id)', params: '&str', returns: 'Option<String>', desc: '取 delegate 中缀前段 = 宿主会话 id（:70）' },
      { name: 'resolve_remote_agent_id(delegate_session_id)', params: '&str', returns: 'Option<String>', desc: '取 delegate 中缀后段 = 远程 agent id（:84）' },
    ],
    java: {
      name: 'AsyncDelegationBridge（final class，builder）',
      location: 'bindDelegationBridgeIfNeeded 构造；注册表 refresh 原样携带',
      def: 'openjiuwen_extension/.../duplexagent/schema/AsyncDelegationBridge.java',
      note: '6 字段 + builder + isDelegated + toMap + resolveSaSessionId / resolveRemoteAgentId；delegateCallId 生产恒 null 两边一致。',
    },
    foldCode: true,
    examples: [
      {
        exId: 'adb-detail',
        text: '委派桥详解（bind_delegation_bridge_if_needed 建的是什么）\n\n委派会话 id 格式 = <宿主SA会话id>:delegate:<远程agent id>，例：sa-1001:delegate:media-agent。\nresolve_sa_session_id 取前段（sa-1001）、resolve_remote_agent_id 取后段（media-agent）——两段都取到才接线。\n\n桥 = 不可变值对象 AsyncDelegationBridge + 进程级注册表：把"这个委派会话属于哪个宿主、对应哪个远程 agent、对哪个 A2A 任务"的身份映射登记下来——后台 MCP 任务的进度/结果靠它沿正确 A2A 通道回流宿主。\n\n字段含义与值语义：\n\n**1. 身份值（bind 后不变）**\nsa_session_id = 宿主会话（sa-1001）；\ndelegate_session_id = 委派会话全名（sa-1001:delegate:media-agent）；\nremote_agent_id = 远程 agent（media-agent）。\n\n**2. 任务身份（创建后补写）**\nmcp_task_id = MCP 任务号——bind 时任务还没创建故为 None，任务创建后 refresh 补上，此后不变。\n\n**3. 路由指针（随流重指向）**\na2a_task_id = 当前 A2A 任务号（非档案值）：MCP 任务完成时凭 a2a_task_id_for_mcp 找到回流目标流。\n同一 MCP 任务会跨多个 A2A 回合存活（宿主收到 handoff 占位后回合结束；插话 / 多窗口 / 新轮询产生新流），所以 refresh_bridge_a2a_task_id（afterToolCall 内，与 register_deferred_settle 用同一 id）每次为新流注册 settle 槽的同时把桥重指向当前任务号——"re-point the MCP↔A2A bridge at the current task so barge / multi-window routing follows this stream"。\n\n**4. 预留槽（当前无数据源）**\ndelegate_call_id = 宿主模型发起委派的那次 tool_call 的 id（如 call-1）：生产链路无数据源、恒 None；更新时原样携带；toMap 无条件带 key 但生产无调用点（bind 时 builder 不设、rebind 原样携带）。语义为并发 / 连续委派时区分哪次 call 的现成挂点。\n\nis_delegated()（sa 与 delegate 都非空）驱动 AsyncMcpTool ⑤-⑦的 delegated 分支。',
        links: { bind_delegation_bridge_if_needed: { id: 'type-async-mcp-tool', method: 'bind_delegation_bridge_if_needed(ctx, kwargs)' }, AsyncMcpTool: 'type-async-mcp-tool' },
        code: 'pub struct AsyncDelegationBridge {\n    pub sa_session_id: Option<String>,\n    pub delegate_session_id: Option<String>,\n    pub remote_agent_id: Option<String>,\n    pub a2a_task_id: Option<String>,\n    pub mcp_task_id: Option<String>,\n    pub delegate_call_id: Option<String>,\n}',
      },
    ],
  },

{
    id: 'type-mcp-async-task-progress-holder',
    module: '内部类',
    name: 'McpAsyncTaskProgressHolder（MCP 任务进度持有器）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/duplexagent/async_tasks/progress/mcp_async_task_progress_holder.rs:18',
    summary: '发布时进度旁缓存：按 mcp_task_id 存 McpAsyncTaskProgressPayload（进程级 map），供 progress rails 取用；capture / peek / poll / clear 四操作。',
    detail: 'MCP 异步任务进度的发布时旁缓存（单元结构体 + 进程级 BY_MCP_TASK_ID map，key = mcp_task_id）。\n\n'
      + '1. 定位：任务绑定载荷优先走路由元数据；本持有器是发布时刻的 side cache，供并行进度回合的 progress rails 取用；\n'
      + '2. capture：mcp_task_id 为 None / 纯空白（Java isBlank 同判）跳过，否则覆盖写入；\n'
      + '3. peek（非破坏读）/ poll（破坏读，取出即删）/ clear（删除）——空白 id 一律返回 None / no-op。',
    detailLinks: { McpAsyncTaskProgressPayload: 'type-mcp-async-task-progress-payload' },
    request: [],
    response: [],
    methods: [
      { name: 'capture(payload)', params: '&McpAsyncTaskProgressPayload', paramsLinks: { McpAsyncTaskProgressPayload: 'type-mcp-async-task-progress-payload' }, returns: '()', desc: '按 mcp_task_id 覆盖写入（None / 空白跳过，:24）' },
      { name: 'peek(mcp_task_id)', params: '&str', returns: 'Option<McpAsyncTaskProgressPayload>', returnsLinks: { McpAsyncTaskProgressPayload: 'type-mcp-async-task-progress-payload' }, desc: '非破坏读（:39）' },
      { name: 'poll(mcp_task_id)', params: '&str', returns: 'Option<McpAsyncTaskProgressPayload>', returnsLinks: { McpAsyncTaskProgressPayload: 'type-mcp-async-task-progress-payload' }, desc: '破坏读：取出即删（:47）' },
      { name: 'clear(mcp_task_id)', params: '&str', returns: '()', desc: '删除（:55）' },
    ],
    defsTitle: '相关定义',
    defs: [
      {
        name: 'BY_MCP_TASK_ID',
        path: 'duplexagent/async_tasks/progress/mcp_async_task_progress_holder.rs:11',
        desc: '进程级静态存储（文件级，非 struct 字段）：OnceLock<RwLock<HashMap<String, McpAsyncTaskProgressPayload>>>，key = mcp_task_id——capture / peek / poll / clear 四操作的存储后端。OnceLock 惰性初始化（store() 首次调用时 get_or_init 播种空 map）；RwLock 按操作性质取锁：peek 只读锁（多读者并发）、capture / poll / clear 写锁（互斥）。',
        descLinks: { McpAsyncTaskProgressPayload: 'type-mcp-async-task-progress-payload' },
        code: 'static BY_MCP_TASK_ID: OnceLock<RwLock<HashMap<String, McpAsyncTaskProgressPayload>>> =\n    OnceLock::new();\n\nfn store() -> &\'static RwLock<HashMap<String, McpAsyncTaskProgressPayload>> {\n    BY_MCP_TASK_ID.get_or_init(|| RwLock::new(HashMap::new()))\n}',
      },
    ],
  },

{
    id: 'type-mcp-async-task-progress-payload',
    module: '内部数据结构',
    name: 'McpAsyncTaskProgressPayload（MCP 异步任务进度载荷）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/duplexagent/async_tasks/api/mcp_async_task_progress_payload.rs:22',
    summary: '委派 MCP 任务进度载荷：stage 驱动 is_input_required / is_terminal 判定，to_notify_map 序列化给 DA；from_progress_fields / from_progress_map 两个构造入口。',
    detail: '委派 MCP 异步任务进度的载荷（发布器 publish 的入参，A2A handoff settle 前送达 DA 委派会话）。\n\n'
      + '1. stage 是主键：is_input_required（stage == input_required）、is_terminal（completed / cancelled / failed）都由它判定；\n'
      + '2. 构造两入口：from_progress_fields（JNI 桥携带的字符串字段，其余默认 None/空）、from_progress_map（enriched map 反序列化，非法返回 None——发布器按此跳过）；\n'
      + '3. to_notify_map：序列化为送达 DA 的 notify map（stage / message / sessionId+sa_session_id / mcp_task_id / correlation_id / tool_name / a2a_task_id / source_agent / requested_schema / pending_user_choice 条件带）；\n'
      + '4. SYNTHETIC_USER_QUERY_PREFIX = "MCP 异步任务进度通知："——合成用户查询前缀（buildSyntheticUserQuery 用）。',
    request: [],
    response: [],
    fields: [
      { name: 'stage', type: 'String', desc: '阶段（working / input_required / completed / cancelled / failed）' },
      { name: 'message', type: 'Option<String>', desc: '进度消息' },
      { name: 'mcp_task_id', type: 'Option<String>', desc: 'MCP 任务号' },
      { name: 'correlation_id', type: 'Option<String>', desc: '相关标识（pending input 对齐）' },
      { name: 'sa_session_id', type: 'Option<String>', desc: '宿主会话 id' },
      { name: 'tool_name', type: 'Option<String>', desc: '工具名' },
      { name: 'a2a_task_id', type: 'Option<String>', desc: 'A2A 任务号' },
      { name: 'source_agent', type: 'Option<String>', desc: '来源 agent（桥的 remote_agent_id 回填）' },
      { name: 'requested_schema', type: 'Option<Value>', desc: '请求表单 schema（elicitation）' },
      { name: 'pending_user_choice', type: 'Option<bool>', desc: '是否等待用户选择' },
    ],
    methodsTitle: '访问器（10）',
    methods: [
      { name: 'stage() / message() / mcp_task_id() / correlation_id() / sa_session_id() / tool_name() / a2a_task_id() / source_agent()', params: '无', returns: '&str / Option<&str>', desc: '字段访问器（:36-59）' },
      { name: 'requested_schema()', params: '无', returns: 'Option<&Value>', desc: '请求表单 schema（:60）' },
      { name: 'pending_user_choice() / is_pending_user_choice()', params: '无', returns: 'Option<bool> / bool', desc: '待用户选择取值与判定（:63 / :68）' },
      { name: 'to_input_event_with_formatter(payload, query_formatter)', nameLinks: { 'to_input_event_with_formatter(payload, query_formatter)': { id: 'type-mcp-async-task-progress-payload', ex: 'tief-detail' } }, params: '&Self, Option<&dyn McpAsyncTaskProgressQueryFormatter>', paramsLinks: { McpAsyncTaskProgressQueryFormatter: { id: 'type-query-formatters', def: 'McpAsyncTaskProgressQueryFormatter' } }, returns: 'InputEvent', desc: 'payload → 合成进度 InputEvent：query 构造（formatter / 回退 build_synthetic_user_query）+ metadata 打标 + 全量随行（:214）——方法名可点跳下方详解' },
    ],
    privateMethodsTitle: '判定与构造（5）',
    privateMethods: [
      { name: 'is_input_required()', params: '无', returns: 'bool', desc: 'stage == input_required（:73）' },
      { name: 'is_terminal()', params: '无', returns: 'bool', desc: 'stage ∈ completed / cancelled / failed（:79）' },
      { name: 'from_progress_fields(stage, message, mcp_task_id)', params: 'String, Option<String>, Option<String>', returns: 'Self', desc: 'JNI 桥字符串字段构造（其余默认，:93）' },
      { name: 'from_progress_map(raw)', params: '&Map<String, Value>', returns: 'Option<Self>', desc: 'enriched map 反序列化（非法 None，:152）' },
      { name: 'to_notify_map()', params: '无', returns: 'Map<String, Value>', desc: '序列化为送达 DA 的 notify map' },
    ],
    examplesTitle: '详解',
    examples: [
      {
        exId: 'tief-detail',
        text: 'to_input_event_with_formatter 详解（:214-271）：把 payload 转成合成进度 InputEvent——\n**① query 文本**：formatter.format(payload)（None 回退 build_synthetic_user_query——SYNTHETIC_USER_QUERY_PREFIX "MCP 异步任务进度通知：" + 字段拼接）；\n**② metadata 打标**（InFlightDelegationKeys 系列键，供事件路由识别）：mcp_async_task_progress=true（事件身份）、progress_stage（执行器分支判定）、mcp_task_id / correlation_id / tool_name / a2a_task_id / sa_session_id（条件带）；\n**③ 全量随行**：mcp_async_task_payload 键放 to_notify_map() 完整载荷（下游 DA 侧展示与 holder 兜底回捞用）。\n\n下游配套读法：is_mcp_async_task_progress_input / is_mcp_async_task_progress_task（身份判定）、read_progress_stage（阶段）、read_progress_payload / read_mcp_task_id（载荷与任务号读取）。',
        links: { InFlightDelegationKeys: 'type-in-flight-delegation-keys' },
        code: 'pub fn to_input_event_with_formatter(\n    payload: &Self,\n    query_formatter: Option<&dyn McpAsyncTaskProgressQueryFormatter>,\n) -> InputEvent {\n    let query = match query_formatter {\n        Some(f) => f.format(payload),\n        None => Self::build_synthetic_user_query(Some(payload)),\n        // SYNTHETIC_USER_QUERY_PREFIX "MCP 异步任务进度通知：" + 字段拼接\n    };\n    let mut event = InputEvent::from_text(&query);\n    let mut map = Map::new();\n    // ② metadata 打标\n    map.insert(METADATA_EVENT_MCP_ASYNC_TASK_PROGRESS, Value::Bool(true));\n    map.insert(METADATA_EVENT_PROGRESS_STAGE, Value::String(payload.stage.clone()));\n    if let Some(v) = &payload.mcp_task_id {\n        map.insert(METADATA_EVENT_MCP_TASK_ID, Value::String(v.clone()));\n    }\n    if let Some(v) = &payload.correlation_id {\n        map.insert(METADATA_EVENT_CORRELATION_ID, Value::String(v.clone()));\n    }\n    if let Some(v) = &payload.tool_name {\n        map.insert(METADATA_EVENT_TOOL_NAME, Value::String(v.clone()));\n    }\n    if let Some(v) = &payload.a2a_task_id {\n        map.insert(METADATA_EVENT_A2A_TASK_ID, Value::String(v.clone()));\n    }\n    if let Some(v) = &payload.sa_session_id {\n        map.insert(METADATA_EVENT_SA_SESSION_ID, Value::String(v.clone()));\n    }\n    // ③ 全量随行\n    map.insert(METADATA_EVENT_MCP_ASYNC_TASK_PAYLOAD, Value::Object(payload.to_notify_map()));\n    event.base.metadata = Some(Value::Object(map));\n    event\n}',
      },
      {
        exId: 'pdp-2',
        text: '**字段下游作用（react 执行器消费）**\n字段经 metadata（InFlightDelegationKeys 系列键）+ mcp_async_task_payload 键全量随行（to_notify_map），在 DA 侧 react_task_executor 被消费：\nstage → progress_stage 键：执行器分支判定（mcp_async_progress 分支 bind 进 rrc），input_required 走输入回填、终态走 settle 收口；\nmcp_task_id → ① read_progress_payload 取不到时按它从 McpAsyncTaskProgressHolder::peek 回捞完整 payload；② is_mcp_async_handoff_background_task 判定（MCP handoff 派生的后台轮只发 UI、槽由 MCP 进度 settle）；③ mark_mcp_progress_terminal_if_needed 标任务终态；\ncorrelation_id → pending input 对齐（按 correlation 匹配用户答复回填）；\nsa_session_id → 回流宿主会话标识（进度/完成沿 A2A 回 SA 时定位宿主）；\na2a_task_id → read_deferred_a2a_task_id：settle_deferred_a2a_handoff 按当前 A2A 任务号把 react 结果 settle 回 deferred 槽（完成沿正确流回 SA）；\nsource_agent / requested_schema / pending_user_choice → to_notify_map 随行，DA 侧展示（来源 agent、表单 schema、是否等用户选择）。\n\n消费链代码详解见 ReActTaskExecutor 页。',
        links: { McpAsyncTaskProgressHolder: 'type-mcp-async-task-progress-holder', InFlightDelegationKeys: 'type-in-flight-delegation-keys', react_task_executor: { id: 'type-react-task-executor', ex: 'rte-mcp-consume' }, ReActTaskExecutor: 'type-react-task-executor' },
      },
    ],
  },

{
    id: 'type-mcp-progress-event-publisher',
    module: '内部类',
    name: 'McpAsyncTaskProgressEventPublisher（委派进度事件发布器）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/duplexagent/async_tasks/progress/mcp_async_task_progress_event_publisher.rs:26',
    summary: '委派进度合成事件发布：working 跳过策略 → holder 捕获 → input_required latch → 格式化器解析 → controller 发合成 InputEvent 到 DA 委派会话。',
    detail: '委派 MCP 异步任务进度的合成事件发布器（单元结构体关联函数）。入参直接是 `&dyn DuplexControllerApi`（调用方已解析）。发布流程 ①-⑥ 见下方详解。',
    detailLinks: { McpAsyncTaskContext: 'type-mcp-async-task-context', DuplexControllerApi: 'type-duplex-controller-api', McpAsyncTaskProgressPayload: 'type-mcp-async-task-progress-payload', publish_mcp_async_task_progress: { id: 'type-duplex-controller-api', method: 'publish_mcp_async_task_progress(session, payload, query_formatter)' } },
    request: [],
    response: [],
    methods: [
      { name: 'publish(controller, delegate_session, payload)', params: '&dyn DuplexControllerApi, &Arc<TaskScopedAgentSessionApi>, &McpAsyncTaskProgressPayload', paramsLinks: { DuplexControllerApi: 'type-duplex-controller-api', TaskScopedAgentSessionApi: 'type-task-scoped-agent-session-api', McpAsyncTaskProgressPayload: 'type-mcp-async-task-progress-payload' }, returns: '()', desc: '唯一公开入口：跳过策略 → 捕获 → latch → 格式化器 → 合成事件发布（:26）' },
    ],
    examplesTitle: '详解',
    examples: [
      {
        exId: 'pvp-1',
        text: '**① working 跳过策略**\npayload.stage == working 且宿主 policy.ignores_working_progress() → 整轮跳过（不 capture / latch / publish）。',
        code: 'if RemoteDelegationProgressPayload::STAGE_WORKING.eq_ignore_ascii_case(payload.stage()) {\n    let skip = controller.host_agent()\n        .and_then(|h| h.background_completion_policy())\n        .map(|policy| policy.ignores_working_progress())\n        .unwrap_or(false);\n    if skip {\n        log::info!("[MCP-TASK-PROGRESS-DA] skipped working progress (ignore_working_progress)");\n        return;\n    }\n}',
      },
      {
        exId: 'pvp-2',
        text: '**② 进度捕获**\nMcpAsyncTaskProgressHolder::capture(payload)：进度捕获进持有器（resume / 展示用）。',
        links: { McpAsyncTaskProgressHolder: 'type-mcp-async-task-progress-holder' },
        code: 'McpAsyncTaskProgressHolder::capture(payload);',
      },
      {
        exId: 'pvp-3',
        text: '**③ delivery latch**\npayload.is_input_required() → 注册 delivery latch（等用户输入回填的闸）。',
        code: 'if payload.is_input_required() {\n    latch::register(payload.mcp_task_id(), payload.stage());\n}',
      },
      {
        exId: 'pvp-4',
        text: '**④ 格式化器解析**\ncontroller.host_agent → get_progress_query_formatter_source → resolve_mcp_formatter（无宿主回退 Default 等价格式化器）。',
        code: 'let host_arc = controller.host_agent();\nlet source = host_arc\n    .as_deref()\n    .and_then(|host| host.get_progress_query_formatter_source());\nlet query_formatter = resolve_mcp_formatter(source);',
      },
      {
        exId: 'pvp-5',
        text: '**⑤ 合成事件入队**\ncontroller.publish_mcp_async_task_progress(delegate_session, payload, formatter)：经 duplex controller API 发合成进度 InputEvent 到 DA 委派会话。',
        links: { publish_mcp_async_task_progress: { id: 'type-duplex-controller-api', method: 'publish_mcp_async_task_progress(session, payload, query_formatter)' } },
        code: 'controller.publish_mcp_async_task_progress(delegate_session, payload, Some(query_formatter));',
      },
      {
        exId: 'pvp-6',
        text: '**⑥ 日志**\n[MCP-TASK-PROGRESS-DA] published stage=… mcpTaskId=… delegateSessionId=…。',
        code: 'log::info!(\n    "[MCP-TASK-PROGRESS-DA] published stage={}, mcpTaskId={}, delegateSessionId={}",\n    payload.stage(),\n    payload.mcp_task_id().unwrap_or("?"),\n    delegate_session.session_id()\n);',
      },
    ],
    java: {
      name: 'McpAsyncTaskProgressEventPublisher（final class，静态方法）',
      location: 'publish_delegated_progress 末步（report_progress 委派路径）',
      def: 'openjiuwen_extension/.../duplexagent/async/progress/McpAsyncTaskProgressEventPublisher.java',
      note: '差异：Java 入参 Controller + instanceof 下转（非 duplex 记 warn no-op）；rust 入参直接 &dyn DuplexControllerApi；null guard 由引用类型折叠。',
    },
  },

{
    id: 'type-mcp-async-task-runner',
    module: '内部类',
    name: 'McpAsyncTaskRunner（异步 MCP 任务轮询器）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/duplexagent/async_tasks/runner/mcp_async_task_runner.rs:92',
    summary: '后台 MCP 任务生命周期驱动：poll_until_terminal 主轮询（get_task 轮询 + input_required 处理 + 终态收口），由 AsyncMcpTool tokio::spawn 承载。',
    detail: '异步 MCP 任务的背景生命周期驱动。调用方（AsyncMcpTool 第⑥步）tokio::spawn 本循环后立即返回占位信封——runner 不阻塞请求线程。\n\n'
      + '唯一公开入口 poll_until_terminal（:92）的循环结构：\n'
      + '1. 主轮询：按 task.poll_interval_ms 周期 get_task（NO_TIMEOUT）；working 首次进度发布前校验（:132）、主循环轮询（:156）；\n'
      + '2. input_required 处理链（handle_input_required，:183-356）：has_outstanding_elicitation 判定 → build_elicit_request 生成提问表单 → 登记 McpPendingInputRegistry + publish_input_required_notification 发布进度 → await_input_content 等答复（watch channel + 周期终态检查 + MIN_POLL_MS tick 三路 select 竞争 deadline）→ input_responses_for_elicit_result 回填 → submit_task_result（tasks/update）；\n'
      + '3. 终态收口（on_terminal，:499）：仅 status == Completed 走 fetch_final_result——call_tool_result_is_error → ctx.fail，否则 extract_result_text → ctx.complete（最后一轮 LLM + SSE 发布）；failed / cancelled 直接 ctx.fail；\n'
      + '4. finally unregister：循环退出后由 spawner 调 ctx.unregister()（见 AsyncMcpTool 第⑥步）。\n\n'
      + '取消语义：ctx.cancel() → JoinHandle::abort()（spawner 经 bind_executor_thread 存的 handle）；中断以 JoinHandle::abort 形式呈现（不在循环内观察）。\n\n'
      + '超时与睡眠：deadline = tokio::time::Instant（NO_TIMEOUT 折叠为 None）；sleep = tokio::time::sleep。',
    detailLinks: { AsyncMcpTool: 'type-async-mcp-tool', McpAsyncTaskContext: 'type-mcp-async-task-context', McpTaskClientCapabilities: 'type-mcp-task-client-capabilities', McpPendingInputRegistry: 'type-mcp-pending-input-registry', McpTaskRpcSteps: 'type-mcp-task-rpc-steps', McpTaskState: 'type-mcp-task-state' },
    request: [],
    response: [],
    methodsTitle: '公开入口（1）',
    methods: [
      { name: 'poll_until_terminal(mcp_client, initial_task, ctx, timeout_seconds)', params: '&dyn McpTaskClientCapabilities, McpTaskState, Arc<McpAsyncTaskContext>, f32', paramsLinks: { McpTaskClientCapabilities: 'type-mcp-task-client-capabilities', McpTaskState: 'type-mcp-task-state', McpAsyncTaskContext: 'type-mcp-async-task-context' }, returns: '()', desc: '主轮询循环：get_task 轮询 → input_required 处理 → 终态收口；错误映射 ctx.fail' },
    ],
    privateMethodsTitle: '内部辅助（13）',
    privateMethods: [
      { name: 'handle_input_required(mcp_client, task, ctx, deadline)', params: '&dyn McpTaskClientCapabilities, McpTaskState, &Arc<McpAsyncTaskContext>, Option<Instant>', paramsLinks: { McpTaskClientCapabilities: 'type-mcp-task-client-capabilities', McpTaskState: 'type-mcp-task-state', McpAsyncTaskContext: 'type-mcp-async-task-context' }, returns: 'Result<McpTaskState, BaseError>', returnsLinks: { McpTaskState: 'type-mcp-task-state' }, desc: 'input_required 处理链：elicitation 表单生成 + 登记 + 等答复 + 回填 tasks/update，返回更新后状态（:183）' },
      { name: 'await_input_content(mcp_client, mcp_task_id, correlation_id, response_rx, timeout_ms)', params: '&dyn McpTaskClientCapabilities, &str, &str, watch::Receiver<Option<Value>>, u64', paramsLinks: { McpTaskClientCapabilities: 'type-mcp-task-client-capabilities' }, returns: 'Result<Option<Value>, BaseError>', desc: '等用户答复：watch channel + 周期终态检查 + MIN_POLL_MS tick 三路 select 竞争 deadline（:356）' },
      { name: 'publish_input_required_notification(ctx, mcp_task_id, correlation_id, tool_name, elicit_request)', params: '&Arc<McpAsyncTaskContext>, &str, &str, &str, &ElicitFormRequest', paramsLinks: { McpAsyncTaskContext: 'type-mcp-async-task-context', ElicitFormRequest: { id: 'type-mcp-elicit-support', def: 'ElicitFormRequest' } }, returns: '()', desc: '发布 input_required 进度事件（:438）' },
      { name: 'should_publish_working_transition(task, working_progress_published)', params: '&McpTaskState, bool', paramsLinks: { McpTaskState: 'type-mcp-task-state' }, returns: 'bool', desc: '判定是否发布 working 过渡进度：status == Working 且未发布过（:467）' },
      { name: 'publish_working_notification(ctx, task)', nameLinks: { 'publish_working_notification(ctx, task)': { id: 'type-mcp-async-task-runner', ex: 'pwn-detail' } }, params: '&Arc<McpAsyncTaskContext>, &McpTaskState', paramsLinks: { McpAsyncTaskContext: 'type-mcp-async-task-context', McpTaskState: 'type-mcp-task-state' }, returns: '()', desc: '发布 working 进度（取 task.status_message，:481）——方法名可点跳下方详解' },
      { name: 'on_terminal(mcp_client, task, ctx)', params: '&dyn McpTaskClientCapabilities, McpTaskState, &Arc<McpAsyncTaskContext>', paramsLinks: { McpTaskClientCapabilities: 'type-mcp-task-client-capabilities', McpTaskState: 'type-mcp-task-state', McpAsyncTaskContext: 'type-mcp-async-task-context' }, returns: '()', desc: '终态收口：Completed → fetch_final_result → complete / fail；failed / cancelled 直接 ctx.fail（:499）' },
      { name: 'call_tool_result_is_error(result)', params: '&Value', returns: 'bool', desc: '终态结果判定：isError / is_error 为真（:570）' },
      { name: 'extract_result_text(result)', params: '&Value', returns: 'String', desc: '从 CallToolResult 提取文本：content 数组内 text 块拼接（:587）' },
      { name: 'sleep(poll_interval_ms)', params: 'u64', returns: 'Result<(), BaseError>', desc: '轮询间隔睡眠：max(MIN_POLL_MS) 防忙轮询（:609）' },
      { name: 'assert_not_timed_out(deadline, task_id)', params: 'Option<Instant>, &str', returns: 'Result<(), BaseError>', desc: '超时断言：过 deadline 返回错误（:618）' },
      { name: 'value_is_empty(value)', params: '&Value', returns: 'bool', desc: '值空判定：空对象 / Null / 空数组 / 空串（:635）' },
      { name: 'content_keys(content)', params: '&Value', returns: 'String', desc: '对象键列表（逗号连接），非对象返回 <non-object>——诊断用（:645）' },
      { name: 'new_correlation_id()', params: '无', returns: 'String', desc: 'UUID v4 相关标识（:655）' },
    ],
    examples: [
      {
        exId: 'pwn-detail',
        text: 'publish_working_notification 详解\n\n**实现展开（4 步）**\n1. 文案解析：task.status_message 非空则 trim 后用，否则兜底 "MCP task is in progress"；\n2. payload 组装：stage=working / mcp_task_id=task.task_id / tool_name=ctx.agent_id / message=文案；\n3. 日志：[ASYNC-MCP] taskId={} working transition；\n4. ctx.report_progress(payload)：委派模式（is_delegated_mode）走 publish_delegated_progress（A2A 通道回流），否则本地 session 发布。\n\n**调用链**：poll_until_terminal 主循环 → get_task 返回 Working 且 should_publish_working_transition 判真（status == Working 且本任务未发布过）→ 发布后置 working_progress_published=true——每个任务至多一次。',
        links: { should_publish_working_transition: { id: 'type-mcp-async-task-runner', method: 'should_publish_working_transition(task, working_progress_published)' }, report_progress: { id: 'type-mcp-async-task-context', method: 'report_progress(progress)' } },
        code: '// 实现（mcp_async_task_runner.rs:481-498）\nasync fn publish_working_notification(ctx: &Arc<McpAsyncTaskContext>, task: &McpTaskState) {\n    let message = task.status_message.as_deref().map(|m| m.trim())\n        .filter(|m| !m.is_empty()).map(|m| m.to_string())\n        .unwrap_or_else(|| "MCP task is in progress".to_string());\n    let mut payload = Map::new();\n    payload.insert("stage".into(), Value::String("working".into()));\n    payload.insert("mcp_task_id".into(), Value::String(task.task_id.clone()));\n    payload.insert("tool_name".into(), Value::String(ctx.agent_id().into()));\n    payload.insert("message".into(), Value::String(message));\n    log::info!("[ASYNC-MCP] taskId={} working transition", task.task_id);\n    ctx.report_progress(Value::Object(payload)).await;\n}\n\n// 调用点（主循环内，:136-139）\nif should_publish_working_transition(&task, working_progress_published) {\n    publish_working_notification(&ctx, &verified).await;\n    working_progress_published = true;\n}',
      },
    ],
    java: {
      name: 'McpAsyncTaskRunner（final class，静态方法）',
      location: 'AsyncMcpTool 第⑥步 spawn；ctx.cancel() 经 bind 的 handle abort',
      def: 'openjiuwen_extension/.../duplexagent/async/runner/McpAsyncTaskRunner.java',
      note: '并发映射：ExecutorService.execute → tokio::spawn；nanoTime deadline → Instant；Thread.sleep → tokio::sleep；CompletableFuture responseFuture → watch channel；InterruptedException → 无（abort 呈现）。',
    },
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
      + '3. 持有 controller / sink / prompt_config，驱动 task 轮询、进度发布与 deferred settle。',
    fresh: true,
    request: [],
    response: [],
    fields: [
      { name: 'agent_id', type: 'String', desc: 'agent 标识（构造时传的是 MCP 工具名 card.base.name，:84）' },
      { name: 'session', type: 'Option<Arc<TaskScopedAgentSessionApi>>', desc: '会话（None 时发布面 no-op，:88）', typeLinks: { TaskScopedAgentSessionApi: 'type-task-scoped-agent-session-api' } },
      { name: 'controller', type: 'Arc<DuplexController>', desc: 'duplex 控制器（:89）', typeLinks: { DuplexController: 'type-duplex-controller' } },
      { name: 'sink', type: 'Option<Arc<dyn McpAsyncTaskResultSink>>', desc: '结果发布通道（:90）', typeLinks: { McpAsyncTaskResultSink: 'type-mcp-async-task-result-sink' } },
      { name: 'prompt_config', type: 'McpAsyncTaskPromptConfig', desc: '提示词模板配置（:91）', typeLinks: { McpAsyncTaskPromptConfig: 'type-mcp-async-task-prompt-config' } },
      { name: 'task_id', type: 'Mutex<Option<String>>', desc: '异步 task id：占位 pending-N 先行，远端真实 id 到达后 rebind（:94）' },
      { name: 'cancelled', type: 'AtomicBool', desc: 'cancel 标记（工具体轮询 is_cancelled，:97）' },
      { name: 'executor_handle', type: 'Mutex<Option<JoinHandle<()>>>', desc: '后台任务 handle（cancel 时 abort，:100）' },
      { name: 'delegation_bridge', type: 'Mutex<Option<AsyncDelegationBridge>>', typeLinks: { AsyncDelegationBridge: 'type-async-delegation-bridge' }, desc: '委派桥（bind_delegation_bridge 接线，:101）' },
      { name: 'pending_input_correlation_id', type: 'Mutex<Option<String>>', desc: '待答 input 的相关标识（:102）' },
    ],
    methodsGroups: [
      {
        title: '构造与访问器（7）',
        rows: [
          { name: 'new(agent_id, session, controller, task_id, sink, prompt_config)', params: 'String, Option<Arc<TaskScopedAgentSessionApi>>, Arc<DuplexController>, Option<String>, Option<Arc<dyn McpAsyncTaskResultSink>>, Option<McpAsyncTaskPromptConfig>', paramsLinks: { TaskScopedAgentSessionApi: 'type-task-scoped-agent-session-api', DuplexController: 'type-duplex-controller', McpAsyncTaskResultSink: 'type-mcp-async-task-result-sink', McpAsyncTaskPromptConfig: 'type-mcp-async-task-prompt-config' }, returns: 'Arc<Self>', desc: '构造 + 注册 LIVE_CONTEXTS（task_id 非 None 即注册）+ acquire_async_session_hold（:110）' },
          { name: 'agent_id()', params: '无', returns: '&str', desc: '取 agent 标识（:148）' },
          { name: 'session()', params: '无', returns: 'Option<&Arc<TaskScopedAgentSessionApi>>', returnsLinks: { TaskScopedAgentSessionApi: 'type-task-scoped-agent-session-api' }, desc: '取会话（:151）' },
          { name: 'controller()', params: '无', returns: '&Arc<DuplexController>', returnsLinks: { DuplexController: 'type-duplex-controller' }, desc: '取控制器（:154）' },
          { name: 'sink()', params: '无', returns: 'Option<&Arc<dyn McpAsyncTaskResultSink>>', returnsLinks: { McpAsyncTaskResultSink: 'type-mcp-async-task-result-sink' }, desc: '取结果 sink（:157）' },
          { name: 'prompt_config()', params: '无', returns: '&McpAsyncTaskPromptConfig', returnsLinks: { McpAsyncTaskPromptConfig: 'type-mcp-async-task-prompt-config' }, desc: '取提示词配置（:160）' },
          { name: 'task_id()', params: '无', returns: 'Option<String>', desc: '取当前 task id（占位或真实，async 锁内取，:167）' },
        ],
      },
      {
        title: '任务 id 与注册（5）',
        rows: [
          { name: 'rebind_task_id(new_task_id)', params: 'Option<String>', returns: '()', desc: '换真实 task id：LIVE_CONTEXTS 原子迁移（旧键条件移除）+ 桥 mcp_task_id 回填（:176）' },
          { name: 'find_live_context(task_id)', params: 'Option<&str>', returns: 'Option<Arc<McpAsyncTaskContext>>', desc: '按 id 查 LIVE_CONTEXTS（静态，:283）' },
          { name: 'unregister()', params: '无', returns: '()', desc: '从 LIVE_CONTEXTS 摘除 + 释放 session hold（:388）' },
          { name: 'cancel_by_task_id(task_id)', params: 'Option<&str>', returns: 'bool', desc: '按 id 取消（静态，:378）' },
          { name: 'clear_live_contexts_for_tests()', params: '无', returns: '()', desc: '测试清理（:302）' },
        ],
      },
      {
        title: '委派桥（5）',
        rows: [
          { name: 'bind_delegation_bridge(bridge)', params: 'Option<AsyncDelegationBridge>', paramsLinks: { AsyncDelegationBridge: 'type-async-delegation-bridge' }, returns: '()', desc: '接线委派桥（None = 清除，:217）' },
          { name: 'refresh_delegation_a2a_task_id(a2a_task_id)', params: 'Option<String>', returns: '()', desc: '刷新桥的 a2a_task_id（afterToolCall 重指向，:232）' },
          { name: 'delegation_bridge()', params: '无', returns: 'Option<AsyncDelegationBridge>', returnsLinks: { AsyncDelegationBridge: 'type-async-delegation-bridge' }, desc: '取委派桥（:258）' },
          { name: 'is_delegated_mode()', params: '无', returns: 'bool', desc: 'sa 与 delegate 都非空为委派模式（:262）' },
          { name: 'has_live_delegated_task_for_a2a(a2a_task_id)', params: '&str', returns: 'bool', desc: '该 A2A 任务是否有存活委派任务（静态，:313）' },
        ],
      },
      {
        title: '取消与执行器（3）',
        rows: [
          { name: 'bind_executor_thread(handle)', params: 'JoinHandle<()>', returns: '()', desc: '存后台任务 handle（spawner 第⑥步调用，:344）' },
          { name: 'is_cancelled()', params: '无', returns: 'bool', desc: '取 cancelled 标记（:349）' },
          { name: 'cancel()', params: '无', returns: '()', desc: '置 cancelled + abort 后台任务 handle（:357）' },
        ],
      },
      {
        title: 'pending input（2）',
        rows: [
          { name: 'mark_pending_input_correlation(correlation_id)', params: 'Option<String>', returns: '()', desc: '登记待答 input 相关标识（:271）' },
          { name: 'pending_input_correlation_id()', params: '无', returns: 'Option<String>', desc: '取待答 input 相关标识（:275）' },
        ],
      },
      {
        title: '发布与生命周期（6）',
        rows: [
          { name: 'request_llm_round(prompt)', params: '&str', returns: 'Result<String, BaseError>', returnsLinks: { BaseError: 'type-base-error' }, desc: '发起一轮 LLM 补充（:460）' },
          { name: 'complete(final_result, pending_user_choice)', params: 'Option<&str>, Option<bool>', returns: '()', desc: '终态完成：发布完成事件 + 最后一轮 LLM + SSE（:525）' },
          { name: 'cancelled(reason)', params: 'Option<&str>', returns: '()', desc: '发布取消终态（默认文案 "MCP task cancelled"，:578）' },
          { name: 'failed(reason)', params: 'Option<&str>', returns: '()', desc: '发布失败终态（默认文案 "MCP task failed"，:622）' },
          { name: 'report_progress(progress)', nameLinks: { 'report_progress(progress)': { id: 'type-mcp-async-task-context', ex: 'rp-detail' } }, params: 'Value', returns: '()', desc: '发布进度：委派模式走 A2A 通道（:666）——方法名可点跳下方详解' },
          { name: 'fail(error)', params: 'Option<&BaseError>', paramsLinks: { BaseError: 'type-base-error' }, returns: '()', desc: '失败终态（错误消息解析后发 failed，:772）' },
        ],
      },
    ],
    privateMethodsTitle: '内部辅助（7）',
    privateMethods: [
      { name: 'acquire_async_session_hold(&self)', params: '无', returns: '()', desc: '构造时 pin 会话流引用（session 存在时 SessionStreamRefRegistry::acquire，:142）' },
      { name: 'release_async_session_hold(&self)', params: '无', returns: '()', desc: '释放会话流引用（unregister 内调用；无 session 直接返回，:409）' },
      { name: 'request_llm_round_internal(prompt, correlation_id)', params: '&str, &str', returns: 'Result<String, BaseError>', returnsLinks: { BaseError: 'type-base-error' }, desc: 'LLM 续轮的内部实现：无 session 不可跑，:466' },
      { name: 'publish_delegated_progress(raw_map)', params: 'Map<String, Value>', returns: '()', desc: '委派模式进度发布：经 A2A 通道回流（:680）' },
      { name: 'resolve_latest_a2a_task_id()', params: '无', returns: 'Option<String>', desc: '解析最新 a2a_task_id（桥 → 环境回退，:740）' },
      { name: 'drain_stream_for_answer(stream)', params: 'ParallelControllerStream', paramsLinks: { ParallelControllerStream: 'type-parallel-controller-stream' }, returns: 'Result<String, BaseError>', returnsLinks: { BaseError: 'type-base-error' }, desc: '流式收集 LLM 续轮答复（chunk 遍历 + completion_output 提取，:808）' },
      { name: 'extract_answer_text(chunk)', params: '&ControllerOutputChunk', paramsLinks: { ControllerOutputChunk: 'type-controller-output-chunk' }, returns: 'Option<String>', desc: '从输出 chunk 提取答复文本（:914）' },
    ],
    examples: [
      {
        exId: 'rp-detail',
        text: 'report_progress 详解（进度发布分流口，:666-676）\n\n**本地路径**：非委派模式 → 取 sink 与 session_id（任一缺失即静默跳过）→ sink.publish(session_id, progress)。\n\n**委派路径**（publish_delegated_progress，:680-738）：\n1. session / 委派桥任一缺失 → 静默跳过；\n2. enriched 复制原 map 后补默认键：sessionId=桥的 sa_session_id（putIfAbsent）、source_agent=桥的 remote_agent_id、a2a_task_id=resolve_latest_a2a_task_id、mcp_task_id=ctx.task_id；\n3. McpAsyncTaskProgressPayload::from_progress_map 解析——非法 payload（如 stage 缺失）记 warn 跳过；\n4. progress_publisher::publish(controller, session, payload) 沿 A2A 通道回流宿主。',
        links: { publish_delegated_progress: { id: 'type-mcp-async-task-context', method: 'publish_delegated_progress(raw_map)' }, resolve_latest_a2a_task_id: { id: 'type-mcp-async-task-context', method: 'resolve_latest_a2a_task_id()' }, progress_publisher: 'type-mcp-progress-event-publisher' },
        code: '// report_progress（:666-676）\npub async fn report_progress(self: &Arc<Self>, progress: Value) {\n    if self.is_delegated_mode().await {\n        if let Value::Object(raw_map) = progress {\n            self.publish_delegated_progress(raw_map).await;\n        }\n        return;\n    }\n    let Some(sink) = &self.sink else { return };\n    let Some(session_id) = self.session.as_ref().map(|s| s.session_id()) else {\n        return;\n    };\n    sink.publish(session_id, progress);\n}\n\n// publish_delegated_progress（:680-738 简化）\nasync fn publish_delegated_progress(self: &Arc<Self>, raw_map: Map<String, Value>) {\n    let Some(session) = self.session.as_ref() else { return };\n    let bridge = self.delegation_bridge().await;\n    let Some(bridge) = bridge.as_ref() else { return };\n    let mut enriched = raw_map.clone();\n    // putIfAbsent：sessionId=桥的 sa_session_id；source_agent=桥的 remote_agent_id\n    if !enriched.contains_key("sessionId") {\n        enriched.insert("sessionId".into(), bridge.sa_session_id.clone().map(Value::String).unwrap_or(Value::Null));\n    }\n    if !enriched.contains_key("source_agent") {\n        enriched.insert("source_agent".into(), bridge.remote_agent_id.clone().map(Value::String).unwrap_or(Value::Null));\n    }\n    if let Some(a2a) = self.resolve_latest_a2a_task_id().await {\n        enriched.insert("a2a_task_id".into(), Value::String(a2a));\n    }\n    if !enriched.contains_key("mcp_task_id") {\n        enriched.insert("mcp_task_id".into(), self.task_id().await.map(Value::String).unwrap_or(Value::Null));\n    }\n    let Some(payload) = McpAsyncTaskProgressPayload::from_progress_map(&enriched) else {\n        log::warn!("[MCP-ASYNC-TASK] skip delegated progress publish: invalid payload");\n        return;\n    };\n    progress_publisher::publish(self.controller.as_ref() as &dyn DuplexControllerApi, session, &payload);\n}',
      },
    ],
  },



{
    id: 'issue-mcp-result-return-gap',
    module: '问题点',
    name: 'MCP 异步结果回流的空窗：迟到终态可能回不到 SA',
    method: '问题',
    path: 'AsyncMcpTool → McpAsyncTaskContext → McpAsyncTaskProgressEventPublisher → DuplexController → ReActTaskExecutor（+ DeferredA2aHandoffSettle）',
    summary: '结果回 SA 的唯一载体是「还开着的 A2A task」；task 关闭（短任务完成 / barge 断流 / 非 task 模式）后终态 settle 落空打 warn，SA 侧无自主通道（Java 亦同，仅 gated 形态有条件 sticky）。',
    hot: true,
    noIo: true,
    detail: '链路梳理（正常路径）：\n'
      + '① AsyncMcpTool ⑦ delegated 分支：register(a2a_task_id) 开槽，返回占位信封，A2A task 挂起等结果；\n'
      + '② McpAsyncTaskContext.report_progress → publish_delegated_progress：进度 enriched map 打标（sessionId / source_agent / a2a_task_id / mcp_task_id）；\n'
      + '③ McpAsyncTaskProgressEventPublisher.publish：合成进度 InputEvent 入队（working 跳过策略 / holder 捕获 / latch / 格式化器）；\n'
      + '④ DuplexController.publish_mcp_async_task_progress：to_input_event_with_formatter 构造事件 + sync_publish 同步入队；\n'
      + '⑤ ReActTaskExecutor（后台轮）：读标路由 → holder 兜底回捞 → settle_deferred_a2a_handoff → complete(槽)；\n'
      + '⑥ 挂起的 A2A handler 被唤醒 → 终态沿「打开中的 A2A task」回 SA。\n\n'
      + '问题一（核心）：结果回 SA 的唯一载体 = 还开着的 A2A task 的 handler。complete 只按单一 a2a_task_id 兑现一个槽，槽在 handler 退出时即摘除（await_result 摘槽）。task 一旦关闭——短任务正常完成、barge 打断（SA 侧流断 → DA handler tx.send 失败退出；同 agent barge 不显式 cancelTask，跨 agent 才 cancel）、超时、SA 断流——终态 settle 就落空：complete 返回 false + warn "No deferred A2A handoff settle pending"，结果只经 DA session 流 reopen 到前端 UI，SA（system agent）收不到。\n\n分层补充：这条「打开的 task」实体是 streamable-HTTP 的流式响应（事件体按 SSE 格式写），由两侧 A2A transport 持有，不是 react 轮持有；SA 侧的等待在 A2A 客户端层（awaitStreamingDoneOrGetTask 的 sa wait——占位只是中间 artifact、不释放等待），DA 侧的等待在 handler 挂槽——两端是同一连接的两面。\n\n'
      + '问题二（实景复现）：T1 = "用 media 打开 qq 音乐"（ui_agent 长任务）→ task A 挂起 + 会话标 pending（MediaMcpAsyncHandoffState）；T2 = "播放周杰伦"（短任务）→ task A 流被取代，但 T2 轮被 MediaTextClosingNotifySaMsgRail 强制 handoff（pending 在）→ task B 保持打开 → T1 终态 complete(B) → 结果随 task B 流回 SA。真正空窗只在 handler 死亡的边界：600s 超时 / SA 断流 / 跨 agent 显式 cancel / pending 缺失——届时 complete 落空 warn，SA 拿不到（Java/rust 的 DeferredA2aHandoffSettle 落空行为 1:1 一致；Java 的防关闭 rail 在 media-agent-service，rust 侧等价物待确认）。\n\n'
      + '问题三（非 task 模式）：message/send 下 taskId = null → withDeferredA2aTaskId 不 stamp、hasPending(null) = false → handler "da skip await (no pending slot)"，deferred 机制整体停用——迟到结果没有任何 A2A 载体。\n\n'
      + '问题四（防关闭不对称）：Java demo（media-agent-service）有会话级 pending 状态 + MediaTextClosingNotifySaMsgRail，后续轮强制 handoff、结果随当前流回 SA；另有 StickyGatedResumeScheduler（后台 Job 自主续跑，gated-tool 链路专属、有条件触发）。rust 侧目前只有用户驱动的 resume hint——上述防关闭 rail 与自主调度器的等价物待确认，"T3 永不来的话 SA 拿不到结果" 在 rust 无保障。\n\n'
      + '候选修复落点：① 会话级 deferred——把 deferred 语义从「本 A2A task」扩展到「本委派会话」：会话内仍有 in-flight MCP 任务时 task 不关闭，或以 session/context 为槽键替代 taskId 键；② SA 侧无条件自主探测调度器（StickyGatedResumeScheduler 的泛化镜像：对挂起任务轮询，不依赖 gated 形态）；③ 非 task 模式以 messageId/contextId 为槽键启用 deferred。',
    detailLinks: { AsyncMcpTool: 'type-async-mcp-tool', McpAsyncTaskContext: 'type-mcp-async-task-context', McpAsyncTaskProgressEventPublisher: 'type-mcp-progress-event-publisher', DuplexController: 'type-duplex-controller', ReActTaskExecutor: 'type-react-task-executor', DeferredA2aHandoffSettle: 'type-deferred-a2a-handoff-settle', AsyncDelegationBridge: 'type-async-delegation-bridge' },
    request: [],
    response: [],
    examplesTitle: '结果形成 InputEvent 与三场景时序',
    examples: [
      {
        exId: 'gap-chain',
        text: '后台结果如何形成 InputEvent 并传回 SA（链路图）：\n'
          + '① 后台 runner（AsyncMcpTool ⑥ spawn 的 poll_until_terminal）轮询到终态 → ctx.complete / fail；\n'
          + '② McpAsyncTaskContext.report_progress → publish_delegated_progress：进度 enriched map 打标（sessionId / source_agent / a2a_task_id / mcp_task_id）；\n'
          + '③ McpAsyncTaskProgressEventPublisher.publish：跳过策略 → holder 捕获 → latch → 格式化器 → controller.publish_mcp_async_task_progress；\n'
          + '④ DuplexController：to_input_event_with_formatter 构造合成 InputEvent（query 文本 = formatter / build_synthetic_user_query；metadata 按 InFlightDelegationKeys 打标）→ sync_publish 入 DA 自己的事件队列——事件不出进程、不直接传给 SA；\n'
          + '⑤ 事件队列驱动 DA 内部一轮后台 react 轮（ReActTaskExecutor）：合成 query 作为本轮任务输入过 DA 的 LLM（读标 bind 进本轮 rrc 供模型/rail 可见，rail 引导 speak / notify_sa_msg）→ force-finish；本轮是否 commit 进 DA 对话历史由 resolve_merge_shared_session_history 决定（终态 continue_react 轮 merge、进度轮隔离）——SA 看到的只是这轮的产物，不是事件本身；\n'
          + '⑥ settle_deferred_a2a_handoff → complete(槽) → DA handler 醒来发终态 → SA 侧后台消费这条开着的流：SA 的 rail 按工具结果形态判定「后台完成」→ BackgroundDelegationEventPublisher 把 payload 包成合成 InputEvent 注入 SA 自己的 controller → SA 起一轮后台 react 播报（占位 mid-stream 即回，SA 轮不阻塞；连接由两侧 transport 持有）。',
        links: { AsyncMcpTool: 'type-async-mcp-tool', McpAsyncTaskContext: 'type-mcp-async-task-context', McpAsyncTaskProgressEventPublisher: 'type-mcp-progress-event-publisher', DuplexController: 'type-duplex-controller', ReActTaskExecutor: 'type-react-task-executor', DeferredA2aHandoffSettle: 'type-deferred-a2a-handoff-settle' },
        code: 'SA                    DA(media)                      后台/MCP\n |── T1 tasks/send ────→|\n |                      |── ui_agent tools/call ──→ MCP 后台任务启动\n |←── 占位(进度经A2A) ────|  [A2A handler 挂起 await 槽]\n |  [SA 轮继续/结束]       |←───── 终态到达 ────────┘\n |                      |  ②report_progress → ③Publisher.publish\n |                      |  ④合成 InputEvent → sync_publish 入队\n |                      |  ⑤后台 react 轮: speak + notify_sa_msg\n |                      |  ⑥settle → complete(槽)\n |←── 终态(沿打开的 task) ──|  [handler 醒来 → 终态沿 A2A 响应回 SA]\n |  ⑦A2A 客户端后台消费这条开着的流\n |  ⑧工具结果合并 → SA rail 判定后台完成形态\n |  ⑨BackgroundDelegationEventPublisher 包成合成 InputEvent\n |    （SA 自己的 controller + BackgroundCompletionQueryFormatter\n |      → synthetic U*）\n |  ⑩SA 起后台 react 轮 → LLM 播报 → DelegationResultNotebook 持久化',
      },
      {
        exId: 'gap-layers',
        text: '槽与 transport 的关系（两层通道，handler 是桥）：\n'
          + '槽（watch：a2a_task_id → Sender<Option<Value>>）= 纯内存 promise，不感知网络——后台结果 complete(槽) 唤醒等待方；\n'
          + 'transport（mpsc 队列 + HTTP 响应写任务）= 输出通道——handler 写终态事件，响应体没写完连接就保持打开；\n'
          + '两者没有直接关系：handler 睡在槽的 watch receiver 上，醒来后把结果写进通往 transport 的 mpsc。连接开着不是槽挂着的——是 handler 还没写终态；真正在等的是 handler，handler 等的载体是槽。生命周期都锚在 handler 上：handler 退出（超时/断流/tx 失败）→ transport 收尾关连接、槽被摘除。',
        code: 'PENDING 槽（watch: a2a_task_id → Sender<Option<Value>>）  ← 纯内存 promise，不感知网络\n        │  complete(槽) → watch send → 唤醒\n        ▼\nDA handler 协程（settle_duplex_stream_end 的 await 循环）  ← 唯一的中间人\n        │  tx.send(StreamResponse) → 入 mpsc 队列（容量 8）\n        ▼\ntransport 写任务（rx 端）\n        │  序列化成 SSE 事件\n        ▼\nstreamable-HTTP 响应体（没写完 → 连接保持打开）\n\n// 两条独立通道：watch（后台结果→handler，进程内 promise）\n//              mpsc（handler→HTTP 响应体，进程内队列）\n// 类比：连接是没封口的管子，handler 是握管口等货的人，槽是他手里的对讲机',
      },
      {
        exId: 'gap-s2',
        text: '**场景 2：T1 的结果在用户第二个 query T2 之前回来（✅ 正常送达）**\n'
          + '占位（“任务已提交后台执行”）是 mid-stream artifact，SA 轮拿它继续并结束、不阻塞。DA handler 保持 task A 的 streamable-HTTP 流式响应打开挂槽（连接由两侧 transport 持有，与 react 轮无关）。后台结果 settle complete(A) → DA 发终态 → SA 侧后台消费 + rail 判定 → 合成 InputEvent → SA 后台 react 轮播报。不需要 T2。',
        code: 'SA                    DA(media)                     后台/MCP\n |── T1 task A ────────→|── ui_agent ──→ MCP 后台任务\n |←── 占位 ──────────────|  [handler A 挂槽A]\n |  [SA 轮继续/结束]       |←───── 终态到达 ──────┘\n |                      |  ②report_progress → ③Publisher.publish\n |                      |  ④合成 InputEvent → sync_publish 入队\n |                      |  ⑤后台 react 轮: speak + notify_sa_msg\n |                      |  ⑥settle → complete(槽A)\n |←── 终态(沿 task A) ───|  [handler A 醒来 → 终态沿 A2A 响应回 SA]\n |  ⑦A2A 客户端后台消费 ⑧合并→rail 判定后台完成形态\n |  ⑨BackgroundDelegationEventPublisher 包合成 InputEvent(synthetic U*)\n |  ⑩SA 后台 react 轮 → LLM 播报 → 持久化 ✅\n |  （用户第二个 query T2 尚未发出）',
      },
      {
        exId: 'gap-s1',
        text: '**场景 1：T1 的结果在 T2 执行过程中回来（✅ 经重指向走 task B）**\n'
          + 'T1 占位 handoff 时在会话上标了 pending（MediaMcpAsyncHandoffState：pending + mcp_task_id）；T2 到来 → task A 的流被取代/断开（handler A 的 tx.send 失败退出、槽 A 摘除），但 T2 轮模型收尾时被 MediaTextClosingNotifySaMsgRail 拦截：会话 pending 在 → 自动补调 notify_sa_msg + force-finish(handoff) → task B 不发终态、handler B 挂槽保持打开。T1 终态到达 → 后台轮 settle → complete(B) → 结果沿 task B 的响应回 SA——即 "barge / multi-window routing follows this stream"，靠的是会话级 pending 让后续轮强制 handoff。',
        code: 'SA                    DA(media)                     后台/MCP\n |── T1 task A ────────→|── ui_agent ──→ MCP 后台任务\n |←── 占位 ──────────────|  [会话标 pending, handler A 挂槽A]\n |── T2 task B ────────→|  播放(短任务)\n |  [task A 流断, handler A 退]|  模型收尾 → MediaTextClosingNotifySaMsgRail 拦截\n |                      |  pending 在 → 补 notify_sa_msg + force-finish(handoff)\n |←── 占位(handoff) ──────|  [handler B 挂槽B]\n |                      |←───── T1 终态到达 ──────┘\n |                      |  ②report_progress → ③Publisher.publish\n |                      |  ④合成 InputEvent → sync_publish 入队\n |                      |  ⑤后台 react 轮: speak + notify_sa_msg\n |                      |  ⑥settle → complete(槽B)\n |←── T1 结果(沿 task B) ─|  [handler B 醒来 → 终态沿 A2A 响应回 SA]\n |  ⑦后台消费 ⑧合并→rail 判定 ⑨包合成 InputEvent(synthetic U*)\n |  ⑩SA 后台 react 轮 → LLM 播报 → 持久化 ✅ 结果随当前流回来',
      },
      {
        exId: 'gap-s3',
        text: '**场景 3：handler B 提前死亡时的空窗（⚠️ 边界场景——demo 接线下基本不发生）**\n'
          + '在 demo 接线（Java media-agent-service）下，这个场景基本不发生：会话 pending 状态在 → T2 轮被 MediaTextClosingNotifySaMsgRail 强制 handoff → task B 保持打开挂槽 → T1 终态 settle complete(B) → 结果沿 task B 回 SA（即场景 1 的机制）。真正的空窗只在 handler B 提前死亡时：① 600s 超时；② SA 断流；③ 跨 agent barge 的显式 cancelRemoteTask；④ pending 标记缺失（markPending 未走）。此时 complete(桥里存的 A 或 B) 落空 → warn "No deferred A2A handoff settle pending"，结果只经 DA session 流 reopen 到前端 UI，SA 拿不到 MCP 终态正文——除非用户再发 query 触发 resume。rust 侧的等价 rail 待确认。',
        code: '// demo 接线（pending 状态在）下 T2 轮被 rail 强制 handoff——不会走到这里\n// 空窗只在 handler B 提前死亡时：\nSA                    DA(media)                     后台/MCP\n |── T1 task A ────────→|── ui_agent ──→ MCP 后台任务\n |←── 占位 ──────────────|  [pending 标, handler A 挂槽A]\n |── T2 task B ────────→|  播放(短任务)\n |  ✗ handler B 死亡：超时600s / SA断流 / 跨agent cancel / pending缺失\n |                      |←───── T1 终态迟到 ─────┘\n |                      |  ②report_progress → ③Publisher.publish\n |                      |  ④合成 InputEvent → sync_publish 入队\n |                      |  ⑤后台 react 轮: speak + notify_sa_msg\n |                      |  ⑥settle → complete(A/B) ✗ 槽已死\n |                      |  warn: No deferred A2A handoff settle pending\n |  ✗ ⑦-⑩ 链断：A2A 流已关、无终态可收 |  reopen session 流 → 仅 UI 可见\n |  （无 T3 = 无 resume，SA 收不到 MCP 终态）',
      },
    ],
  },

{
    id: 'qa-resume-hint-model-view',
    module: '问题点',
    name: 'resume hint 注入后的模型视角',
    method: '问答',
    path: 'McpInputRespRail::before_model_call 注入 resume hint 的语境',
    summary: 'system hint 追加在本次模型调用 messages 末尾：原有 system 不删、不进历史、只对下一次调用可见。',
    highlight: true,
    detail: '问题：McpInputRespRail 注入 resume hint 时 inputs.messages.push({role:"system", content:hint})——原有的 system 被删了吗？追加在哪？与原始上下文（SUATAUATA）的关系是什么？\n\n'
      + '答 1（原有 system 没删）：rail 是 push 追加。调用前 finalize_model_call_inputs 已组装 messages——build_system_messages 生成的原始 system prompt 在头部，后面接对话历史窗口；rail 只往末尾再塞一条，前面所有消息原封不动。\n\n'
      + '答 2（出现在哪）：本次模型调用的 messages 数组末尾（历史之后、模型生成之前）。实际请求取 resolve_body_inputs 优先读 rail 改过的 ctx.inputs.messages，所以模型看到的是：\n'
      + '[S 原始 system prompt,  U, A, T, U, A, …(历史),  S resume hint(新加的)]\n'
      + '↑ 头部，不变                                    ↑ 尾部，本次追加\n'
      + 'OpenAI 兼容 API 允许多条 system，多条都作为指令生效。\n\n'
      + '答 3（与原始上下文 SUATAUATA 的关系）：SUATAUATA（System-User-Assistant-Tool-User-Assistant…）就是 messages 数组的角色序列，注入后末尾多一条 S（…U, A, T → S(hint) → 模型生成）。hint 不 commit 进 ModelContext 对话历史，只活在本次调用的 ctx.inputs（stash_inputs → apply_pending_inputs 回写通道），下一次调用重新组装、不残留。守卫保证只注入一次：llm_iteration==1（每链首轮）+ MCP_RESUME_HINT_INJECTED flag（防同迭代重入重复注入）+ 该 session 恰 1 条挂起（0 条无意义、多条歧义）。',
    detailLinks: { McpInputRespRail: 'type-mcp-input-resp-rail', McpInputRespJsonUtil: 'type-mcp-input-resp-json-util', build_example_content_json: { id: 'type-mcp-input-resp-json-util', method: 'build_example_content_json' } },
    request: [],
    response: [],
    example: '[S 原始 system prompt,  U, A, T, U, A, …(历史),  S resume hint(新加的)]\n↑ 头部，不变                                    ↑ 尾部，本次追加\n\n// 角色序列（SUATAUATA）：…U, A, T → S(hint) → 模型生成\n// hint 不 commit 历史，只对下一次调用可见；守卫：每链一次 + 恰 1 条挂起',
  },
{
    id: 'type-rmcp-tool-execution',
    module: '三方库类型',
    name: 'ToolExecution / TaskSupport（rmcp 三方库类型）',
    method: '类型',
    path: 'rmcp-1.8.0/src/model/tool.rs:71（~/.cargo/registry，三方 crate，非本仓代码）',
    summary: 'rmcp 对 MCP 协议 execution.taskSupport 的建模：ToolExecution 结构体 + TaskSupport 枚举（serde 反序列化产物）。',
    detail: '三方库 rmcp（MCP 协议 Rust SDK）对协议属性 execution.taskSupport 的建模——本仓不定义，只在 StdioMcpClient 的 list_tools 链路里 import 使用（use rmcp::model::{TaskSupport, Tool}）。\n\n'
      + '协议层（MCP spec，Tool-Level Negotiation）：服务器在 tools/list 响应的 Tool 对象里声明 execution: { taskSupport: "required" | "optional" | "forbidden" }（字符串枚举，未声明按 forbidden 处理）。\n\n'
      + 'rmcp 层（serde camelCase/lowercase 映射）：Tool.execution: Option<ToolExecution>；ToolExecution 目前唯一字段 task_support: Option<TaskSupport>；TaskSupport 枚举 Required / Optional / Forbidden，#[default] Forbidden。\n\n'
      + '本仓消费：resolve_tool_task_support 读取 tool.execution.task_support（fallback _meta.execution.taskSupport）→ 转字符串存 McpTaskToolCard.task_support → 消费方 McpTaskSupportMode::from_value 类型化。客户端侧从不构造这两个类型——它们是 rmcp 反序列化 tools/list 响应的产物；rmcp 自带的 new()/from_raw()/with_task_support() 是给 MCP 服务端实现用的构造辅助。',
    detailLinks: { StdioMcpClient: { id: 'type-mcp-client-impls', def: 'StdioMcpClient' }, resolve_tool_task_support: { id: 'type-mcp-client-impls', def: 'resolve_tool_task_support' }, McpTaskToolCard: 'type-mcp-task-tool-card', McpTaskSupportMode: { id: 'type-mcp-task-tool-card', def: 'McpTaskSupportMode' } },
    request: [],
    response: [],
    fields: [
      { name: 'execution', type: 'Option<ToolExecution>', desc: 'Tool 上的执行配置字段（camelCase → JSON 键 "execution"）；服务器未声明时为 None' },
      { name: 'task_support', type: 'Option<TaskSupport>', desc: 'ToolExecution 的字段（camelCase → JSON 键 "taskSupport"）；None = 未声明 = 按 forbidden 处理' },
    ],
    defsTitle: '三方库类型定义',
    defs: [
      {
        name: 'Tool',
        path: 'rmcp-1.8.0/src/model/tool.rs:18',
        desc: 'rmcp 对 MCP 协议 Tool 对象的建模（tools/list 响应元素的类型）：name / title / description / input_schema（必填 JSON Schema）/ output_schema / annotations / execution（含 taskSupport，见 ToolExecution）/ icons / meta（serde rename "_meta"——resolve_tool_task_support 的 fallback 读取位置）。客户端侧由 serde 反序列化构造，本仓不手动实例化。',
        descLinks: { ToolExecution: { id: 'type-rmcp-tool-execution', def: 'ToolExecution' }, resolve_tool_task_support: { id: 'type-mcp-client-impls', def: 'resolve_tool_task_support' } },
        code: 'pub struct Tool {\n    pub name: Cow<\'static, str>,\n    pub title: Option<String>,\n    pub description: Option<Cow<\'static, str>>,\n    pub input_schema: Arc<JsonObject>,\n    pub output_schema: Option<Arc<JsonObject>>,\n    pub annotations: Option<ToolAnnotations>,\n    pub execution: Option<ToolExecution>,\n    pub icons: Option<Vec<Icon>>,\n    #[serde(rename = "_meta")]\n    pub meta: Option<Meta>,\n}',
        codeLinks: { ToolExecution: { id: 'type-rmcp-tool-execution', def: 'ToolExecution' } },
      },
      {
        name: 'ToolExecution',
        path: 'rmcp-1.8.0/src/model/tool.rs:71',
        desc: 'Execution-related configuration for a tool（rmcp 原注释）。#[non_exhaustive] + #[serde(rename_all = "camelCase")]，目前唯一字段 task_support。服务端构造辅助：new() / from_raw(task_support) / with_task_support(...)（tool.rs:90-96）。',
        code: 'pub struct ToolExecution {\n    #[serde(skip_serializing_if = "Option::is_none")]\n    pub task_support: Option<TaskSupport>,\n}',
      },
      {
        name: 'TaskSupport',
        path: 'rmcp-1.8.0/src/model/tool.rs:54',
        desc: 'Per-tool task support mode as defined in the MCP specification（rmcp 原注释，引规范 Tool-Level Negotiation：modelcontextprotocol.io/specification/2025-11-25/basic/utilities/tasks#tool-level-negotiation）。#[serde(rename_all = "lowercase")] → 线上 "required"/"optional"/"forbidden"；#[default] Forbidden（Clients MUST NOT invoke this tool as a task）。',
        code: 'pub enum TaskSupport {\n    #[default]\n    Forbidden,  // 仅普通直连，不可任务模式\n    Optional,   // 两种皆可\n    Required,   // 必须任务模式\n}',
      },
    ],
},
];
