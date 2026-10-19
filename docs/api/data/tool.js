// 工具体系数据：Tool 通用体系（trait / 卡片 / 描述 / 基卡）
// 条目字段说明见 index.html 顶部数据模型注释。
const DOC_TOOL = [
{
    id: 'type-tool-trait',
    module: '外部接口',
    name: 'Tool（工具 trait）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/tools/tool_card.rs:154',
    summary: '工具执行的核心契约：card 身份卡 + invoke 统一超时包装 + invoke_inner 批执行 + invoke_as_stream 流执行 + 受控类型下转钩子。',
    detail: 'Rust 侧 Tool 不是数据结构，而是 trait（行为契约）：只约定方法签名，不定义数据布局。'
      + 'Arc<dyn Tool> 是指向任意 Tool 实现类型的共享指针（trait object，动态分发），ResourceMgr 的 tools 注册表存的就是它。\n\n'
      + '每个 Tool 实现分两个层次：\n'
      + '1. card() 返回 ToolCard 身份卡（id / name / description / 输入参数 schema / timeout_ms）；\n'
      + '2. invoke_inner 批量执行返回最终结果；invoke 是带默认实现的统一入口，按 invoke_timeout() 包 tokio::time::timeout（默认 600s，ToolCard.timeout_ms=0 表示不限时）。invoke_as_stream_inner 流式执行，invoke_as_stream 同样带超时包装。\n\n'
      + '另有两个受控下转钩子：as_mcp_tool / as_async_mcp_tool，默认 None，由 McpTool / AsyncMcpTool 各自覆写；供 duplex ability manager 的 mcp.task 直连链路解析 MCP client、构建 AsyncMcpTool 包装与按 task 能力直调。\n\n'
      + '框架内实现：LocalFunction（本地闭包工具）、RestfulApi（HTTP 工具）、McpTool（MCP 工具）、AsyncMcpTool（task-capable MCP 工具）。',
    request: [],
    response: [],
    highlight: true,
    detailLinks: { ToolCard: 'type-tool-card', McpTool: 'type-mcp-tool', AsyncMcpTool: 'type-async-mcp-tool', ResourceMgr: 'type-resource-mgr', LocalFunction: 'type-local-function', RestfulApi: 'type-restful-api' },
    methods: [
      { name: 'card()', params: '无', returns: '&ToolCard', returnsLinks: { ToolCard: 'type-tool-card' }, desc: '【无默认实现，必须提供】工具身份卡：id / name / description / 输入参数 schema / timeout_ms' },
      { name: 'invoke_inner(inputs)', params: 'serde_json::Value', returns: 'Result<serde_json::Value, BaseError>', desc: '【无默认实现，必须提供】批量执行的实际实现（async）' },
      { name: 'invoke(inputs)', params: 'serde_json::Value', returns: 'Result<serde_json::Value, BaseError>', desc: '【有默认实现】统一入口，按 invoke_timeout() 包超时；实现方不应覆写，覆写 invoke_inner 即可' },
      { name: 'invoke_timeout()', params: '无', returns: 'Option<Duration>', desc: '【有默认实现】ToolCard.timeout_ms 优先（0=不限时），缺省 600s；长任务工具可覆写返回 None' },
      { name: 'invoke_as_stream_inner(inputs)', params: 'serde_json::Value', returns: 'Vec<Result<serde_json::Value, BaseError>>', desc: '【有默认实现】流式执行的实际实现；默认 = invoke_inner 一次产出单元素，增量输出工具可覆写' },
      { name: 'invoke_as_stream(inputs)', params: 'serde_json::Value', returns: 'Vec<Result<serde_json::Value, BaseError>>', desc: '【有默认实现】流式统一入口，按 invoke_timeout() 包超时；超时返回单条 Err(ToolExecutionTimeout)' },
      { name: 'as_mcp_tool()', params: '无', returns: 'Option<&McpTool>', returnsLinks: { McpTool: 'type-mcp-tool' }, desc: '【有默认实现】受控下转到 McpTool，默认 None，McpTool 覆写', descLinks: { McpTool: 'type-mcp-tool' } },
      { name: 'as_async_mcp_tool()', params: '无', returns: 'Option<&AsyncMcpTool>', returnsLinks: { AsyncMcpTool: 'type-async-mcp-tool' }, desc: '【有默认实现】受控下转到 AsyncMcpTool，默认 None，AsyncMcpTool 覆写', descLinks: { AsyncMcpTool: 'type-async-mcp-tool' } },
    ],
    methodsNote: '实现契约：card() 与 invoke_inner() 无默认实现，实现者必须提供；invoke / invoke_timeout / invoke_as_stream / invoke_as_stream_inner / as_mcp_tool / as_async_mcp_tool 有默认实现。实现方不应覆写 invoke / invoke_as_stream，否则会绕过统一超时。',
    java: {
      name: 'Tool（抽象类）',
      location: 'ResourceMgr.addTool(Tool, tag) 等注册路径',
      def: 'openjiuwen_src/.../core/foundation/tool/Tool.java:27',
      note: 'Java 侧是 abstract class，Rust 侧用 trait 等价表达：无继承、无字段，只约定方法。',
    },
  },

{
    id: 'type-mcp-task-tool-card',
    highlight: true,
    module: '外部数据结构',
    name: 'McpTaskToolCard（MCP task 扩展卡）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/tools/mcp/task/mcp_task_tool_card.rs:15',
    summary: 'MCP task 扩展卡：flatten 内嵌 McpToolCard + task_support（execution.taskSupport）。',
    detail: 'MCP task 扩展卡：flatten 内嵌 McpToolCard 的全部字段，另加 task_support。\n\n'
      + 'task_support 对应 MCP 协议工具声明里的 execution.taskSupport 属性：服务器用它声明该工具对"任务模式"（task-augmented tool call：创建任务、分步轮询状态、提交结果）的支持程度。取值语义：\n'
      + '1. required：该工具必须以任务模式调用，不支持普通 tools/call 直连；\n'
      + '2. optional：两种模式都可以，调用方自选；\n'
      + '3. forbidden：不支持任务模式，只能普通直连调用。\n\n'
      + '服务器未声明该属性时字段为 None，序列化时整个 key 不输出（而非输出 null），保持与服务器声明一致；解析时缺失/空值按 forbidden 处理（McpTaskSupportMode::from_value）。\n\n'
      + '协议落地链路：MCP 服务器在 tools/list 响应的 Tool 对象里声明 execution.taskSupport（协议层字符串枚举）→ rmcp 反序列化为 Tool.execution: Option<ToolExecution>（ToolExecution.task_support: Option<TaskSupport> 枚举，serde camelCase/lowercase 映射）→ 本仓 resolve_tool_task_support 读取（优先 execution.taskSupport；fallback 部分服务器/Java SDK 发出的 _meta.execution.taskSupport，serde_json 反序列化成 rmcp TaskSupport）→ 转字符串存 task_support 字段 → 消费方 McpTaskSupportMode::from_value 类型化。本仓代码从不构造 ToolExecution——客户端侧它是 rmcp 反序列化 tools/list 响应的产物（rmcp 自带的 new()/from_raw()/with_task_support() 是服务端构造辅助）。\n\n'
      + '消费方：AsyncMcpTool.requires_task_mode——force_mcp_tasks 为 true 或 task_support=required 时走任务模式；McpTaskToolCards 工具类做 upgrade / requires_task_mode 判断（mcp.task 直连链路）。',
    detailLinks: { McpToolCard: 'type-mcp-tool-card', AsyncMcpTool: 'type-async-mcp-tool', McpTaskToolCards: 'type-mcp-task-tool-cards', McpTaskSupportMode: { id: 'type-mcp-task-tool-card', def: 'McpTaskSupportMode' }, ToolExecution: { id: 'type-rmcp-tool-execution', def: 'ToolExecution' }, TaskSupport: { id: 'type-rmcp-tool-execution', def: 'TaskSupport' }, resolve_tool_task_support: { id: 'type-mcp-client-impls', def: 'resolve_tool_task_support' } },
    request: [],
    response: [],
    fields: [
      { name: 'base', type: 'McpToolCard', link: 'type-mcp-tool-card', desc: '内嵌原始 MCP 卡（flatten 序列化平铺）' },
      { name: 'task_support', type: 'Option<String>', desc: '对应 MCP 协议工具声明里的 execution.taskSupport 属性（协议层字符串枚举：required / optional / forbidden）。本字段存 wire 原值 String——不是 McpTaskSupportMode 枚举（枚举是消费时的类型化解析视图，见下方定义块）；服务器未声明时为 None，序列化不输出该 key' },
    ],
    defsTitle: '相关结构定义',
    defs: [
      {
        name: 'McpTaskSupportMode',
        path: 'crates/openjiuwen-core/src/tools/mcp/task/mcp_task_support_mode.rs:8',
        desc: 'task_support 的类型化枚举（镜像 Java McpTaskSupportMode）——对协议 execution.taskSupport 字符串的类型化解析视图，不是协议属性的原生类型。三层关系：协议字符串（MCP spec）→ rmcp TaskSupport 枚举（Tool.execution / ToolExecution.task_support，serde lowercase）→ 本枚举（from_value 解析，as_str 与 from_value 互逆）。from_value：空/空白 → Forbidden；trim + 小写后匹配 "required" / "optional"，其余 → Forbidden。',
        descLinks: { ToolExecution: { id: 'type-rmcp-tool-execution', def: 'ToolExecution' }, TaskSupport: { id: 'type-rmcp-tool-execution', def: 'TaskSupport' } },
        code: 'pub enum McpTaskSupportMode {\n    Required,\n    Optional,\n    Forbidden,\n}\n// from_value(raw: &str) -> Self\n// as_str() 与 from_value 互逆',
      },
    ],
    examples: [
      {
        text: '真实调用点：jiuwen-va/src-tauri/src/bbp_demo.rs:1292-1300（build_runtime 内）。构造 Media MCP server 条目（streamable_http 传输），经 build_mcp_tools 注册工具——内部并发 connect_one（create_client → connect → list_tools → 逐工具包装 McpTool，见 McpTool 页示例）。',
        links: { McpTool: 'type-mcp-tool' },
        code: 'let media_server = crate::config::McpServerEntry {\n    server_id: "media-agent-mcp".into(),\n    server_name: "media-agent-mcp".into(),\n    server_path: String::new(),\n    client_type: "streamable_http".into(),\n    params: json!({"url": media_mcp_url}),\n    enabled: true,\n};\nlet tools = crate::tools::mcp::build_mcp_tools(&[media_server]).await;',
      },
      {
        text: '注册完成后（bbp_demo.rs:1301-1316），校验 ui_agent 的 task 模式声明——防止 task-only 工具静默降级成同步 tools/call 直连。链上各步：as_mcp_tool 把 Arc<dyn Tool> 下转成 &McpTool；mcp_card() 取原始 McpToolCard；upgrade_mcp_task_card——demo 起的别名（use ... as upgrade_mcp_task_card），本体即 McpTaskToolCards 的 upgrade(base)：base.id 非空则查 TASK_SUPPORT_BY_TOOL_ID 注册表回填 task_support（无登记为 None），组出 McpTaskToolCard。',
        links: { Tool: 'type-tool-trait', McpTool: 'type-mcp-tool', McpToolCard: 'type-mcp-tool-card', McpTaskToolCard: 'type-mcp-task-tool-card', 'upgrade(base)': { id: 'type-mcp-task-tool-cards', method: 'upgrade(base)' }, TASK_SUPPORT_BY_TOOL_ID: { id: 'type-mcp-task-tool-cards', def: 'TASK_SUPPORT_BY_TOOL_ID' } },
        code: 'let ui_agent_task_support = tools\n    .iter()\n    .find(|tool| tool.card().name() == "ui_agent")\n    .and_then(|tool| tool.as_mcp_tool())\n    .and_then(|tool| upgrade_mcp_task_card(tool.mcp_card().clone()).task_support);',
      },
    ],
    java: {
      name: 'McpTaskToolCard（类，extends McpToolCard）',
      location: 'AsyncMcpTool 的扩展卡字段',
      def: 'openjiuwen_extension/.../core/foundation/tool/mcp/task/McpTaskToolCard.java:19',
      note: 'Rust 侧以组合替代继承：flatten 内嵌 McpToolCard，JSON 形态一致。',
      noteLinks: { McpToolCard: 'type-mcp-tool-card' },
    },
  },
{
    id: 'type-tool-card',
    module: '外部数据结构',
    name: 'ToolCard（工具元数据卡）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/tools/tool_card.rs:15',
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
    id: 'type-mcp-async-task-prompt-config',
    highlight: true,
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
    id: 'type-async-delegation-bridge',
    highlight: true,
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
    id: 'type-tool-info',
    module: '内部数据结构',
    name: 'ToolInfo（工具 function 描述）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/tools/tool_info.rs:10',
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
        path: 'crates/openjiuwen-core/src/tools/tool_info.rs:56',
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
    path: 'crates/openjiuwen-core/src/tools/function.rs:34',
    summary: 'Tool trait 的本地闭包实现：把同步函数（单参 / 带上下文两种）包装成标准 Tool。',
    detail: 'Tool trait 的本地闭包实现：把同步处理器包装成标准 Tool。\n\n'
      + '两种处理器（LocalFunctionHandler 枚举）：\n'
      + '1. Simple：单参同步函数（入参 JSON、返回 Result<Value, BaseError>）；\n'
      + '2. Context：带 AgentCallbackContext 的上下文函数。\n\n'
      + 'invoke_inner 把同步处理器放到 spawn_blocking 执行（便于外层超时生效）；invoke_as_stream_inner 按数组结果拆分为多个 chunk；invoke / invoke_as_stream 是 Tool 提供的超时包装。',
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
    path: 'crates/openjiuwen-core/src/tools/service_api/restful_api.rs:28',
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
    path: 'crates/openjiuwen-core/src/tools/service_api/restful_api_card.rs:20',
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
