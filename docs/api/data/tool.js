// 工具体系数据：Tool 通用体系（trait / 卡片 / 描述 / 基卡）
// 条目字段说明见 index.html 顶部数据模型注释。
const DOC_TOOL = [
{
    id: 'type-tool-trait',
    module: '外部接口',
    name: 'Tool（工具 trait）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/foundation/tool/tool_card.rs:70',
    summary: '工具执行的核心契约：card 身份卡 + invoke 批执行 + invoke_as_stream 流执行 + 受控类型下转钩子。',
    detail: 'Rust 侧 Tool 不是数据结构，而是 trait（行为契约）：只约定方法签名，不定义数据布局。'
      + 'Arc<dyn Tool> 是指向任意 Tool 实现类型的共享指针（trait object，动态分发），ResourceMgr 的 tools 注册表存的就是它。\n\n'
      + '每个 Tool 实现分两个层次：\n'
      + '1. card() 返回 ToolCard 身份卡（id / name / description / 输入参数 schema）；\n'
      + '2. invoke 批量执行返回最终结果；invoke_as_stream 流式执行（默认实现 = 调用一次 invoke 产出单元素结果，支持增量输出的工具可覆写）。\n\n'
      + '另有两个受控下转钩子：as_mcp_tool / as_async_mcp_tool，默认 None，由 McpTool / AsyncMcpTool 各自覆写；供 duplex ability manager 的 mcp.task 直连链路解析 MCP client、构建 AsyncMcpTool 包装与按 task 能力直调。\n\n'
      + '框架内实现：LocalFunction（本地闭包工具）、RestfulApi（HTTP 工具）、McpTool（MCP 工具）、AsyncMcpTool（task-capable MCP 工具）。',
    request: [],
    response: [],
    highlight: true,
    detailLinks: { ToolCard: 'type-tool-card', McpTool: 'type-mcp-tool', AsyncMcpTool: 'type-async-mcp-tool', ResourceMgr: 'type-resource-mgr', LocalFunction: 'type-local-function', RestfulApi: 'type-restful-api' },
    methods: [
      { name: 'card()', params: '无', returns: '&ToolCard', returnsLinks: { ToolCard: 'type-tool-card' }, desc: '【无默认实现，必须提供】工具身份卡：id / name / description / 输入参数 schema' },
      { name: 'invoke(inputs)', params: 'serde_json::Value', returns: 'Result<serde_json::Value, BaseError>', desc: '【无默认实现，必须提供】批量执行，返回最终结果（async）' },
      { name: 'invoke_as_stream(inputs)', params: 'serde_json::Value', returns: 'Vec<Result<serde_json::Value, BaseError>>', desc: '【有默认实现】流式执行；默认 = invoke 一次产出单元素，增量输出工具可覆写' },
      { name: 'as_mcp_tool()', params: '无', returns: 'Option<&McpTool>', returnsLinks: { McpTool: 'type-mcp-tool' }, desc: '【有默认实现】受控下转到 McpTool，默认 None，McpTool 覆写', descLinks: { McpTool: 'type-mcp-tool' } },
      { name: 'as_async_mcp_tool()', params: '无', returns: 'Option<&AsyncMcpTool>', returnsLinks: { AsyncMcpTool: 'type-async-mcp-tool' }, desc: '【有默认实现】受控下转到 AsyncMcpTool，默认 None，AsyncMcpTool 覆写', descLinks: { AsyncMcpTool: 'type-async-mcp-tool' } },
    ],
    methodsNote: '实现契约：card() 与 invoke() 无默认实现，实现者必须提供；invoke_as_stream / as_mcp_tool / as_async_mcp_tool 有默认实现，覆写可选。',
    java: {
      name: 'Tool（抽象类）',
      location: 'ResourceMgr.addTool(Tool, tag) 等注册路径',
      def: 'openjiuwen_src/.../core/foundation/tool/Tool.java:27',
      note: 'Java 侧是 abstract class，Rust 侧用 trait 等价表达：无继承、无字段，只约定方法。',
    },
  },

{
    id: 'type-tool-card',
    module: '外部数据结构',
    name: 'ToolCard（工具元数据卡）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/foundation/tool/tool_card.rs:10',
    summary: '工具元数据卡：BaseCard 身份字段 + 输入参数 JSON Schema + 附加属性；Tool trait 的 card() 返回值类型。',
    detail: '工具元数据卡，Tool trait 的 card() 返回值类型：内嵌 BaseCard 作为身份字段，另带输入参数 JSON Schema 与附加属性。\n\n'
      + '序列化约定：base 字段带 serde(flatten)，JSON 中 id / name / description 与 input_params、properties 平铺在同一层。\n\n'
      + '与 ToolInfo 的关系：tool_info() 把卡片转成模型调用视角的 function 描述（name 空回退 id、desc 空回空串）。',
    highlight: true,
    detailLinks: { ToolInfo: 'type-tool-info' },
    request: [],
    response: [],
    fields: [
      { name: 'base', type: 'BaseCard', link: 'type-base-card', desc: '身份基卡（id / name / description），flatten 序列化到顶层' },
      { name: 'input_params', type: 'serde_json::Value', desc: '输入参数 JSON Schema（默认空 object）' },
      { name: 'properties', type: 'serde_json::Value', desc: '附加属性（默认空 object）' },
    ],
    methods: [
      { name: 'new(id, name, description)', params: '&str ×3', returns: 'Self', desc: '创建卡片：base 用 with_id 构造，input_params / properties 置空 object' },
      { name: 'with_params(params)', params: 'serde_json::Value', returns: 'Self', desc: '设置输入参数 JSON Schema（链式调用）' },
      { name: 'id()', params: '无', returns: '&str', desc: '读 base.id' },
      { name: 'name()', params: '无', returns: '&str', desc: '读 base.name' },
      { name: 'description()', params: '无', returns: '&str', desc: '读 base.description' },
      { name: 'tool_info()', params: '无', returns: 'ToolInfo', returnsLinks: { ToolInfo: 'type-tool-info' }, desc: '转 function 描述：type 固定 "function"，name 空回退 id、desc 空回空串，parameters = input_params' },
    ],
    java: {
      name: 'ToolCard（类，extends BaseCard）',
      location: 'Tool 实现的 card() 返回值',
      def: 'openjiuwen_src/.../core/foundation/tool/ToolCard.java:27',
      note: 'Rust 侧以组合替代继承：内嵌 BaseCard 字段 + flatten 序列化，JSON 形态一致。',
    },
  },

{
    id: 'type-tool-info',
    module: '内部数据结构',
    name: 'ToolInfo（工具 function 描述）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/foundation/tool/tool_info.rs:10',
    summary: '发送给 LLM 的工具列表条目（function 定义）：type / name / description / parameters。',
    detail: '模型工具调用视角的 function 描述——LLM 看到的工具列表条目。\n\n'
      + '字段语义：\n'
      + '1. type 固定为 "function"（serde 默认值）；name / description 默认空串；parameters 默认空 object；\n'
      + '2. Rust 字段名是 type_（type 是关键字，回避命名），序列化时 rename 为 "type"，不泄露 type_；\n'
      + '3. to_openai_tool() 转成 OpenAI 工具定义格式：{"type":"function","function":{name, description, parameters}}。\n\n'
      + 'ToolCard::tool_info() 返回本类型：name 空回退 id、desc 空回空串、parameters 取卡片 input_params。',
    request: [],
    response: [],
    highlight: true,
    detailLinks: { ToolCard: 'type-tool-card' },
    fields: [
      { name: 'type_', type: 'String', desc: '工具类型，固定 "function"；序列化为 "type"（rename）' },
      { name: 'name', type: 'String', desc: '工具名' },
      { name: 'description', type: 'String', desc: '工具描述' },
      { name: 'parameters', type: 'serde_json::Value', desc: '参数 JSON Schema，默认空 object' },
    ],
    methods: [
      { name: 'new(name, description, parameters)', params: '&str ×2 + serde_json::Value', returns: 'Self', desc: '创建 function 描述，type_ 固定 "function"' },
      { name: 'to_openai_tool()', params: '无', returns: 'serde_json::Value', desc: '转 OpenAI 工具定义格式：{"type":"function","function":{...}}' },
    ],
    defsTitle: '相关结构定义',
    defs: [
      {
        name: 'McpToolInfo',
        path: 'foundation/tool/tool_info.rs:56',
        desc: 'MCP 工具的 function 描述：平铺复制 ToolInfo 的 4 个字段 + server_name（MCP server 标识）。Rust 无继承，与 ToolInfo 无类型关联（不内嵌、无转换函数），仅 JSON 形态为超集；由 McpToolCard::tool_info() 生成——McpToolCard 是 MCP client list_tools() 返回的原始卡片，走 JNI nativeListTools 路径。注意 ResourceMgr::get_mcp_tool_infos 返回的是 ToolInfo 而非本类型。（struct = 数据布局；impl = 构造器与方法块——Rust 把数据与行为分块书写，new 是关联函数，McpToolInfo::new(...) 调用）',
        descLinks: { McpToolCard: 'type-mcp-tool-card' },
        code: 'pub struct McpToolInfo {\n    pub type_: String,       // "function"\n    pub name: String,\n    pub description: String,\n    pub parameters: serde_json::Value,\n    pub server_name: String, // rename "server_name"\n}',
      },
    ],
    java: {
      name: 'ToolInfo（类）',
      location: 'ToolCard.toolInfo() 返回值',
      def: 'openjiuwen_src/.../core/foundation/tool/schema/ToolInfo.java:27',
      note: '字段一一对应；McpToolInfo 对应 schema/McpToolInfo.java（extends ToolInfo，+server_name）。',
    },
  },

{
    id: 'type-base-card',
    module: '内部数据结构',
    name: 'BaseCard（身份基卡）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/common/schema.rs:9',
    summary: '所有 Card 类型共享的身份/元数据基卡：id / name / description，可序列化、跨进程传输。',
    detail: '所有 Card 类型（ToolCard / AgentCard / SysOperationCard 等）共享的身份与元数据基卡：'
      + '可序列化、可跨进程传输，不含运行时状态——运行时行为归属 Config / Manager / Resource，卡片只负责身份与元数据。\n\n'
      + 'id 约定：new() / Default 生成 32 位 hex UUID（无连字符，如 a1b2c3d4e5f6a7b8c9d0e1f2a3b4c5d6）；跨语言边界传输时无连字符格式避免去重/匹配偏差。\n\n'
      + '特化卡（如 ToolCard）将 BaseCard 内嵌为自己的 base 字段并覆写 tool_info()。',
    highlight: true,
    detailLinks: { ToolCard: 'type-tool-card', AgentCard: 'type-agent-card', SysOperationCard: 'type-sys-operation-card' },
    request: [],
    response: [],
    fields: [
      { name: 'id', type: 'String', desc: '资源唯一标识；new()/Default 生成 32 位 hex UUID（无连字符）' },
      { name: 'name', type: 'String', desc: '资源名称' },
      { name: 'description', type: 'String', desc: '资源描述' },
    ],
    methods: [
      { name: 'new(name, description)', params: '&str ×2', returns: 'Self', desc: '创建卡片，id 自动生成为 32 位 hex UUID（无连字符）' },
      { name: 'with_id(id, name, description)', params: '&str ×3', returns: 'Self', desc: '以指定 id 创建卡片' },
      { name: 'to_str()', params: '无', returns: 'String', desc: '摘要字符串：id=...,name=...' },
      { name: 'tool_info()', params: '无', returns: 'Option<serde_json::Value>', desc: '工具信息，默认 None；特化卡类型覆写（如 ToolCard 转为 function 描述）' },
      { name: 'copy()', params: '无', returns: 'Self', desc: '浅拷贝（等价派生 Clone）' },
      { name: 'default()', params: '无', returns: 'Self', desc: '随机 id + 空 name / description' },
    ],
    java: {
      name: 'BaseCard（类）',
      location: 'ToolCard / AgentCard 等特化卡的基类',
      def: 'openjiuwen_src/.../core/common/schema/BaseCard.java:15',
      note: '字段一一对应（id / name / description）；id 生成规则一致（无连字符 32 位 hex UUID）。',
    },
  },
{
    id: 'type-local-function',
    module: '内部类',
    name: 'LocalFunction（本地闭包工具）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/foundation/tool/function.rs:34',
    summary: 'Tool trait 的本地闭包实现：把同步函数（单参 / 带上下文两种）包装成标准 Tool。',
    detail: 'Tool trait 的本地闭包实现：把同步处理器包装成标准 Tool。\n\n'
      + '两种处理器（LocalFunctionHandler 枚举）：\n'
      + '1. Simple：单参同步函数（入参 JSON、返回 Result<Value, BaseError>）；\n'
      + '2. Context：带 AgentCallbackContext 的上下文函数。\n\n'
      + 'invoke 走同步处理器；invoke_as_stream 默认单元素（未覆写）。',
    fresh: true,
    detailLinks: { AgentCallbackContext: 'type-agent-callback-context' },
    request: [],
    response: [],
    fields: [
      { name: 'card', type: 'ToolCard', link: 'type-tool-card', desc: '工具身份卡' },
      { name: 'handler', type: 'LocalFunctionHandler', desc: '处理器：Simple（单参）或 Context（上下文）' },
    ],
    methods: [
      { name: 'new(card, handler)', params: 'ToolCard, 单参同步处理器闭包', returns: 'Self', desc: '单参处理器构造' },
      { name: 'new_with_context(card, handler)', params: 'ToolCard, 上下文处理器闭包', returns: 'Self', desc: '上下文处理器构造' },
    ],
  },

  {
    id: 'type-restful-api',
    module: '内部类',
    name: 'RestfulApi（HTTP 服务工具）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/foundation/tool/service_api/restful_api.rs:28',
    summary: 'Tool trait 的 HTTP 服务实现：RestfulApiCard 定义 URL / 方法 / 参数映射，经 HTTP 调用。',
    detail: 'Tool trait 的 HTTP 服务实现（由 RestfulApiCard 驱动）：\n'
      + '1. new：校验卡、method 转大写、构建 ApiParamMapper（input_params / queries / headers / paths 四路参数映射）；\n'
      + '2. invoke：按映射组装请求参数并经 HTTP 调用（响应大小受 max_response_byte_size 限制）。',
    fresh: true,
    detailLinks: { ApiParamMapper: 'type-api-param-mapper', RestfulApiCard: 'type-restful-api-card' },
    request: [],
    response: [],
    fields: [
      { name: 'card', type: 'RestfulApiCard', link: 'type-restful-api-card', desc: '服务卡（url / method / 超时 / 大小限制 / 参数映射声明）' },
      { name: 'url', type: 'String', desc: '服务地址' },
      { name: 'method', type: 'String', desc: 'HTTP 方法（构造时转大写）' },
      { name: 'timeout', type: 'f64', desc: '超时（秒）' },
      { name: 'max_response_byte_size', type: 'usize', desc: '响应大小上限（字节）' },
      { name: 'api_param_mapper', type: 'ApiParamMapper', link: 'type-api-param-mapper', desc: '四路参数映射器' },
    ],
    methods: [
      { name: 'new(card)', params: 'RestfulApiCard', paramsLinks: { RestfulApiCard: 'type-restful-api-card' }, returns: 'Result<Self, BaseError>', desc: '校验卡并构建映射器' },
    ],
  },
{
    id: 'type-restful-api-card',
    module: '内部数据结构',
    name: 'RestfulApiCard（HTTP 服务卡）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/foundation/tool/service_api/restful_api_card.rs:20',
    summary: 'RestfulApi 的服务定义卡：内嵌 ToolCard + url / method / headers / queries / paths / 超时与大小限制。',
    detail: 'RestfulApi 的服务定义卡：\n'
      + '1. card：内嵌 ToolCard（身份 + 输入参数 schema，输入参数驱动参数映射）；\n'
      + '2. headers / queries / paths：默认请求头、查询参数、路径占位参数；\n'
      + '3. 缺省值：method POST、timeout 60s、max_response_byte_size 10MB。\n\n'
      + 'RestfulApi::new 消费本卡（校验 + 方法转大写 + 构建 ApiParamMapper）。',
    fresh: true,
    request: [],
    response: [],
    fields: [
      { name: 'card', type: 'ToolCard', link: 'type-tool-card', desc: '内嵌工具卡（id / name / description / input_params / properties）' },
      { name: 'url', type: 'String', desc: '服务地址（如 /api/v1/users）' },
      { name: 'method', type: 'String', desc: 'HTTP 方法（默认 POST）' },
      { name: 'headers', type: 'Value', desc: '默认请求头' },
      { name: 'queries', type: 'Value', desc: '默认查询参数' },
      { name: 'paths', type: 'Value', desc: '路径占位参数' },
      { name: 'timeout', type: 'f64', desc: '请求超时秒数（默认 60.0）' },
      { name: 'max_response_byte_size', type: 'usize', desc: '响应大小上限字节（默认 10MB）' },
    ],
    methods: [
      { name: 'new(url)', params: 'impl Into<String>', returns: 'Self', desc: '仅 URL 构造，其余取缺省值' },
    ],
  },
];
