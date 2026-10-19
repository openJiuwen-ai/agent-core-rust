// core 体系数据 · 基础分片：runner 入口 / 资源管理 / session / 调度器 / 事件与匹配基础
// 条目字段说明见 index.html 顶部数据模型注释。
const DOC_CORE_BASICS = [
{
    id: 'runner-instantiate',
    module: '外部接口',
    name: 'Runner::global()',
    method: '实例化',
    path: 'crates/openjiuwen-core/src/runner/runner.rs:93',
    summary: '进程全局 Runner 单例的懒初始化入口：global() / resource_mgr() / callback_framework() / pubsub()。',
    detail: 'Rust 侧 Runner 为零大小单例结构体（pub struct Runner），无显式构造函数；进程全局组件在首次访问时经 OnceLock 懒初始化：\n\n'
      + '1. global()（resource_mgr() 为其别名）：返回 Arc<RwLock<ResourceMgr>>，首次调用创建 ResourceMgr::new()，所有调用方（含 JNI/PyO3 绑定与运行时调度路径）共享同一实例；\n'
      + '2. callback_framework()：返回 Arc<CallbackFramework>，全局唯一回调注册表；\n'
      + '3. pubsub()：返回 LocalMessageQueue，本地发布订阅门面（no-op 桩）。\n\n'
      + '全局 RunnerConfig 不经构造传入：由 set_config 显式设置，未设置时 get_config 返回默认值。Rust 无集中构造点：各全局组件在首次访问时经 OnceLock 独立懒初始化。',
    request: [],
    response: [
      { name: 'global() / resource_mgr()', type: 'Arc<RwLock<ResourceMgr>>', link: 'type-resource-mgr', desc: '进程全局资源管理器单例，首次调用时懒创建' },
      { name: 'callback_framework()', type: 'Arc<CallbackFramework>', link: 'type-callback-framework', desc: '进程全局回调框架单例，懒创建' },
      { name: 'pubsub()', type: 'LocalMessageQueue', link: 'type-local-message-queue', desc: '进程全局本地消息队列（no-op 门面），懒创建' },
      { name: 'get_config()', type: 'RunnerConfig', link: 'type-runner-config', desc: '全局配置；未经 set_config 时为默认值' },
    ],
    example: '// 真实调用点：jiuwen-va/src-tauri/src/bbp_demo.rs:1566（注册 Media 工具）\n'
      + '{\n'
      + '    let manager = Runner::global();\n'
      + '    let mut manager = manager.write().await;\n'
      + '    for tool in &tools {\n'
      + '        manager.add_tool(Arc::clone(tool), true);\n'
      + '        manager.add_tool_with_id(tool.card().id(), Arc::clone(tool), "media-agent");\n'
      + '    }\n'
      + '}\n'
      + '\n'
      + '// 另一处：bbp_demo.rs:1945（注册 System 的 record_delegation_result 工具）\n'
      + '// Python 侧等价用法（PyO3 绑定，jiuwen_sa 使用）：\n'
      + '# Runner.resource_mgr.add_tool(tool_instance, refresh=True)',
    java: {
      name: 'new RunnerImpl("global", RunnerConfig.DEFAULT)',
      location: 'Runner.java:42（类加载静态初始化）',
      def: 'openjiuwen_src/.../core/runner/RunnerImpl.java:82',
      returns: 'RunnerImpl 实例（构造内创建 ResourceMgr / LocalMessageQueue / CallbackFramework 并 setRunnerConfig）',
    },
  },

{
    id: 'runner-start',
    module: '外部接口',
    name: 'Runner::start()',
    method: '启动',
    path: 'crates/openjiuwen-core/src/runner/runner.rs:161',
    summary: '启动全局 Runner：置启动标志、注册内置 checkpointer 并初始化默认 checkpointer。',
    detail: 'Runner 生命周期入口，幂等，可重复调用。启动时依次执行：\n\n'
      + '1. 将全局 started 标志置为 true（AtomicBool，SeqCst 顺序）；\n'
      + '2. 向 CheckpointerFactory 注册内置 checkpointer provider（in_memory / persistence），OnceLock 保证进程内只注册一次；宿主若先注册了同名 provider 则优先（register 不覆盖已有槽位）；\n'
      + '3. 若 RunnerConfig.checkpointer_config 存在：解析 type（缺省 "in_memory"）与 conf（缺省空 map），调用 CheckpointerFactory::create；成功则设为进程默认 checkpointer，失败仅记录日志并保留默认 in-memory checkpointer（配置错误不阻塞启动）。\n\n'
      + '分布式模式的 MessageQueue 与 ReplyTopicSubscription 分支未下沉到 rust core（deferred drunner/）；本地 pubsub() 为 no-op。\n\n'
      + '启动状态通过 is_started() / is_stopped() 查询；stop() 将标志复位。',
    detailLinks: { CheckpointerFactory: 'type-checkpointer-factory' },

    request: [],
    response: [],
    example: '// 真实调用点：jiuwen-va/src-tauri/src/bbp_demo.rs:1277（build_runtime() 开头第一条语句）\n'
      + 'async fn build_runtime(\n'
      + '    config: &crate::config::AppConfig,\n'
      + '    _tools: &[Arc<dyn Tool>],\n'
      + ') -> Result<Arc<BbpDuplexRuntime>, String> {\n'
      + '    Runner::start();\n'
      + '    register_bbp_context_processors();\n'
      + '    // ...\n'
      + '}\n'
      + '\n'
      + '// 另一个真实调用点：demo_py/src/web/app.py（Python 经 PyO3 绑定，\n'
      + '// 先 set_config 再 start，触发 checkpointer_config 初始化）\n'
      + '# runner_config = RunnerConfig(distributed_mode=False, checkpointer_config=...)\n'
      + '# Runner.set_config(runner_config)\n'
      + '# await Runner.start()',
    java: {
      name: 'Runner.start()',
      location: 'MediaAgentBootstrap.java:129；SystemAgentBootstrap.java:245',
      def: 'openjiuwen_src/.../core/runner/Runner.java:106（代理至 RunnerImpl.start()）',
      returns: 'boolean（启动结果）',
    },
  },

{
    id: 'type-resource-mgr',
    module: '外部接口',
    name: 'ResourceMgr（资源管理器）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/runner/resource.rs:327',
    summary: '进程全局注册表：tool / sys_operation / agent / model / prompt / workflow / agent_group 与 MCP server 资源的注册与查询。',
    detail: 'Rust 侧 ResourceMgr 是 struct（结构体）+ impl 方法块：字段 + 方法，无继承。'
      + '它不是 Runner 的成员：Runner 是零大小单例，ResourceMgr 实例独立存在，由 Runner::global() 以 Arc<RwLock<ResourceMgr>> 全局共享一份'
      + '（Arc = 共享所有权，进程内只有一份实例；RwLock = 跨线程读写锁，注册表会被多处并发读写）。\n\n'
      + '职责：进程全局注册表，统一管理 tool / sys_operation / agent / model / prompt / workflow / agent_group / MCP server 资源的注册、查询与移除。\n\n'
      + '关键点：\n'
      + '1. tool / sys_operation / agent 三类都存入 TaggedRegistry，统一 id+tag 语义，查询走 TagMatchStrategy 匹配；\n'
      + '2. sys_operations 存活的 SysOperationRuntime 句柄（不只 card JSON），PyO3 的 SysOperation.fs().read_file() 桥可直接调运行时方法；\n'
      + '3. models / prompts 注册表 dormant——能力已下沉 foundation::llm / foundation::prompt，无当前 Rust 调用方；\n'
      + '4. MCP 工具以复合 id（serverId.serverName.toolName）注册，支持按 server 查询与重连刷新标记。',
    request: [],
    response: [],
    detailLinks: { TagMatchStrategy: 'type-tag-match-strategy', SysOperationRuntime: 'type-sys-operation-runtime' },
    fields: [
      { name: 'tools', type: 'TaggedRegistry<Arc<dyn Tool>>', typeLinks: { TaggedRegistry: 'type-misc-structs', Tool: 'type-tool-trait' }, desc: '工具注册表；AbilityManager::execute 的执行回退查询源' },
      { name: 'sys_operations', type: 'TaggedRegistry<Arc<SysOperationRuntime>>', typeLinks: { TaggedRegistry: 'type-misc-structs', SysOperationRuntime: 'type-sys-operation-runtime' }, desc: '系统操作注册表，存运行时句柄（PyO3 桥直接调异步方法）' },
      { name: 'agents', type: 'TaggedRegistry<AgentEntry>', typeLinks: { TaggedRegistry: 'type-misc-structs', AgentEntry: { id: 'type-misc-structs', def: 'AgentEntry' } }, desc: 'Agent 注册表（AgentEntry = AgentCard + 工厂）；Runner::run_agent 按 id 解析的来源', descLinks: { AgentCard: 'type-agent-card', AgentEntry: { id: 'type-misc-structs', def: 'AgentEntry' } } },
      { name: 'models', type: 'TaggedRegistry<Arc<Model>>', typeLinks: { TaggedRegistry: 'type-misc-structs', Model: 'type-model' }, desc: '模型注册表（dormant，能力已下沉 foundation::llm）' },
      { name: 'prompts', type: 'TaggedRegistry<Arc<PromptTemplate>>', typeLinks: { TaggedRegistry: 'type-misc-structs', PromptTemplate: 'type-prompt-template' }, desc: '提示词模板注册表（dormant，能力已下沉 foundation::prompt）' },
      { name: 'mcp_server_resources', type: 'HashMap<String, McpServerResource>', typeLinks: { McpServerResource: 'type-mcp-server-resource' }, desc: 'MCP server 资源：server_id → 存活 client + 注册点携带的 task 视图 + 已发现工具 id + 刷新时机' },
      { name: 'mcp_server_name_to_ids', type: 'HashMap<String, Vec<String>>', desc: 'server_name → server_id 列表，用于按名查找' },
    ],
    methods: [
      { name: 'new()', params: '无', returns: 'Self', desc: '创建空实例，七个注册表全部初始化' },
      { name: 'add_tool(tool, refresh)', params: 'Arc<dyn Tool>, bool', returns: '无', desc: '以 card name 注册（空 tag）；refresh 参数保留兼容、未使用' },
      { name: 'add_tool_with_tag(tool, tag)', params: 'Arc<dyn Tool>, &str', returns: '无', desc: '显式 tag 注册' },
      { name: 'add_tool_with_id(id, tool, tag)', params: '&str, Arc<dyn Tool>, &str', returns: '无', desc: '显式注册 id（MCP 用复合 id）' },
      { name: 'get_tool(name)', params: '&str', returns: 'Option<Arc<dyn Tool>>', desc: '按名查询（任意 tag）；AbilityManager::execute 的回退路径' },
      { name: 'get_tool_with_tag(name, query_tags, strategy)', params: '&str, &[String], TagMatchStrategy', returns: 'Option<Arc<dyn Tool>>', desc: '按名+tag+匹配策略查询' },
      { name: 'remove_tool(name, query_tags, strategy, skip_missing_tag)', params: '&str, &[String], TagMatchStrategy, bool', returns: 'Result<Option<Arc<dyn Tool>>, BaseError>', desc: '移除：Ok(Some) 已移除 / Ok(None) 跳过 / Err 失配且不跳过（ToolCardInvalid）' },
      { name: 'list_tools()', params: '无', returns: 'Vec<&str>', desc: '列出全部工具名' },
      { name: 'add_sys_operation(card)', params: 'SysOperationCard', paramsLinks: { SysOperationCard: 'type-sys-operation-card' }, returns: '无', desc: '由 card 构造 SysOperationRuntime 按 card.id 注册（空 tag）；PyO3 桥入口' },
      { name: 'add_sys_operation_with_tag(card, tag)', params: 'SysOperationCard, &str', paramsLinks: { SysOperationCard: 'type-sys-operation-card' }, returns: '无', desc: '显式 tag 注册' },
      { name: 'get_sys_operation(id)', params: '&str', returns: 'Option<Arc<SysOperationRuntime>>', returnsLinks: { SysOperationRuntime: 'type-sys-operation-runtime' }, desc: '按 id 查询（任意 tag）' },
      { name: 'get_sys_operation_with_tag(id, query_tags, strategy)', params: '&str, &[String], TagMatchStrategy', returns: 'Option<Arc<SysOperationRuntime>>', returnsLinks: { SysOperationRuntime: 'type-sys-operation-runtime' }, desc: '按 id+tag+策略查询' },
      { name: 'remove_sys_operation(id, query_tags, strategy, skip_missing_tag)', params: '&str, &[String], TagMatchStrategy, bool', returns: 'Result<Option<Arc<SysOperationRuntime>>, BaseError>', desc: '移除；失配且不跳过时报 SysOperationError' },
      { name: 'add_agent(card, factory, tag)', params: 'AgentCard, AgentFactory, &str', paramsLinks: { AgentCard: 'type-agent-card', AgentFactory: 'type-agent-factory' }, returns: '无', desc: '按 card.id 注册工厂（tag 可为空 = 全局桶）' },
      { name: 'get_agent(id, query_tags, strategy)', params: '&str, &[String], TagMatchStrategy', returns: 'Option<AgentEntry>', desc: '按 id+tag+策略查询' },
      { name: 'get_agent_by_id(id)', params: '&str', returns: 'Option<AgentEntry>', desc: '按 id 查询（任意 tag）；Runner::run_agent 的解析入口' },
      { name: 'remove_agent(id, query_tags, strategy, skip_missing_tag)', params: '&str, &[String], TagMatchStrategy, bool', returns: 'Result<Option<AgentEntry>, BaseError>', desc: '移除；失配且不跳过时报 RunnerError' },
      { name: 'list_agents()', params: '无', returns: 'Vec<&str>', desc: '列出全部 agent id' },
      { name: 'add_model(id, model, tag)', params: '&str, Arc<Model>, &str', paramsLinks: { Model: 'type-model' }, returns: '无', desc: '模型注册表（dormant，无当前调用方）' },
      { name: 'get_model(id)', params: '&str', returns: 'Option<Arc<Model>>', returnsLinks: { Model: 'type-model' }, desc: '按 id 查询（任意 tag）（dormant）' },
      { name: 'get_model_with_tag(id, query_tags, strategy)', params: '&str, &[String], TagMatchStrategy', returns: 'Option<Arc<Model>>', returnsLinks: { Model: 'type-model' }, desc: '按 id+tag+策略查询（dormant）' },
      { name: 'remove_model(id, query_tags, strategy, skip_missing_tag)', params: '&str, &[String], TagMatchStrategy, bool', returns: 'Result<Option<Arc<Model>>, BaseError>', desc: '移除；失配且不跳过时报 ParamError（dormant）' },
      { name: 'list_models()', params: '无', returns: 'Vec<&str>', desc: '列出全部 model id（dormant）' },
      { name: 'add_prompt(id, template, tag)', params: '&str, Arc<PromptTemplate>, &str', paramsLinks: { PromptTemplate: 'type-prompt-template' }, returns: '无', desc: '提示词模板注册表（dormant）' },
      { name: 'get_prompt(id)', params: '&str', returns: 'Option<Arc<PromptTemplate>>', returnsLinks: { PromptTemplate: 'type-prompt-template' }, desc: '按 id 查询（任意 tag）（dormant）' },
      { name: 'get_prompt_with_tag(id, query_tags, strategy)', params: '&str, &[String], TagMatchStrategy', returns: 'Option<Arc<PromptTemplate>>', returnsLinks: { PromptTemplate: 'type-prompt-template' }, desc: '按 id+tag+策略查询（dormant）' },
      { name: 'remove_prompt(id, query_tags, strategy, skip_missing_tag)', params: '&str, &[String], TagMatchStrategy, bool', returns: 'Result<Option<Arc<PromptTemplate>>, BaseError>', desc: '移除；失配且不跳过时报 ParamError（dormant）' },
      { name: 'list_prompts()', params: '无', returns: 'Vec<&str>', desc: '列出全部 prompt id（dormant）' },
      { name: 'add_workflow(workflow, tag)', params: '&serde_json::Value, &str', returns: 'Result<(), BaseError>', desc: 'BLOCKED 桩：workflow 引擎未下沉，恒返回 ConfigError' },
      { name: 'get_workflow(id, query_tags, strategy)', params: '&str, &[String], TagMatchStrategy', returns: 'Result<(), BaseError>', desc: 'BLOCKED 桩：恒返回 ConfigError' },
      { name: 'remove_workflow(id, query_tags, strategy, skip_missing_tag)', params: '&str, &[String], TagMatchStrategy, bool', returns: 'Result<(), BaseError>', desc: 'BLOCKED 桩：恒返回 ConfigError' },
      { name: 'add_agent_group(group, tag)', params: '&serde_json::Value, &str', returns: 'Result<(), BaseError>', desc: 'BLOCKED 桩：agentteams 运行时未下沉，恒返回 ConfigError' },
      { name: 'get_agent_group(id, query_tags, strategy)', params: '&str, &[String], TagMatchStrategy', returns: 'Result<(), BaseError>', desc: 'BLOCKED 桩：恒返回 ConfigError' },
      { name: 'remove_agent_group(id, query_tags, strategy, skip_missing_tag)', params: '&str, &[String], TagMatchStrategy, bool', returns: 'Result<(), BaseError>', desc: 'BLOCKED 桩：恒返回 ConfigError' },
      { name: 'generate_mcp_tool_id(server_id, server_name, tool_name)', params: '&str ×3', returns: 'String', desc: '生成 MCP 工具复合 id：serverId.serverName.toolName' },
      { name: 'mark_mcp_tool_server_needs_refresh(server_id)', params: '&str', returns: '无', desc: '标记重连后工具列表可能已变化' },
      { name: 'mcp_tool_server_needs_refresh(server_id)', params: '&str', returns: 'bool', desc: '查询刷新标记' },
      { name: 'get_mcp_tool(tool_name, server_id)', params: '&str ×2', returns: 'Option<Arc<dyn Tool>>', desc: '按 MCP server 查单个工具' },
      { name: 'get_mcp_tools(server_id)', params: '&str', returns: 'Vec<Arc<dyn Tool>>', desc: '该 server 注册的全部工具' },
      { name: 'get_mcp_tool_infos(tool_names, server_id)', params: '&[String], &str', returns: 'Vec<ToolInfo>', returnsLinks: { ToolInfo: 'type-tool-info' }, desc: '工具 function 描述；tool_names 为空时返回该 server 全部。返回 ToolInfo 而非 McpToolInfo：实现走注册表内 dyn Tool 的 card().tool_info()，不带 server_name' },
      { name: 'list_mcp_servers()', params: '无', returns: 'Vec<&str>', desc: '列出全部 MCP server id' },
      { name: 'release()', params: '无', returns: '无', desc: '清空全部注册表' },
    ],
    java: {
      name: 'ResourceMgr（类）',
      location: 'Runner.resourceMgr() 单例访问；实例创建于 RunnerImpl 构造内',
      def: 'openjiuwen_src/.../runner/resourcemanager/ResourceMgr.java:53',
      note: 'Java 直接持有实例引用，Rust 经 Arc<RwLock<ResourceMgr>> 全局共享。注册域一一对应（tools/sysOperations/agents/models/prompts/workflows/agentGroups + MCP server 资源）。',
    },
  },

{
    id: 'type-misc-structs',
    module: '内部数据结构',
    name: '零碎自定义数据结构（合集）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/runner/',
    summary: '资源注册表相关的配套小结构合集：TaggedRegistry / TagMatchStrategy / AgentEntry / McpServerResource 等，每项一段简短定义。',
    detail: '存放零碎的自定义数据结构（多与资源注册表配套），每项给出结构名、定义位置、一句话用途与代码骨架。后续新发现的零碎结构按需追加到本页。',
    request: [],
    response: [],
    defs: [
      {
        name: 'TaggedRegistry<T>',
        path: 'crates/openjiuwen-core/src/runner/resource.rs:63',
        desc: '框架自定义的 id+tag 注册容器（非 Rust 原生类型，底层 std HashMap）。agent / tool / sys_operation 三类注册表都由它承载。',
        code: 'pub struct TaggedRegistry<T> {\n    entries: HashMap<String, TaggedEntry<T>>, // id → 资源+标签\n}',
      },
      {
        name: 'TaggedEntry<T>',
        path: 'crates/openjiuwen-core/src/runner/resource.rs:56',
        desc: '注册表单个条目：资源值 + 标签集合（私有，仅 TaggedRegistry 内部使用）。',
        code: 'struct TaggedEntry<T> {\n    value: T,\n    tags: HashSet<String>,\n}',
      },
      {
        name: 'RemoveOutcome<T>',
        path: 'crates/openjiuwen-core/src/runner/resource.rs:47',
        desc: '带标签移除操作的三态结果，区分"id 不存在"与"存在但标签不匹配"，调用方可自定 skip_missing_tag 语义。',
        code: 'pub enum RemoveOutcome<T> {\n    Removed(T),   // 已移除并返回旧值\n    NotFound,     // 该 id 下无资源\n    TagMismatch,  // 资源存在但标签不匹配\n}',
      },
      {
        name: 'TagUpdateStrategy',
        path: 'crates/openjiuwen-core/src/common/tag_match_strategy.rs:63',
        desc: '更新标签策略：Merge = 合并，Replace = 替换。注意 Replace 的字符串值是 "isReplace"，默认 Merge。',
        code: 'pub enum TagUpdateStrategy { Merge, Replace }  // as_str: "merge" / "isReplace"',
      },
      {
        name: 'tag 常量',
        path: 'crates/openjiuwen-core/src/common/tag_match_strategy.rs:10',
        desc: '标签常量模块。',
        code: 'pub mod tag {\n    pub const ALL: &str = "*";            // 匹配所有资源\n    pub const GLOBAL: &str = "__global__"; // 无标签资源的默认标签\n    pub const ACTIVE: &str = "__active__";\n    pub const INACTIVE: &str = "__inactive__";\n}',
      },
      {
        name: 'tags_match()',
        path: 'crates/openjiuwen-core/src/common/tag_match_strategy.rs:103',
        desc: '标签匹配规则的唯一实现点（resource-manager 与 remote-client 都走这里）：query_tags 为空恒匹配；All 要求全命中，Any 命中其一。',
        code: 'pub fn tags_match(\n    resource_tags: &[String],\n    query_tags: &[String],\n    strategy: TagMatchStrategy,\n) -> bool',
      },
      {
        name: 'AgentEntry',
        path: 'crates/openjiuwen-core/src/runner/resource.rs:228',
        desc: '注册表里的 Agent 条目：身份卡 + 实例工厂。',
        code: 'pub struct AgentEntry {\n    pub card: AgentCard,\n    pub factory: AgentFactory,\n}\n// build() -> Box<dyn BaseAgent>：调用工厂构造新实例',
      },
    ],
  },

{
    id: 'type-duplex-controller',
    module: '内部类',
    name: 'DuplexController（duplex 控制器）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/duplexagent/duplex_controller.rs:83',
    summary: 'duplex 控制器组合器：以 stream 提供实时执行，以 invoke 收集流并返回批量结果。',
    detail: 'duplex 控制器：组装 scheduler 三件套（ParallelEventQueue / DuplexTaskScheduler / RoutingEventHandler），'
      + '暴露 matcher registry、实时流式入口和批量收集入口。\n\n'
      + '运行入口分工：\n'
      + '1. stream(inputs, session, stream_modes) 是实时入口，返回 ParallelControllerStream 供调用方逐块消费；它根据 parallel_session_queries 配置选择 stream_parallel 或 stream_non_parallel；\n'
      + '2. invoke(inputs, session) 是批量入口，等待流结束、收集全部输出 chunk，再返回 task_completion 类型的 ControllerOutput；\n'
      + '3. 两者不是两套任务执行逻辑：事件发布、路由、调度与 task 执行都建立在流式机制上。当前 Rust 的 invoke 直接调用 stream_parallel，而不经过公开 stream 的配置分流，因此固定使用并行流路径。\n\n'
      + '与 AsyncMcpTool 的关系：AsyncTaskKwargs.controller 即本类型——'
      + 'invoke_with_kwargs 的 task 模式需要 controller（lookup_session 按 session_id 解析 TaskScopedAgentSessionApi、'
      + '管理 UA 原子性与事件分发）。\n\n'
      + 'host_agent 是宿主 agent 的 Weak 回引（DuplexReActAgent::init 绑定一次）：'
      + '进度发布方靠它解析宿主的 ProgressQueryFormatterSource 定制 U* 文案；Weak 打破宿主→控制器所有权环。',
    detailLinks: {
      ParallelEventQueue: 'type-parallel-event-queue',
      DuplexTaskScheduler: 'type-duplex-task-scheduler',
      RoutingEventHandler: 'type-routing-event-handler',
      'matcher registry': 'type-matcher-registry',
      AsyncMcpTool: 'type-async-mcp-tool',
      AsyncTaskKwargs: { id: 'type-async-mcp-tool', def: 'AsyncTaskKwargs' },
      TaskScopedAgentSessionApi: 'type-task-scoped-agent-session-api',
      DuplexReActAgent: 'type-duplex-react-agent',
      'stream(inputs, session, stream_modes)': { id: 'type-duplex-controller', method: 'stream(inputs, session, stream_modes)' },
      'invoke(inputs, session)': { id: 'type-duplex-controller', method: 'invoke(inputs, session)' },
      ParallelControllerStream: 'type-parallel-controller-stream',
    },
    reviewed: true,
    request: [],
    response: [],
    fields: [
      { name: 'card', type: 'AgentCard', typeLinks: { AgentCard: 'type-agent-card' }, desc: '所属 agent 身份卡' },
      { name: 'config', type: 'Arc<RwLock<DuplexControllerConfig>>', typeLinks: { DuplexControllerConfig: 'type-duplex-controller-config' }, desc: '共享可变控制器配置（set_config 对事件处理器可见）' },
      { name: 'ability_manager', type: 'Arc<DuplexAbilityManager>', typeLinks: { DuplexAbilityManager: 'type-duplex-ability-manager' }, desc: 'duplex 能力管理器' },
      { name: 'context_engine', type: 'Arc<Mutex<ContextEngine>>', typeLinks: { ContextEngine: 'type-context-engine' }, desc: '上下文引擎' },
      { name: 'task_manager', type: 'Arc<AsyncTaskManager>', typeLinks: { AsyncTaskManager: 'type-async-task-manager' }, desc: '异步任务管理器' },
      { name: 'event_queue', type: 'Arc<ParallelEventQueue>', typeLinks: { ParallelEventQueue: 'type-parallel-event-queue' }, desc: '并行事件队列' },
      { name: 'task_scheduler', type: 'Arc<DuplexTaskScheduler>', typeLinks: { DuplexTaskScheduler: 'type-duplex-task-scheduler' }, desc: '任务调度器' },
      { name: 'event_handler', type: 'Arc<Mutex<Option<Arc<dyn EventHandler>>>>', typeLinks: { EventHandler: 'type-event-handler' }, desc: '路由事件处理器（set_event_handler 挂载）' },
      { name: 'matcher_registry', type: 'Arc<MatcherRegistry>', typeLinks: { MatcherRegistry: 'type-matcher-registry' }, desc: 'task matcher 注册表' },
      { name: 'session_ua_gate', type: 'Arc<SessionUaGate>', typeLinks: { SessionUaGate: 'type-session-ua-gate' }, desc: 'UA 原子性闸门' },
      { name: 'ua_commit_listener', type: 'Arc<RwLock<Arc<dyn UaCommitListener>>>', typeLinks: { UaCommitListener: 'type-ua-commit-listener' }, desc: 'UA 提交监听器' },
      { name: 'started', type: 'Arc<Mutex<bool>>', desc: '启动标志' },
      { name: 'host_agent', type: 'OnceLock<Weak<dyn DuplexHostAgent>>', typeLinks: { DuplexHostAgent: 'type-duplex-host-agent' }, desc: '宿主 agent 的 Weak 回引（bind_host_agent 绑定一次）' },
    ],
    methods: [
      { name: 'new(card, config, ability_manager, context_engine)', params: 'AgentCard, DuplexControllerConfig, Arc<DuplexAbilityManager>, ContextEngine', paramsLinks: { AgentCard: 'type-agent-card', DuplexControllerConfig: 'type-duplex-controller-config', DuplexAbilityManager: 'type-duplex-ability-manager', ContextEngine: 'type-context-engine' }, returns: 'Self', desc: '组装三件套并初始化全部字段' },
      { name: 'start()', params: '无', returns: '()', desc: '启动调度器与事件队列（async）' },
      { name: 'stop()', params: '无', returns: '()', desc: '停止（async）' },
      { name: 'set_event_handler(handler)', params: 'Arc<dyn EventHandler>', paramsLinks: { EventHandler: 'type-event-handler' }, returns: '()', desc: '挂载路由事件处理器（async）' },
      { name: 'stream(inputs, session, stream_modes)', params: 'InputEvent, Arc<TaskScopedAgentSessionApi>, Option<Vec<StreamMode>>', paramsLinks: { StreamMode: 'type-stream-mode', InputEvent: 'type-input-event', TaskScopedAgentSessionApi: 'type-task-scoped-agent-session-api' }, returns: 'Result<ParallelControllerStream, BaseError>', returnsLinks: { ParallelControllerStream: 'type-parallel-controller-stream' }, desc: '实时入口：按 parallel_session_queries 配置选择并行或非并行路径，立即返回可逐块消费的流' },
      { name: 'invoke(inputs, session)', params: 'InputEvent, Arc<TaskScopedAgentSessionApi>', paramsLinks: { InputEvent: 'type-input-event', TaskScopedAgentSessionApi: 'type-task-scoped-agent-session-api' }, returns: 'Result<ControllerOutput, BaseError>', desc: '批量入口：当前直接打开 stream_parallel，读完全部 chunk 后返回 task_completion ControllerOutput；不经过 stream 的配置分流' },
      { name: 'add_matcher(matcher) / add_matcher_with_priority / remove_matcher', params: 'Arc<dyn TaskMatcher>, i32 / &str', paramsLinks: { TaskMatcher: 'type-task-matcher' }, returns: '&Self', desc: 'matcher 注册/移除（链式）' },
      { name: 'card()', params: '无', returns: '&AgentCard', returnsLinks: { AgentCard: 'type-agent-card' }, desc: '身份卡' },
      { name: 'config() / set_config(config)', params: 'DuplexControllerConfig', paramsLinks: { DuplexControllerConfig: 'type-duplex-controller-config' }, returns: 'DuplexControllerConfig / ()', returnsLinks: { DuplexControllerConfig: 'type-duplex-controller-config' }, desc: '配置读写；set_config 会传播到事件处理器' },
      { name: 'lookup_session(session_id)', params: '&str', returns: 'Option<Arc<TaskScopedAgentSessionApi>>', returnsLinks: { TaskScopedAgentSessionApi: 'type-task-scoped-agent-session-api' }, desc: '按 id 解析 session（AsyncMcpTool kwargs 用它填 session）' },
      { name: 'ability_manager() / context_engine() / task_manager() / event_queue() / task_scheduler() / matcher_registry() / session_ua_gate() / event_handler()', params: '无', returns: '对应组件引用', desc: '各组件访问器' },
      { name: 'ua_commit_listener() / set_ua_commit_listener(listener)', params: 'Arc<dyn UaCommitListener>', paramsLinks: { UaCommitListener: 'type-ua-commit-listener' }, returns: 'Arc<dyn UaCommitListener> / ()', returnsLinks: { UaCommitListener: 'type-ua-commit-listener' }, desc: 'UA 提交监听器读写（async）' },
      { name: 'wire_ua_atomicity(react_loop)', params: 'Option<&ReactLoop>', paramsLinks: { ReactLoop: 'type-react-loop' }, returns: '()', desc: '接线 UA 原子性（async）' },
      { name: 'add_task_executor(...)', params: '—', returns: '()', desc: '注册任务执行器（async）' },
      { name: 'host_agent()', params: '无', returns: 'Option<Arc<dyn DuplexHostAgent>>', returnsLinks: { DuplexHostAgent: 'type-duplex-host-agent' }, desc: '升级 Weak 回引取宿主' },
    ],
    examplesTitle: '详解',
    examples: [
      {
        text: '以下是 publish_mcp_async_task_progress 的详解（实现 duplex_controller.rs:1596，DuplexControllerApi 的三个发布方法之一）——① 构造合成 InputEvent（见 McpAsyncTaskProgressPayload 页）、② sync_publish 同步入队。',
        links: { publish_mcp_async_task_progress: { id: 'type-duplex-controller-api', method: 'publish_mcp_async_task_progress(session, payload, query_formatter)' }, DuplexControllerApi: 'type-duplex-controller-api' },
      },
      {
        exId: 'pmp-1',
        text: '**① 构造合成 InputEvent**\nto_input_event_with_formatter(payload, query_formatter) 的完整展开见 McpAsyncTaskProgressPayload 页详解（query 文本构造 + metadata 打标）。',
        links: { to_input_event_with_formatter: { id: 'type-mcp-async-task-progress-payload', ex: 'tief-detail' }, McpAsyncTaskProgressPayload: 'type-mcp-async-task-progress-payload' },
      },
      {
        exId: 'pmp-2',
        text: '**② sync_publish 同步入队**\nsync_publish(session, event)（duplex_controller.rs:814）：克隆 event_queue / task_scheduler / event_handler / started / config 后经 publish_synthetic_event 投递——handler 稍后在调度线程处理，方法立即返回（fire-and-forget）。',
        code: 'fn sync_publish(&self, session: &Arc<TaskScopedAgentSessionApi>, event: InputEvent) {\n    let agent_id = self.card.id().to_string();\n    let session_id = session.session_id().to_string();\n    let task_scoped_session = Arc::clone(session);\n    let event_queue = Arc::clone(&self.event_queue);\n    let task_scheduler = Arc::clone(&self.task_scheduler);\n    let event_handler = Arc::clone(&self.event_handler);\n    let started = Arc::clone(&self.started);\n    let config = self.config.read().unwrap().clone();\n    let fut = Self::publish_synthetic_event(\n        event_queue, task_scheduler, event_handler, started,\n        config, agent_id, session_id, task_scoped_session, event,\n    );\n    match tokio::runtime::Handle::try_current() {\n        Ok(handle) => {\n            if handle.runtime_flavor() == tokio::runtime::RuntimeFlavor::CurrentThread {\n                handle.spawn(fut);   // current-thread 下 block_in_place 会 panic，改 spawn\n            } else {\n                tokio::task::block_in_place(|| { handle.block_on(fut); });\n            }\n        }\n        _ => { /* 无 runtime：同步投递 */ }\n    }\n}',
      },
    ],

    java: {
      name: 'DuplexController（类，extends Controller implements DuplexControllerApi）',
      location: 'DuplexReActAgent.configure 时创建并注入',
      def: 'openjiuwen_extension/.../core/duplexagent/DuplexController.java:59',
      note: '字段与职责一一对应；Rust 侧 host 回引用 Weak 替代 Java 的全局注册表反向查找。',
    },
  },

{
    id: 'type-task-scoped-agent-session-api',
    module: '外部接口',
    name: 'TaskScopedAgentSessionApi（task 级 session 门面）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/session/task_scoped_agent_session_api.rs:25',
    summary: 'AgentSessionApi 之上的扩展层 session 门面：task 级流路由、attrs KV、preRun hooks、Builder 构造。',
    detail: 'AgentSessionApi 之上的扩展层 session 门面：task 级流路由（task_writers 按 task_id 绑定 StreamWriter）、'
      + '延迟 checkpoint、attrs KV、preRun hooks、Builder/create 构造与流重开。\n\n'
      + 'AsyncMcpTool 的 AsyncTaskKwargs.session 即本类型：异步 task 的进度/结果经绑定的 task writer 流回前端。',
    detailLinks: {
      AgentSessionApi: 'type-agent-session-api',
      StreamWriter: 'type-stream-writer',
      AsyncMcpTool: 'type-async-mcp-tool',
      AsyncTaskKwargs: { id: 'type-async-mcp-tool', def: 'AsyncTaskKwargs' },
    },
    reviewed: true,
    request: [],
    response: [],
    fields: [
      { name: 'inner', type: 'Arc<AgentSessionApi>', link: 'type-agent-session-api', desc: '底层 AgentSessionApi（pre_run / 流通道等基础能力）' },
      { name: 'task_writers', type: 'Mutex<HashMap<String, StreamWriter>>', typeLinks: { StreamWriter: 'type-stream-writer' }, desc: 'task_id → 流写入器（task 级流路由）' },
      { name: 'current_task_id', type: 'Mutex<Option<String>>', desc: '当前 task id' },
      { name: 'attrs', type: 'Mutex<HashMap<String, serde_json::Value>>', desc: '扩展属性 KV' },
      { name: 'pre_run_hooks', type: 'Mutex<Vec<TaskScopedPreRunHook>>', desc: 'pre_run 后置钩子' },
    ],
    methods: [
      { name: 'builder()', params: '无', returns: 'TaskScopedAgentSessionApiBuilder', desc: '流式构造入口' },
      { name: 'create(session_id, envs, card)', params: 'Option<&str>, Option<&HashMap<String, Value>>, AgentCard', paramsLinks: { AgentCard: { id: 'type-agent-session-api', def: 'AgentCard（会话层枚举）' } }, returns: 'Self', desc: '便捷构造；使用默认流模式' },
      { name: 'create_with_stream_modes(session_id, envs, card, stream_modes)', params: 'Option<&str>, Option<&HashMap<String, Value>>, AgentCard, Vec<StreamMode>', paramsLinks: { AgentCard: { id: 'type-agent-session-api', def: 'AgentCard（会话层枚举）' } }, returns: 'Self', desc: '便捷构造；显式指定流模式' },
      { name: 'from_inner(inner) / new(...)', params: 'Arc<AgentSessionApi>', paramsLinks: { AgentSessionApi: 'type-agent-session-api' }, returns: 'Self', desc: '包装已有 AgentSessionApi' },
      { name: 'session_id()', params: '无', returns: '&str', desc: 'session id' },
      { name: 'get_inner() / inner_arc()', params: '无', returns: '&AgentSessionApi / Arc<AgentSessionApi>', returnsLinks: { AgentSessionApi: 'type-agent-session-api' }, desc: '取底层 session' },
      { name: 'get_attr / get_attr_or / get_attr_typed / put_attr / get_attrs / has_attr', params: 'key 等', returns: 'Option<Value> / Value / T / HashMap', desc: 'attrs KV 读写' },
      { name: 'add_pre_run_hook(hook)', params: 'TaskScopedPreRunHook', returns: '无', desc: '追加 pre_run 钩子' },
      { name: 'pre_run(inputs)', params: 'Option<&serde_json::Value>', returns: 'Result<bool, BaseError>', desc: '先跑 inner.pre_run 再依次执行钩子（async）' },
      { name: 'bind_task_writer / bind_stream_task_writer / unbind_task_writer(task_id)', params: '&str；bind_task_writer 另传 StreamWriter', paramsLinks: { StreamWriter: 'type-stream-writer' }, returns: '无', desc: 'task 级流写入器绑定/解绑' },
      { name: 'set_current_task(task_id) / clear_current_task() / current_task_id()', params: 'Option<&str>', returns: '无 / Option<String>', desc: '当前 task id 管理' },
    ],
    examples: [
      {
        text: 'Builder 可以同时注册 attrs、StreamMode 和 pre_run hook；绑定 task writer 后，write_stream 会根据 current_task_id 路由本 task 的 OutputSchema。',
        links: { TaskScopedAgentSessionApi: 'type-task-scoped-agent-session-api', StreamMode: 'type-stream-mode', OutputSchema: 'type-output-schema', 'pre_run hook': 'type-task-scoped-agent-session-api' },
        code: 'use std::sync::{Arc, atomic::{AtomicBool, Ordering}};\nuse openjiuwen_core::session::TaskScopedAgentSessionApi;\nuse openjiuwen_core::session::{OutputSchema, StreamMode};\nuse serde_json::json;\n\nlet hook_called = Arc::new(AtomicBool::new(false));\nlet hook_flag = Arc::clone(&hook_called);\nlet session = TaskScopedAgentSessionApi::builder()\n    .session_id("conversation-001")\n    .stream_modes(vec![StreamMode::Output])\n    .attr("deviceId", json!("device-01"))\n    .on_pre_run(Arc::new(move |session, _inputs| {\n        if session.has_attr("deviceId") {\n            hook_flag.store(true, Ordering::SeqCst);\n        }\n    }))\n    .build();\n\nlet mut receiver = session\n    .take_stream_receiver()\n    .expect("receiver can only be taken once");\nsession.bind_stream_task_writer("task-001");\nsession.set_current_task(Some("task-001"));\n\nlet inputs = json!({"query": "查询天气"});\nlet first_pre_run = session.pre_run(Some(&inputs)).await?;\nassert!(first_pre_run);\nassert!(hook_called.load(Ordering::SeqCst));\n\nsession\n    .write_stream(OutputSchema::answer("任务 001 的回答"))\n    .await?;\nsession.clear_current_task();\nsession.unbind_task_writer("task-001");\n\nlet frame = receiver.recv().await.expect("one task frame");\nprintln!("{frame:?}");',
      },
    ],
    java: {
      name: 'TaskScopedAgentSessionApi（final class，extends AgentSessionApi）',
      location: 'SystemAgentService 请求链创建（AsyncMcpTool kwargs.session）',
      def: 'openjiuwen_extension/.../core/session/TaskScopedAgentSessionApi.java:34',
      note: '门面职责对应；Rust 侧用组合（inner: Arc<AgentSessionApi>）替代继承。',
    },
  },

{
    id: 'type-sys-operation-card',
    module: '内部数据结构',
    name: 'SysOperationCard（系统操作卡）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/sys_operation/card.rs:15',
    summary: '系统操作的配置元数据卡：id + 操作模式（Local/Sandbox）+ work_config 工作目录配置。',
    detail: '系统操作的配置元数据卡。\n\n'
      + 'work_config 为 JSON 配置（常用 key：work_dir——Runtime 构造时从中解析工作目录）。\n\n'
      + 'ResourceMgr.add_sys_operation 用它构造 SysOperationRuntime 注册。',
    request: [],
    response: [],
    fields: [
      { name: 'id', type: 'String', desc: '卡片唯一标识（Uuid v4）' },
      { name: 'mode', type: 'OperationMode', desc: '操作模式：Local（本机）或 Sandbox（沙箱）' },
      { name: 'work_config', type: 'serde_json::Value', desc: '工作配置 JSON（如 work_dir）' },
    ],
    methods: [
      { name: 'new(mode, work_config)', params: 'OperationMode, serde_json::Value', returns: 'Self', desc: '创建卡片，id 自动生成 Uuid v4' },
    ],
    defsTitle: '相关结构定义',
    defs: [
      {
        name: 'OperationMode',
        path: 'crates/openjiuwen-core/src/sys_operation/card.rs:8',
        desc: '操作模式枚举：Local / Sandbox。',
        code: 'pub enum OperationMode {\n    Local,\n    Sandbox,\n}',
      },
    ],
    java: {
      name: 'SysOperationCard（类，extends BaseCard）',
      location: 'addSysOperation 注册路径',
      def: 'openjiuwen_src/.../core/sysop/SysOperationCard.java:41',
      note: '字段对应；Rust 侧不继承 BaseCard（id 直接平铺）。',
    },
  },

{
    id: 'type-sys-operation-runtime',
    module: '内部类',
    name: 'SysOperationRuntime（系统操作运行时）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/sys_operation/runtime.rs:73',
    summary: '系统操作运行时：持卡 + 解析后的 work_dir，提供文件读写/列举/搜索/代码命令执行。',
    detail: '系统操作运行时：持有 SysOperationCard 与解析出的 work_dir。\n\n'
      + 'PyO3 桥的 SysOperation.fs().read_file() 直接调本运行时的异步方法——ResourceMgr.sys_operations 存的就是 Arc<SysOperationRuntime> 存活句柄（不只 card JSON）。\n\n'
      + '路径安全：文件操作先经 resolve_path 相对 work_dir 解析；work_dir 未配置时按原路径。',
    request: [],
    response: [],
    fields: [
      { name: 'card', type: 'SysOperationCard', link: 'type-sys-operation-card', desc: '配置卡' },
      { name: 'work_dir', type: 'Option<PathBuf>', desc: '从 card.work_config.work_dir 解析的工作目录' },
    ],
    methods: [
      { name: 'new(card)', params: 'SysOperationCard', returns: 'Self', desc: '构造并解析 work_dir' },
      { name: 'work_dir()', params: '无', returns: 'Option<&Path>', desc: '工作目录' },
      { name: 'read_file(path, encoding)', params: '&str, &str', returns: 'Result<ReadFileOutcome, BaseError>', desc: '读文件（spawn_blocking，返回 path/content/mode）' },
      { name: 'write_file(path, content)', params: '&str, String', returns: 'Result<WriteFileOutcome, BaseError>', desc: '写文件（自动建父目录，overwrite 模式）' },
      { name: 'write_file_sync(path, content)', params: '&str, String', returns: 'Result<WriteFileOutcome, BaseError>', desc: '同步变体（供 context-processor offload 路径）' },
      { name: 'list_files(path)', params: '&str', returns: 'Result<Vec<FileEntry>, BaseError>', desc: '列举目录（FileEntry：path/name/is_dir/size）' },
      { name: 'search_files(...)', params: '—', returns: 'Result<..., BaseError>', desc: '搜索文件' },
      { name: 'execute_code(...)', params: '—', returns: 'Result<..., BaseError>', desc: '执行代码（按 mode 本地/沙箱）' },
      { name: 'execute_cmd(...)', params: '—', returns: 'Result<..., BaseError>', desc: '执行命令' },
    ],
  },

{
    id: 'type-agent-card',
    module: '外部数据结构',
    name: 'AgentCard（agent 身份卡）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/single_agent/agent_card.rs:34',
    summary: '可序列化的 agent 身份与能力契约：保存稳定 id、展示信息及输入/输出 schema，并可转换为 ToolInfo。',
    detail: 'AgentCard 是 agent 的“身份与能力说明书”，不是会调用模型或执行工具的 Agent 实例。它把身份元数据 BaseCard 与可选输入/输出参数描述放在一起，供 Runner 注册与查找、Controller 标识宿主、Session 保存 agent 信息以及 A2A / 工具化能力暴露等路径复用。\n\n'
      + '身份字段分工：id 是运行时稳定标识，应在同一资源域内唯一且不要随展示文案变化；name 是面向调用方和模型展示的名称；description 说明能力。Rust 通过 base 字段组合 BaseCard，而不是继承它；#[serde(flatten)] 会把 id、name、description 序列化到 AgentCard 顶层，不会产生 base 子对象。\n\n'
      + 'input_params 与 output_params 保存 serde_json::Value，通常应传 JSON object 形式的 JSON Schema。它们只是元数据：setter 不验证 schema，也不会让 invoke 自动校验业务输入或输出。None 在序列化时省略；get_*_as_map 只接受 Object 并返回 clone，None、字符串、数组、数字等都归一化为空对象 {}。\n\n'
      + 'tool_info() 用 name、description 和归一化后的 input_params 构造 ToolInfo，使该 agent 能作为 function/tool 被模型或远端调用方发现。它不会把 id 或 output_params 放进 ToolInfo，因此注册身份与工具调用名是两个不同概念；工具名来自 name。\n\n'
      + 'AgentCard 派生 Clone、Serialize、Deserialize 和 PartialEq。DuplexReActAgent 构造时会把 card clone 给 DuplexController，所以后续修改构造前的另一份 clone 不会自动同步到已构造的 Agent。完整构造步骤可跳转到“构造 AgentCard”页面。',
    detailLinks: {
      BaseCard: 'type-base-card',
      Runner: 'runner-instantiate',
      Controller: 'type-duplex-controller',
      Session: 'type-session',
      A2A: 'type-a2a-capable-remote-agent',
      ToolInfo: 'type-tool-info',
      invoke: { id: 'type-base-agent', method: 'invoke(inputs, session)' },
      DuplexReActAgent: 'type-duplex-react-agent',
      DuplexController: 'type-duplex-controller',
      '构造 AgentCard': 'fn-chain-build-agent-card',
    },
    fresh: true,
    reviewed: true,
    request: [],
    response: [],
    fields: [
      { name: 'base', type: 'BaseCard', link: 'type-base-card', desc: '身份基卡，包含 id / name / description；serde flatten 后三个字段位于 AgentCard JSON 顶层' },
      { name: 'input_params', type: 'Option<serde_json::Value>', desc: '建议保存 object 形式的输入 JSON Schema；None 时不序列化。仅描述调用契约，不自动校验 invoke 输入', descLinks: { invoke: { id: 'type-base-agent', method: 'invoke(inputs, session)' } } },
      { name: 'output_params', type: 'Option<serde_json::Value>', desc: '建议保存 object 形式的输出 JSON Schema；None 时不序列化。当前 tool_info() 不使用它', descLinks: { 'tool_info()': { id: 'type-agent-card', method: 'tool_info()' } } },
    ],
    methods: [
      { name: 'new(id, name, description)', params: '&str, &str, &str', returns: 'Self', desc: '调用 BaseCard::with_id 保存三个身份字段，并把 input_params / output_params 初始化为 None', descLinks: { 'BaseCard::with_id': { id: 'type-base-card', method: 'with_id(id, name, description)' } } },
      { name: 'id() / name() / description()', params: '无', returns: '&str', desc: '借用读取 base 中的稳定 id、展示名与能力说明，不产生 clone' },
      { name: 'input_params() / output_params()', params: '无', returns: 'Option<&Value>', desc: '借用读取原始参数描述；保留非 object 值，不执行归一化' },
      { name: 'set_input_params(params) / set_output_params(params)', params: 'Option<Value>', returns: '()', desc: '整体替换或清除参数描述；不合并字段，也不检查 JSON Schema 合法性' },
      { name: 'get_input_params_as_map() / get_output_params_as_map()', params: '无', returns: 'Value', desc: '返回独立 JSON object：Object→clone，其余值（包括 None）→{}；修改返回值不会反写 card' },
      { name: 'tool_info()', params: '无', returns: 'ToolInfo', returnsLinks: { ToolInfo: 'type-tool-info' }, desc: '等价于 ToolInfo::new(name, description, get_input_params_as_map())；type 为 function，不包含 id 和 output_params' },
    ],
    methodsNote: 'resolve_params 是私有辅助函数，只有 Object 会被保留。Rust 无法承载 Java AgentCard 接受的 Class<?> 类型令牌，因此 Java 的 $javaClass 分支在 Rust 中没有生产者；非 object 一律按空对象处理。',
    defsTitle: '字段进入运行时的位置',
    defs: [
      {
        name: '身份与能力映射',
        path: 'crates/openjiuwen-core/src/single_agent/agent_card.rs:48',
        desc: '同一张卡同时服务于运行时身份与工具能力描述，但各消费者读取的字段不同。',
        code: '运行时注册 / 路由  → id（并可读取整张 card）\n界面与模型展示      → name + description\nToolInfo.parameters → input_params object\nAgentCard JSON      → id/name/description + 可选 input_params/output_params\nToolInfo            → 不包含 id、output_params',
      },
    ],
    examples: [
      {
        text: '构造身份卡并声明输入、输出 schema。schema 是描述信息，业务实现仍需自行校验输入；tool_info 只采用输入 schema。',
        links: { ToolInfo: 'type-tool-info', '构造 AgentCard': 'fn-chain-build-agent-card' },
        code: 'use openjiuwen_core::agents::AgentCard;\nuse serde_json::json;\n\nlet mut card = AgentCard::new(\n    "weather-agent",\n    "Weather Agent",\n    "查询指定城市的天气",\n);\ncard.set_input_params(Some(json!({\n    "type": "object",\n    "properties": {\n        "city": { "type": "string" }\n    },\n    "required": ["city"]\n})));\ncard.set_output_params(Some(json!({\n    "type": "object",\n    "properties": {\n        "summary": { "type": "string" }\n    }\n})));\n\nlet callable = card.tool_info();\nassert_eq!(callable.name, "Weather Agent");\nassert_eq!(card.id(), "weather-agent");',
      },
    ],
    java: {
      name: 'AgentCard（类，extends BaseCard）',
      location: 'addAgent / Runner.runAgent 解析路径',
      def: 'openjiuwen_src/.../core/singleagent/schema/AgentCard.java:29',
      note: 'Rust 侧以组合替代继承：flatten 内嵌 BaseCard；resolveParams 的 Class<?> 分支无 Rust 生产者（parity no-op）。',
    },
  },

{
    id: 'type-model',
    module: '内部类',
    name: 'Model（统一 LLM 调用入口）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/models/model.rs:24',
    summary: '统一 LLM 调用入口：按配置创建 ModelClient，提供 invoke（批量）与 stream 接口。',
    detail: '统一 LLM 调用入口：\n'
      + '1. 按 ModelClientConfig 创建 BaseModelClient（create_model_client）；\n'
      + '2. invoke / stream 代理给 client；\n'
      + '3. with_client 可注入预建 client（测试桩用）。\n\n'
      + 'ResourceMgr.models 注册表（dormant）存的即 Arc<Model>。',
    request: [],
    response: [],
    fields: [
      { name: 'model_config', type: 'ModelRequestConfig', desc: '请求配置（默认值兜底）' },
      { name: 'model_client_config', type: 'ModelClientConfig', desc: 'client 配置（决定用哪个 ModelClient）' },
      { name: 'client', type: 'Box<dyn BaseModelClient>', desc: '实际 LLM 调用代理' },
    ],
    methods: [
      { name: 'new(model_client_config, model_config)', params: 'ModelClientConfig, Option<ModelRequestConfig>', returns: 'Result<Self, BaseError>', desc: '按配置创建 client' },
      { name: 'with_client(client, config, model_config)', params: 'Box<dyn BaseModelClient>, ModelClientConfig, Option<ModelRequestConfig>', returns: 'Self', desc: '注入预建 client（测试/桩）' },
      { name: 'invoke(model, messages, tools)', params: '&str, &[BaseMessage], Option<&[ToolInfo]>', returns: 'Result<AssistantMessage, BaseError>', desc: '非流式调用' },
      { name: 'stream(model, messages, tools)', params: '&str, &[BaseMessage], Option<&[ToolInfo]>', returns: 'Pin<Box<dyn Stream<Item = AssistantMessageChunk> + Send>>', desc: '流式调用' },
      { name: 'invoke_with_config / stream_with_config(...)', params: '附加 ModelRequestConfig 覆盖', returns: '同 invoke / stream', desc: '带请求配置的调用' },
      { name: 'invoke_default(messages, tools)', params: '&[BaseMessage], Option<&[ToolInfo]>', returns: 'Result<AssistantMessage, BaseError>', desc: '用默认模型调用' },
      { name: 'model_name()', params: '无', returns: '&str', desc: '当前模型名' },
    ],
    java: {
      name: 'Model（类）',
      location: 'ResourceMgr.addModel 注册（dormant）',
      def: 'openjiuwen_src/.../core/foundation/llm/Model.java:46',
      note: '职责对应；Rust 侧存 eager Arc<Model>。',
    },
  },

{
    id: 'type-prompt-template',
    module: '内部数据结构',
    name: 'PromptTemplate（提示词模板）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/models/prompt_template.rs:7',
    summary: '带 {占位符} 的提示词模板：format 用值映射替换占位，缺失保留原样。',
    detail: '带 {key} 占位符的提示词模板。\n\n'
      + 'format 规则：values 为 JSON object 时逐 key 替换 {key}；缺失的 key 保留原样（不报错）；非字符串值 to_string 后替换。\n\n'
      + 'ResourceMgr.prompts 注册表（dormant）存的即 Arc<PromptTemplate>。',
    request: [],
    response: [],
    fields: [
      { name: 'content', type: 'String', desc: '模板原文（含 {占位符}）' },
    ],
    methods: [
      { name: 'new(content)', params: '&str', returns: 'Self', desc: '创建模板' },
      { name: 'format(values)', params: '&serde_json::Value', returns: 'Self', desc: '替换 {key} 占位；缺失保留原样' },
      { name: 'content()', params: '无', returns: '&str', desc: '读模板内容' },
    ],

    java: {
      name: 'PromptTemplate（类）',
      location: 'ResourceMgr.addPrompt 注册（dormant）',
      def: 'openjiuwen_src/.../core/foundation/prompt/PromptTemplate.java:26',
      note: '占位符语义一致。',
    },
  },

{
    id: 'type-tag-match-strategy',
    module: '内部数据结构',
    name: 'TagMatchStrategy（标签匹配策略）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/common/tag_match_strategy.rs:27',
    summary: '查询多标签匹配策略枚举：All（须全部命中）/ Any（命中其一）；tags_match 的唯一规则点。',
    detail: '查询时多标签匹配策略枚举：\n'
      + '1. All：资源必须包含全部查询标签；\n'
      + '2. Any：命中任一查询标签即可。\n\n'
      + 'as_str 为 "all" / "any"（serde 小写序列化）；Default 为 All。\n\n'
      + '配套的 tags_match(resource_tags, query_tags, strategy) 是标签匹配规则的唯一实现点（resource-manager 与 remote-client 都走它）：query_tags 为空恒匹配。',
    request: [],
    response: [],
    methods: [
      { name: 'as_str()', params: '无', returns: '&\'static str', desc: '"all" / "any"' },
      { name: 'from_str(s)', params: '&str', returns: 'Option<Self>', desc: '小写解析；未知返回 None' },
      { name: 'default()', params: '无', returns: 'Self', desc: 'All' },
    ],
  },

{
    id: 'type-agent-factory',
    module: '内部数据结构',
    name: 'AgentFactory（agent 实例工厂）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/single_agent/base.rs:26',
    summary: '类型别名：Arc<dyn Fn() -> Box<dyn BaseAgent>>——每次 runAgent 调用工厂取全新实例。',
    detail: 'agent 实例工厂的类型别名：闭包每次调用产出全新 Box<dyn BaseAgent>。\n\n'
      + '语义：\n'
      + '1. 每次 runAgent 调用工厂取全新实例；\n'
      + '2. 注册表本身从不调用它——由 Runner 调度路径（into_agent / AgentEntry::build）调用。\n\n'
      + 'ResourceMgr.add_agent 用它注册。',
    request: [],
    response: [],
    defs: [
      {
        name: 'AgentFactory（类型别名）',
        path: 'crates/openjiuwen-core/src/single_agent/base.rs:26',
        desc: '闭包式工厂：Arc 共享 + Send + Sync。',
        code: 'pub type AgentFactory = Arc<dyn Fn() -> Box<dyn BaseAgent> + Send + Sync>;',
      },
    ],
  },

{
    id: 'type-base-error',
    module: '外部数据结构',
    name: 'BaseError（框架统一错误）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/common/exception.rs:1444',
    summary: '框架自定义错误枚举（thiserror）：5 个变体按控制流语义分级，StatusCode 是主语义标识。',
    detail: '框架自定义的错误类型（thiserror 派生的 enum，不是 Rust 标准库类型）。5 个变体编码控制流语义：\n'
      + '1. Framework：致命、不可恢复（基础设施损坏）；\n'
      + '2. Validation：非致命、不可恢复（输入错误）；\n'
      + '3. Execution：非致命、可恢复（运行时，可重试）；\n'
      + '4. Termination：非错误的控制流信号（协作式停止）；\n'
      + '5. RunnerTermination：runner 级停止（带原因）。\n\n'
      + 'StatusCode 是主语义标识；携带 params / details / template_message 三件套。'
      + '外部调用方一律经 build_error* / *_error 辅助函数构造（后续给错误加字段不破坏调用方）。\n\n'
      + 'JSON 形态：to_dict 输出 {code, status, message}；to_map 输出完整形态（+params / raw_message / details）。\n\n'
      + '几乎所有接口的 Result 错误侧都返回本类型，本页为其全局定义。',
    detailLinks: { AgentSessionApi: 'type-agent-session-api', StatusCode: 'type-status-code' },
    request: [],
    response: [],
    fields: [
      { name: 'status', type: 'StatusCode', link: 'type-status-code', desc: '主语义标识（如 ToolMcpExecutionError / RunnerError）' },
      { name: 'message', type: 'String', desc: '人类可读消息' },
      { name: 'source', type: 'Option<Box<dyn std::error::Error + Send + Sync>>', desc: '底层错误链（Framework / Validation / Execution 变体有）' },
      { name: 'params', type: 'HashMap<String, Value>', desc: '模板参数' },
      { name: 'details', type: 'Option<Value>', desc: '附加详情' },
      { name: 'template_message', type: 'String', desc: '原始模板（raw_message）' },
    ],
    methods: [
      { name: 'status()', params: '无', returns: 'StatusCode', returnsLinks: { StatusCode: 'type-status-code' }, desc: '主语义标识' },
      { name: 'code()', params: '无', returns: 'i32', desc: '数字状态码（status.code()）' },
      { name: 'message()', params: '无', returns: '&str', desc: '消息（RunnerTermination 返回 reason）' },
      { name: 'params() / details() / template_message()', params: '无', returns: '&HashMap<String, Value> / Option<&Value> / &str', desc: '三件套访问器' },
      { name: 'is_fatal()', params: '无', returns: 'bool', desc: 'Framework 变体' },
      { name: 'is_recoverable()', params: '无', returns: 'bool', desc: 'Execution 变体' },
      { name: 'is_termination()', params: '无', returns: 'bool', desc: 'Termination / RunnerTermination 变体' },
      { name: 'to_dict()', params: '无', returns: 'Value', desc: '{code, status, message} 紧凑三字段' },
      { name: 'to_map()', params: '无', returns: 'Value', desc: '完整形态：+params / raw_message / details' },
      { name: 'to_json()', params: '无', returns: 'String', desc: 'to_map 的 JSON 字符串' },
    ],
    defsTitle: '相关函数',
    defs: [
      {
        name: 'build_error(status, message)',
        path: 'crates/openjiuwen-core/src/common/exception.rs:1646',
        desc: '错误构造辅助（status 的 errmsg 作模板）；另有 build_error_with_cause 带底层原因。外部构造错误的唯一入口。',
        codeLinks: { StatusCode: 'type-status-code', BaseError: 'type-base-error' },
        code: 'pub fn build_error(status: StatusCode, message: impl Into<String>) -> BaseError',
      },
      {
        name: 'format_template(template, params)',
        path: 'crates/openjiuwen-core/src/common/exception.rs',
        desc: '渲染 {key} 模板；缺 key 回退 <missing:key>。',
        code: 'pub fn format_template(template: &str, params: &HashMap<String, Value>) -> String',
      },
    ],
    java: {
      name: 'BaseError（类，extends RuntimeException）',
      location: '所有接口的错误返回',
      def: 'openjiuwen_src/.../core/common/exception/BaseError.java:26',
      note: 'params / templateMessage / details 三件套对应；Rust 用 enum 变体表达 Java 的异常分类。',
    },
  },

{
    id: 'type-status-code',
    module: '外部数据结构',
    name: 'StatusCode（框架状态码枚举）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/common/exception.rs:7',
    highlight: true,
    top: 9,
    summary: '框架状态码枚举（约 270 个变体按模块分段）：code() 数字码 + name() 变体名 + errmsg() 默认错误文案模板。',
    detail: '框架状态码枚举，BaseError 的主语义标识。\n\n'
      + '约 270 个变体按模块分段：Workflow（100xxx）/ Component（101xxx）/ Runner / Tool / SysOperation / Model / A2A / MCP 等；Success=0、Error=-1。\n\n'
      + '三个访问器：\n'
      + '1. code() → i32：数字码（跨语言边界传输用）；\n'
      + '2. name() → &\'static str：变体名（如 "SUCCESS"）；\n'
      + '3. errmsg() → &\'static str：默认错误文案模板——build_error 的模板来源，含 {占位符} 时配合 params 渲染。\n\n'
      + '构造链：StatusCodeTemplate::new(status).with(k, v).build(message) → BaseError（Builder 式构造，可附加模板参数）。',
    request: [],
    response: [],
    methods: [
      { name: 'code()', params: '无', returns: 'i32', desc: '数字码：Success=0 / Error=-1 / Workflow 100xxx / Component 101xxx / Tool 182xxx 等分段' },
      { name: 'name()', params: '无', returns: '&\'static str', desc: '变体名（大写形式，如 "SUCCESS"）' },
      { name: 'errmsg()', params: '无', returns: '&\'static str', desc: '默认错误文案模板（build_error 的模板来源，可含 {占位符}）' },
    ],
    defsTitle: '相关定义',
    defs: [
      {
        name: 'StatusCodeTemplate',
        path: 'crates/openjiuwen-core/src/common/exception.rs:1952',
        desc: 'Builder 式错误构造辅助：携带 StatusCode + params，new(status) + with(key, value) + build(message) 生成带模板参数的 BaseError。',
        code: 'pub struct StatusCodeTemplate {\n    pub status: StatusCode,\n    pub params: HashMap<String, Value>,\n}\n\nimpl StatusCodeTemplate {\n    pub fn new(status: StatusCode) -> Self {\n        Self { status, params: HashMap::new() }\n    }\n    pub fn with(mut self, key: impl Into<String>, value: Value) -> Self {\n        self.params.insert(key.into(), value);\n        self\n    }\n    pub fn build(self, message: impl Into<String>) -> BaseError {\n        build_error_with_params(self.status, message, self.params)\n    }\n}',
      },
      {
        name: 'StatusCodeSpec',
        path: 'crates/openjiuwen-core/src/common/exception.rs:1976',
        desc: '状态码数据 spec（code + name + errmsg），StatusCodeSpec::from(status) 从枚举提取三元组（inherent 方法，非 From trait，不能 .into()）。定位：工具/代码生成的对齐辅助（配合 migrate 测试的 codegen 模板对齐）；当前生产代码无调用方，仅 exception.rs 自身测试使用。',
        code: 'pub struct StatusCodeSpec {\n    pub code: i32,\n    pub name: &\'static str,\n    pub errmsg: &\'static str,\n}\n\nimpl StatusCodeSpec {\n    pub fn from(status: StatusCode) -> Self {\n        Self {\n            code: status.code(),\n            name: status.name(),\n            errmsg: status.errmsg(),\n        }\n    }\n}',
      },
      {
        name: 'build_error(status, message)',
        path: 'crates/openjiuwen-core/src/common/exception.rs:1646',
        desc: '错误构造辅助：errmsg 存为模板（template_message / raw_message），message 参数存为错误的 message 字段——两者并列存储，message 不填进模板；返回 BaseError（不是字符串）。外部构造错误的唯一入口。',
        codeLinks: { BaseError: 'type-base-error' },
        code: 'pub fn build_error(status: StatusCode, message: impl Into<String>) -> BaseError',
      },
      {
        name: 'build_error_with_cause(status, message, cause)',
        path: 'crates/openjiuwen-core/src/common/exception.rs:1652',
        desc: '带底层原因的构造：cause 装箱为 source（错误链），其余同 build_error。',
        codeLinks: { BaseError: 'type-base-error' },
        code: 'pub fn build_error_with_cause(\n    status: StatusCode,\n    message: impl Into<String>,\n    cause: impl std::error::Error + Send + Sync + \'static,\n) -> BaseError',
      },
    ],
    example: '// 场景：MCP 工具 ui_agent 执行超时，需要报错\n'
      + '\n'
      + '// 第 1 步：枚举变体（无数据字段，写变体名即"构造"）\n'
      + 'let status = StatusCode::ToolExecutionError;\n'
      + 'status.code()    // → 182100\n'
      + 'status.name()    // → "TOOL_EXECUTION_ERROR"\n'
      + 'status.errmsg()  // → "tool execution error, tool card={card}, reason={reason}"\n'
      + '\n'
      + '// 第 2 步：errmsg 是模板，{card} / {reason} 占位符由 params 填充，生成 BaseError\n'
      + 'let error: BaseError = StatusCodeTemplate::new(status)\n'
      + '    .with("card", "ui_agent")\n'
      + '    .with("reason", "call_tool timeout")\n'
      + '    .build("tool execution error");\n'
      + '\n'
      + '// 第 3 步：不需要模板参数时用 build_error 一行搞定（返回 BaseError，定义见本页相关定义）\n'
      + 'let error: BaseError = build_error(StatusCode::ToolExecutionError, "tool execution error");\n'
      + '\n'
      + '// 附加：抽成数据三元组（工具/代码生成用；当前生产链路未调用）\n'
      + '// 返回的是结构体不是哈希表；errmsg 里的 {card}/{reason} 是占位符字面文本\n'
      + 'let spec = StatusCodeSpec::from(status);\n'
      + 'spec.code    // → 182100\n'
      + 'spec.name    // → "TOOL_EXECUTION_ERROR"\n'
      + 'spec.errmsg  // → "tool execution error, tool card={card}, reason={reason}"\n'
      + '//              ↑ 占位符不会被填：枚举本身不带 card/reason 数据，\n'
      + '//                填充靠第 2 步 StatusCodeTemplate 的 params',

    java: {
      name: 'StatusCode（enum）',
      location: 'BaseError 的状态字段与跨语言边界传输',
      def: 'openjiuwen_src/.../core/common/exception/StatusCode.java:15',
      note: '变体与数字码一一对应。',
    },
  },
{
    id: 'type-callback-framework',
    module: '内部类',
    name: 'CallbackFramework（回调框架）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/runner/callback/framework.rs:72',
    summary: '进程全局回调框架：回调 / 链 / 过滤器 / hook / 熔断 / 指标 / 历史的注册与分发。',
    detail: '进程全局回调框架（Runner::callback_framework() 的单例）：\n'
      + '1. callbacks / chains / filters / hooks：事件回调与钩子的注册表；\n'
      + '2. global_filters / circuit_breakers：全局过滤与熔断；\n'
      + '3. metrics / event_history：指标与事件历史（enable_metrics / enable_history 开关控制）。\n\n'
      + 'Runner::global() 页的 callback_framework() 返回本类型（OnceLock 懒创建全局唯一实例）。',
    fresh: true,
    request: [],
    response: [],
    fields: [
      { name: 'callbacks', type: 'Mutex<HashMap<String, Vec<Registered>>>', desc: '事件回调注册表' },
      { name: 'chains', type: 'Mutex<HashMap<String, CallbackChain>>', typeLinks: { CallbackChain: 'type-callback-chain' }, desc: '回调链' },
      { name: 'filters / global_filters', type: 'Mutex<...> / Mutex<Vec<Arc<dyn EventFilter>>>', typeLinks: { EventFilter: 'type-event-filter' }, desc: '事件过滤器（按事件 / 全局）' },
      { name: 'hooks', type: 'Mutex<HashMap<String, HashMap<HookType, Vec<Hook>>>>', typeLinks: { HookType: 'type-hook-type' }, desc: '事件钩子' },
      { name: 'circuit_breakers', type: 'Mutex<HashMap<String, Arc<CircuitBreakerFilter>>>', typeLinks: { CircuitBreakerFilter: 'type-circuit-breaker-filter' }, desc: '熔断器' },
      { name: 'event_history', type: 'Mutex<VecDeque<HistoryRecord>>', desc: '事件历史（enable_history 开关）' },
    ],
    methods: [
      { name: 'new() / with_flags(enable_metrics, enable_logging)', params: 'bool ×2', returns: 'Self', desc: '构造（new 默认两开关都开）' },
      { name: 'events() / event_count() / callback_count()', params: '无', returns: 'Vec<String> / usize / usize', desc: '事件与回调统计' },
      { name: 'register(...) / register_simple(...) / register_named(...)', params: '事件名与回调等', returns: '—', desc: '注册回调（三种形态）' },
    ],
  },

  {
    id: 'type-local-message-queue',
    module: '内部类',
    name: 'LocalMessageQueue（本地消息队列桩）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/common/message_queue/queue.rs:335',
    summary: 'no-op 本地消息队列桩（零大小 Copy 结构体，start / stop 恒 true）；Runner::pubsub() 的门面。',
    detail: 'no-op 本地消息队列桩：零大小单元结构体（Copy），start / stop 都是空操作返回 true。\n\n'
      + '分布式变体由宿主绑定层按 RunnerConfig.distributed_config 接线；rust core 暴露 MessageQueueInMemory 供内存 pub-sub。'
      + 'Runner::pubsub() 返回本类型（OnceLock 懒创建）。',
    fresh: true,
    request: [],
    response: [],
    methods: [
      { name: 'new()', params: '无', returns: 'Self', desc: '构造（空结构体）' },
      { name: 'start() / stop()', params: '无', returns: 'bool', desc: '空操作，恒返回 true' },
    ],
  },

  {
    id: 'type-runner-config',
    module: '内部数据结构',
    name: 'RunnerConfig（Runner 全局配置）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/common/runner_config.rs:190',
    summary: '进程全局 Runner 配置：分布式开关 / 实例 id / checkpointer / MCP servers / KV / 向量 / 对象存储。',
    detail: '进程全局 Runner 配置（Runner::set_config / get_config 读写）。\n\n'
      + '关键消费点：\n'
      + '1. checkpointer_config：泛型 map（type + conf）——Runner::start 读它经 CheckpointerFactory 初始化默认 checkpointer；\n'
      + '2. distributed_config：分布式消息队列配置（宿主绑定层按它接线分布式 MQ）；\n'
      + '3. serde 默认值：distributed_mode 默认 true，其余按字段 default。',
    fresh: true,
    request: [],
    response: [],
    fields: [
      { name: 'distributed_mode', type: 'bool', desc: '分布式模式开关（默认 true）' },
      { name: 'distributed_config', type: 'DistributedConfig', desc: '分布式消息队列配置' },
      { name: 'env_prefix', type: 'String', desc: '环境变量前缀' },
      { name: 'instance_id', type: 'String', desc: '实例 id（默认生成）' },
      { name: 'checkpointer_config', type: 'Option<HashMap<String, Value>>', desc: 'checkpointer 配置（type + conf）；Runner::start 消费' },
      { name: 'mcp_servers', type: 'Vec<serde_json::Value>', desc: 'MCP server 配置（opaque，宿主解码）' },
      { name: 'kv_store_config', type: 'Option<HashMap<String, Value>>', desc: 'KV 存储配置' },
      { name: 'vector_store_config', type: 'Option<HashMap<String, Value>>', desc: '向量存储配置' },
      { name: 'object_storage_config', type: 'Option<HashMap<String, Value>>', desc: '对象存储配置' },
    ],
  },

  {
    id: 'type-checkpointer-factory',
    module: '内部类',
    name: 'CheckpointerFactory（checkpointer 工厂）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/store/checkpoint/mod.rs:572',
    summary: 'checkpointer 工厂（单元结构体 + 静态注册表）：register 注册 provider，create 按类型创建。',
    detail: 'checkpointer 工厂（单元结构体，静态注册表）：\n'
      + '1. register(name, provider)：注册 provider（覆盖语义；redis 别名 redis_checkpointer_cluster）；\n'
      + '2. create / create_from_config：按 type + conf 创建 checkpointer（预建实例缓存 type_checkpointers，重复获取共享实例）；\n'
      + '3. get_checkpointer / get_default：取指定类型或默认 checkpointer。\n\n'
      + 'Runner::start 注册内置 in_memory / persistence provider，并按其 checkpointer_config 初始化默认 checkpointer。',
    fresh: true,
    request: [],
    response: [],
    methods: [
      { name: 'register(name, provider)', params: '&str, Arc<dyn CheckpointerProvider>', paramsLinks: { CheckpointerProvider: 'type-checkpointer-provider' }, returns: '无', desc: '注册 provider（覆盖语义）' },
      { name: 'create_from_config(conf)', params: '&CheckpointerConfig', paramsLinks: { CheckpointerConfig: 'type-checkpointer-config' }, returns: 'Result<SharedCheckpointer, BaseError>', desc: '按配置创建 checkpointer' },
      { name: 'create(...)', params: 'type + conf', returns: 'Result<SharedCheckpointer, BaseError>', returnsLinks: { SharedCheckpointer: 'type-shared-checkpointer' }, desc: '按类型创建（含实例缓存）' },
      { name: 'get_checkpointer(store_type) / get_default()', params: 'Option<&str>', returns: 'SharedCheckpointer', returnsLinks: { SharedCheckpointer: 'type-shared-checkpointer' }, desc: '取指定类型 / 默认 checkpointer' },
    ],
  },
{
    id: 'type-duplex-controller-config',
    module: '外部数据结构',
    name: 'DuplexControllerConfig（duplex 控制器配置）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/duplexagent/base/duplex_controller_config.rs:58',
    summary: 'DuplexController 的控制面配置：在 ControllerConfig 之上控制 matcher 协调、同 session 并发、UA 原子提交、委托恢复与内置 rail。',
    detail: 'DuplexControllerConfig 是 DuplexController 的控制面配置，不是 Controller 实例，也不保存 session、task 或模型上下文。Rust 没有 Java 的类继承，因此这里用组合表达“扩展 ControllerConfig”：base 保存通用调度配置，其余字段保存 duplex 专属行为。ReactRuntimeConfig 决定模型、prompt、迭代和工具暴露；本类型决定输入与 task 如何路由、并发、提交和恢复。\n\n'
      + '三个并发维度彼此独立：\n'
      + '1. base.max_concurrent_tasks 限制调度器全局同时运行的 task 数；\n'
      + '2. allow_parallel_session_queries 决定同一 session 的多个请求能否重叠执行，并在开启时安装 TaskScopedModelFilterRail 隔离各 task 可见的模型消息；\n'
      + '3. enable_parallel_coordination 决定一条输入内部的 matcher 路径与规划路径能否并行，而且 MatcherRegistry 非空时才真正启用。\n\n'
      + '匹配与工具：default_task_type 只在 matcher 结果未给出有效 task_type 时兜底；普通 RoutingEventHandler 创建 ReAct task 时会明确使用 react。enable_immediate_matcher_tool_dispatch=true 会让 matcher 命中的 tool_calls 立即经 DuplexAbilityManager 执行并形成 ToolMessage，而不是只编码进 task 交给后续执行，因此工具副作用也可能更早发生。\n\n'
      + '会话提交与委托恢复：enable_session_ua_atomicity 为同一 session 的 User+Assistant 对启用 SessionUaGate，保证并发任务按完整轮次提交；它不等于禁止任务并行。enable_in_flight_delegation_placeholder 在新用户轮到来时，为尚未完成的远端委托提交合成占位记录；enable_background_completion_event 则在后台委托完成后发布合成 InputEvent，触发新的 ReAct task 消费结果。两个开关常配合使用，但相互独立。\n\n'
      + '自动 rail：rail_role=Host 安装 HostDelegationRail；Worker 仅在同时启用 UA 原子性时安装 InFlightLocalToolInterruptRail 与 BackgroundHistoryRail，历史合并方式由 worker_bg_history_mode 决定；enable_mcp_input_resp 安装 McpInputRespRail；允许同 session 并发时安装 TaskScopedModelFilterRail。RailRole 只是选择内置 rail 组合，不会改变 Controller 的 Rust 类型。\n\n'
      + '应用配置：DuplexReActAgent::new 先使用 default()，随后可用 configure_with_config 做整份替换。该方法会清除上一次自动安装的 rails、更新 Agent 与 DuplexController 的共享配置、重接 UA listener，再按新配置安装 rails；手工注册的业务 rail 不在自动清理列表中。Controller 与 RoutingEventHandler 能看到晚更新，但已经构造的 ParallelEventQueue、DuplexTaskScheduler、AsyncTaskManager 仍持有各自的配置快照，不会因此被重建，所以不要假设晚改 base 中的队列容量、调度间隔或并发上限一定完整作用于现有组件。',
    detailLinks: {
      DuplexController: 'type-duplex-controller',
      ControllerConfig: 'type-controller-config',
      session: 'type-session',
      task: 'type-task',
      ReactRuntimeConfig: 'type-react-runtime-config',
      TaskScopedModelFilterRail: 'type-task-scoped-model-filter-rail',
      matcher: 'type-task-matcher',
      MatcherRegistry: 'type-matcher-registry',
      RoutingEventHandler: 'type-routing-event-handler',
      DuplexAbilityManager: 'type-duplex-ability-manager',
      ToolMessage: 'type-tool-message',
      SessionUaGate: 'type-session-ua-gate',
      InputEvent: 'type-input-event',
      ReAct: 'type-react-loop',
      HostDelegationRail: 'type-host-delegation-rail',
      InFlightLocalToolInterruptRail: 'type-in-flight-local-tool-interrupt-rail',
      BackgroundHistoryRail: 'type-background-history-rail',
      McpInputRespRail: 'type-mcp-input-resp-rail',
      RailRole: 'type-rail-role',
      'DuplexReActAgent::new': 'fn-chain-build-agent',
      configure_with_config: 'fn-chain-configure-controller',
      rail: 'type-agent-rail',
      ParallelEventQueue: 'type-parallel-event-queue',
      DuplexTaskScheduler: 'type-duplex-task-scheduler',
      AsyncTaskManager: 'type-async-task-manager',
    },
    fresh: true,
    reviewed: true,
    request: [],
    response: [],
    fields: [
      { name: 'base', type: 'ControllerConfig', typeLinks: { ControllerConfig: 'type-controller-config' }, desc: '通用调度、超时、事件队列和意图识别配置；默认 ControllerConfig::default_config()' },
      { name: 'default_task_type', type: 'String', desc: 'matcher 结果缺少有效 task_type 时的后备值；默认 "default_task_type"，不代表普通 ReAct task 的类型' },
      { name: 'enable_parallel_coordination', type: 'bool', desc: '单条输入内并行运行 matcher 与规划协调；默认 false，且要求 MatcherRegistry 非空', descLinks: { MatcherRegistry: 'type-matcher-registry' } },
      { name: 'enable_immediate_matcher_tool_dispatch', type: 'bool', desc: '是否立即执行 matcher 返回的 tool_calls；默认 false，开启后工具副作用发生在正常 task 执行之前', descLinks: { matcher: 'type-task-matcher' } },
      { name: 'allow_parallel_session_queries', type: 'bool', desc: '同一 session 是否允许多请求并行；默认 true，并控制 TaskScopedModelFilterRail 的自动安装', descLinks: { session: 'type-session', TaskScopedModelFilterRail: 'type-task-scoped-model-filter-rail' } },
      { name: 'enable_session_ua_atomicity', type: 'bool', desc: '是否通过 SessionUaGate 按 turn 原子提交 User+Assistant；默认 false', descLinks: { SessionUaGate: 'type-session-ua-gate' } },
      { name: 'enable_in_flight_delegation_placeholder', type: 'bool', desc: '新用户轮到来时是否为未完成远端委托提交合成 TA 占位；默认 false' },
      { name: 'enable_background_completion_event', type: 'bool', desc: '后台委托完成后是否发布合成 InputEvent 以恢复处理；默认 false', descLinks: { InputEvent: 'type-input-event' } },
      { name: 'rail_role', type: 'RailRole', typeLinks: { RailRole: 'type-rail-role' }, desc: '自动安装的 host/worker 委托 rail 角色；默认 None，serde 值为 NONE / HOST / WORKER' },
      { name: 'worker_bg_history_mode', type: 'WorkerBgHistoryMode', typeLinks: { WorkerBgHistoryMode: 'type-worker-bg-history-mode' }, desc: 'Worker 后台模型上下文的共享历史合并方式；默认 Isolated，仅在 Worker + UA 原子性组合下生效' },
      { name: 'enable_mcp_input_resp', type: 'bool', desc: '是否安装 McpInputRespRail 处理 MCP Input Required 的等待与恢复；默认 false', descLinks: { McpInputRespRail: 'type-mcp-input-resp-rail' } },
    ],
    methods: [
      { name: 'default()', params: '无', returns: 'Self', desc: '创建完整默认配置：base 使用 ControllerConfig 默认值；同 session 并发为 true；其余 duplex 开关关闭，rail_role=None，worker 历史为 Isolated', descLinks: { ControllerConfig: 'type-controller-config', session: 'type-session' } },
      { name: 'new(base)', params: 'ControllerConfig', paramsLinks: { ControllerConfig: 'type-controller-config' }, returns: 'Self', desc: '保留传入的基础配置，并为全部 duplex 字段采用 default() 值' },
      { name: 'default_task_type()', params: '无', returns: '&str', desc: '读取 matcher task type 后备值' },
      { name: 'set_default_task_type(value)', params: '&str', returns: 'Result<(), BaseError>', returnsLinks: { BaseError: 'type-base-error' }, desc: 'trim 后写入；空白字符串被拒绝。这是本类型唯一执行输入校验的 setter' },
      { name: 'enable_parallel_coordination() / set_enable_parallel_coordination(value)', params: 'bool', returns: 'bool / ()', desc: '读取或设置单条输入内部的并行协调开关' },
      { name: 'enable_immediate_matcher_tool_dispatch() / set_enable_immediate_matcher_tool_dispatch(value)', params: 'bool', returns: 'bool / ()', desc: '读取或设置 matcher 工具即时分发开关' },
      { name: 'allow_parallel_session_queries() / set_allow_parallel_session_queries(value)', params: 'bool', returns: 'bool / ()', desc: '读取或设置同 session 多查询并发开关', descLinks: { session: 'type-session' } },
      { name: 'enable_session_ua_atomicity() / set_enable_session_ua_atomicity(value)', params: 'bool', returns: 'bool / ()', desc: '读取或设置 session UA 原子提交开关' },
      { name: 'enable_in_flight_delegation_placeholder() / set_enable_in_flight_delegation_placeholder(value)', params: 'bool', returns: 'bool / ()', desc: '读取或设置进行中委托占位开关' },
      { name: 'enable_background_completion_event() / set_enable_background_completion_event(value)', params: 'bool', returns: 'bool / ()', desc: '读取或设置后台委托完成事件开关' },
      { name: 'rail_role() / set_rail_role(value)', params: 'RailRole', paramsLinks: { RailRole: 'type-rail-role' }, returns: 'RailRole / ()', returnsLinks: { RailRole: 'type-rail-role' }, desc: '读取或选择内置委托 rail 角色' },
      { name: 'worker_bg_history_mode() / set_worker_bg_history_mode(value)', params: 'WorkerBgHistoryMode', paramsLinks: { WorkerBgHistoryMode: 'type-worker-bg-history-mode' }, returns: 'WorkerBgHistoryMode / ()', returnsLinks: { WorkerBgHistoryMode: 'type-worker-bg-history-mode' }, desc: '读取或设置 Worker 后台历史模式' },
      { name: 'enable_mcp_input_resp() / set_enable_mcp_input_resp(value)', params: 'bool', returns: 'bool / ()', desc: '读取或设置 MCP 输入响应 rail 开关', descLinks: { rail: 'type-agent-rail' } },
    ],
    methodsNote: '字段均为 pub，直接赋值和 serde 反序列化不会调用 setter。完整 JSON 反序列化也不会自动执行 ControllerConfig::validate；configure_shared 是部分合并入口，未知字段或类型不匹配会被忽略/记录日志，且当前字段映射没有覆盖 base.suppress_completion_signal 与 base.stream_first_frame_timeout。需要严格校验时，应显式调用 config.base.validate()。',
    methodsNoteLinks: {
      'ControllerConfig::validate': { id: 'type-controller-config', method: 'validate()' },
      configure_shared: { id: 'type-duplex-react-agent', method: 'configure_shared(config)' },
    },
    defsTitle: '关键组合',
    defs: [
      {
        name: '并发开关不是同一个层级',
        path: 'crates/openjiuwen-core/src/duplexagent/base/duplex_controller_config.rs:58',
        desc: '调整吞吐或排查乱序时，应先判断问题发生在全局 task、同 session 请求，还是单条输入协调阶段。',
        code: 'base.max_concurrent_tasks       → Controller 全局 task 并发上限\nallow_parallel_session_queries → 同一 session 的请求是否重叠\nenable_parallel_coordination   → 单条输入内 matcher / planner 是否并行',
      },
      {
        name: '自动 rail 组合',
        path: 'crates/openjiuwen-core/src/duplexagent/duplex_delegation_rails.rs:105',
        desc: 'configure_with_config 根据这些条件重建框架自动安装的 rails。',
        descLinks: { configure_with_config: 'fn-chain-configure-controller', rails: 'type-agent-rail' },
        code: 'rail_role = HOST                         → HostDelegationRail\nrail_role = WORKER + UA atomicity        → InFlightLocalToolInterruptRail + BackgroundHistoryRail\nenable_mcp_input_resp                    → McpInputRespRail\nallow_parallel_session_queries           → TaskScopedModelFilterRail',
      },
    ],
    examples: [
      {
        text: 'Host Agent 的常见配置：保留默认基础配置，启用 UA 原子提交、进行中委托占位、后台完成恢复和 MCP 追问恢复。configure_with_config 是整份替换，所以通常从 default() 开始。',
        links: {
          Host: 'type-rail-role',
          'configure_with_config': 'fn-chain-configure-controller',
          SessionUaGate: 'type-session-ua-gate',
          MCP: 'type-mcp-input-resp-rail',
        },
        code: 'use openjiuwen_core::duplexagent::base::{\n    DuplexControllerConfig,\n    RailRole,\n};\n\nlet mut config = DuplexControllerConfig::default();\nconfig.set_rail_role(RailRole::Host);\nconfig.set_allow_parallel_session_queries(true);\nconfig.set_enable_session_ua_atomicity(true);\nconfig.set_enable_in_flight_delegation_placeholder(true);\nconfig.set_enable_background_completion_event(true);\nconfig.set_enable_mcp_input_resp(true);\nconfig.base.validate()?;\n\nagent.configure_with_config(config).await?;',
      },
      {
        text: 'Worker Agent 开启 UA 原子性后，选择 SincePlaceholder 会合并共享历史，同时过滤进行中委托的合成占位及相关闭合记录。',
        links: { Worker: 'type-rail-role', SincePlaceholder: 'type-worker-bg-history-mode', BackgroundHistoryRail: 'type-background-history-rail' },
        code: 'use openjiuwen_core::duplexagent::base::{\n    DuplexControllerConfig,\n    RailRole,\n    WorkerBgHistoryMode,\n};\n\nlet mut config = DuplexControllerConfig::default();\nconfig.set_rail_role(RailRole::Worker);\nconfig.set_enable_session_ua_atomicity(true);\nconfig.set_worker_bg_history_mode(\n    WorkerBgHistoryMode::SincePlaceholder,\n);\n\nagent.configure_with_config(config).await?;',
      },
    ],
  },

  {
    id: 'type-session',
    module: '外部数据结构',
    name: 'Session（基础调用会话结构体）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/session/session.rs:28',
    summary: 'Runner 与 BaseAgent 使用的具体会话结构体：保存会话标识、状态、流通道和 checkpointer。',
    detail: 'Session 是 Rust 的具体 struct，不是基类，也不是 AgentSessionApi 的父类型。它是 Runner、BaseAgent 和普通 ReActAgent 调用链传递的轻量会话容器；SessionApi trait 才是其实现的最小通用接口。\n\n'
      + '创建与状态：\n'
      + '1. new(session_id) 使用给定 id；传入 None 时生成 Uuid，并建立容量为 1000 的 OutputSchema mpsc 通道；\n'
      + '2. with_agent(session_id, agent_id) 在 new 的基础上记录 Agent id；create_agent_session 是按 agent_id 是否存在选择二者的模块级便捷函数；\n'
      + '3. Config 保存会话配置，SessionState 保存全局 KV；新建 Session 会自动取得进程默认 SharedCheckpointer，仍可用 set_checkpointer 替换或清除。\n\n'
      + '流所有权：write_stream 把 OutputSchema 写入 sender；take_stream_rx 把唯一 receiver 从 Session 中取走，因此最多成功一次。stream_sender 可克隆 sender，但不会复制 receiver，Session 本身也没有实现 Clone。该设计让 Agent worker 持有发送端、调用方独占消费端。\n\n'
      + '接口实现：Session 实现 SessionApi，提供 id、状态更新和 current_operator_id；同时实现 CheckpointSession，向 checkpointer 暴露 session id、state、config 和 agent id。注意 SessionApi::write_stream(Value) 在当前 trait 实现中仍走默认 no-op，真实单 Agent 流使用的是结构体固有的异步 write_stream(OutputSchema)，两者不要混用。\n\n'
      + '与 duplex 会话的边界：DuplexReActAgent 收到 &Session 后，只读取 session_id，再新建 TaskScopedAgentSessionApi；原 Session 的 Config、SessionState、流通道和 checkpointer 不会整体搬入新门面。因此 Session、AgentSessionApi 和 TaskScopedAgentSessionApi 是用途不同的类型，不能当作继承链理解。',
    detailLinks: {
      Runner: 'runner-instantiate',
      BaseAgent: 'type-base-agent',
      ReActAgent: 'type-react-agent',
      SessionApi: { id: 'type-session', def: 'SessionApi（最小会话接口 trait）' },
      AgentSessionApi: 'type-agent-session-api',
      TaskScopedAgentSessionApi: 'type-task-scoped-agent-session-api',
      OutputSchema: 'type-output-schema',
      Config: 'type-config',
      SessionState: 'type-session-state',
      SharedCheckpointer: 'type-shared-checkpointer',
      CheckpointSession: { id: 'type-session', def: 'CheckpointSession 实现关系' },
      DuplexReActAgent: 'type-duplex-react-agent',
      create_agent_session: { id: 'type-session', method: 'create_agent_session' },
    },
    fresh: true,
    reviewed: true,
    request: [],
    response: [],
    fields: [
      { name: 'session_id', type: 'String', desc: '会话唯一标识；new(None) 时自动生成 Uuid' },
      { name: 'config', type: 'Config', typeLinks: { Config: 'type-config' }, desc: '会话配置；可通过 config / config_mut 访问' },
      { name: 'state', type: 'SessionState', typeLinks: { SessionState: 'type-session-state' }, desc: '线程安全的会话全局 KV 状态' },
      { name: 'agent_id', type: 'Option<String>', desc: '可选 Agent 标识；未设置时 CheckpointSession 以 session_id 作为回退值', descLinks: { CheckpointSession: { id: 'type-session', def: 'CheckpointSession 实现关系' } } },
      { name: 'stream_tx', type: 'mpsc::Sender<OutputSchema>', typeLinks: { OutputSchema: 'type-output-schema' }, desc: '可克隆的流发送端' },
      { name: 'stream_rx', type: 'Mutex<Option<mpsc::Receiver<OutputSchema>>>', typeLinks: { OutputSchema: 'type-output-schema' }, desc: '唯一流接收端；take_stream_rx 取出后变为 None' },
      { name: 'checkpointer', type: 'Option<SharedCheckpointer>', typeLinks: { SharedCheckpointer: 'type-shared-checkpointer' }, desc: '会话级 checkpoint 后端；新建时采用进程默认实现' },
      { name: 'current_operator_id', type: 'Mutex<Option<String>>', desc: '当前执行算子 id，供 tracing / attribution 使用' },
    ],
    methodsGroups: [
      {
        title: '固有方法（impl Session）',
        rows: [
          { name: 'new(session_id)', params: 'Option<&str>', returns: 'Self', desc: '创建会话；None 自动生成 Uuid，同时初始化状态、流通道和默认 checkpointer' },
          { name: 'with_agent(session_id, agent_id)', params: 'Option<&str>, &str', returns: 'Self', desc: '创建会话并绑定 Agent id' },
          { name: 'get_session_id()', params: '无', returns: '&str', desc: '读取会话 id' },
          { name: 'agent_id()', params: '无', returns: 'Option<&str>', desc: '读取可选 Agent id' },
          { name: 'config() / config_mut()', params: '无', returns: '&Config / &mut Config', returnsLinks: { Config: 'type-config' }, desc: '读取或修改会话配置' },
          { name: 'checkpointer() / set_checkpointer(cp)', params: '无 / Option<SharedCheckpointer>', paramsLinks: { SharedCheckpointer: 'type-shared-checkpointer' }, returns: 'Option<SharedCheckpointer> / ()', returnsLinks: { SharedCheckpointer: 'type-shared-checkpointer' }, desc: '克隆读取共享 checkpointer，或替换/清除当前会话的 checkpointer；设置本身不会触发恢复' },
          { name: 'write_stream(schema)', params: 'OutputSchema', paramsLinks: { OutputSchema: 'type-output-schema' }, returns: 'Result<(), String>', desc: '异步写入实际单 Agent 输出通道；接收端关闭时返回错误' },
          { name: 'take_stream_rx()', params: '&mut self', returns: 'Option<mpsc::Receiver<OutputSchema>>', returnsLinks: { OutputSchema: 'type-output-schema' }, desc: '转移唯一 receiver 的所有权；第二次及以后调用返回 None。注意：BaseAgent::invoke / stream 接收 Option<Session> 并取得所有权——需要继续从外部消费流时，应在移动 Session 前先取出 receiver', descLinks: { BaseAgent: 'type-base-agent', Session: 'type-session' } },
          { name: 'stream_sender()', params: '无', returns: 'mpsc::Sender<OutputSchema>', returnsLinks: { OutputSchema: 'type-output-schema' }, desc: '克隆并返回发送端，可交给其他异步任务' },
          { name: 'get_state(key) / dump_state()', params: '&str / 无', returns: 'Option<Value> / HashMap<String, Value>', desc: '读取单个全局状态值，或取得全局状态快照' },
        ],
      },
      {
        title: 'CheckpointSession 实现（checkpointer 最小视图）',
        rows: [
          { name: 'session_id()', params: '无', returns: '&str', desc: '会话 id（:43）' },
          { name: 'state()', params: '无', returns: '&dyn State', desc: '全局状态视图（:47）' },
          { name: 'config()', params: '无', returns: '&Config', returnsLinks: { Config: 'type-config' }, desc: '配置视图（:51）' },
          { name: 'agent_id()', params: '无', returns: '&str', desc: 'Agent id（:55）：未设置时回退 session_id——镜像 Java getAgentId 反射回退，保证保存/恢复有稳定作用域' },
        ],
      },
      {
        title: 'SessionApi 实现（最小会话接口）',
        rows: [
          { name: 'get_session_id()', params: '无', returns: '&str', desc: '会话 id（trait 无默认实现，必须提供）' },
          { name: 'get_state(key)', params: '&str', returns: 'Option<serde_json::Value>', desc: '读取全局状态值（trait 无默认实现，必须提供）' },
          { name: 'update_state(state)', params: '&HashMap<String, serde_json::Value>', returns: 'Result<(), BaseError>', desc: '合并写入全局状态（trait 无默认实现，必须提供）' },
          { name: 'set_current_operator_id(operator_id)', params: 'Option<&str>', returns: '()', desc: '设置当前 operator id——经内部 Mutex 可变（trait 方法收 &self）' },
          { name: 'get_current_operator_id()', params: '无', returns: 'Option<String>', desc: '读取当前 operator id（锁污染时返回 None）' },
        ],
      },
      {
        title: '相关函数',
        rows: [
          { name: 'create_agent_session(session_id, agent_id)', params: 'Option<&str>, Option<&str>', returns: 'Session', returnsLinks: { Session: 'type-session' }, desc: '模块级便捷函数（session.rs:180，非 Session 方法）：agent_id 为 Some 时调 with_agent，否则调 new' },
        ],
      },
    ],
    defsTitle: '实现的接口',
    defs: [
      {
        name: 'SessionApi（最小会话接口 trait）',
        path: 'crates/openjiuwen-core/src/session/session_api.rs:18',
        desc: '面向 ContextEngine、回调、tracer 和 operator 的最小会话协议：会话 id、状态读写、流写入以及当前 operator id。Session 是其一个具体实现；它不是 Session 的父结构体。',
        descLinks: { ContextEngine: 'type-context-engine', Session: 'type-session' },
        code: 'pub trait SessionApi: Send + Sync {\n    fn get_session_id(&self) -> &str;\n    fn get_state(&self, key: &str) -> Option<Value>;\n    fn update_state(&self, state: &HashMap<String, Value>) -> Result<(), BaseError>;\n    // write_stream / current_operator_id 有默认实现\n}',
      },
      {
        name: 'CheckpointSession 实现关系',
        path: 'crates/openjiuwen-core/src/store/checkpoint/mod.rs:109',
        desc: 'Session 适配 checkpointer 所需的最小视图。agent_id 未设置时回退为 session_id，使保存和恢复仍有稳定作用域。',
        descLinks: { Session: 'type-session', checkpointer: 'type-shared-checkpointer' },
        code: 'impl CheckpointSession for Session {\n    // session_id / state / config / agent_id\n}',
      },
    ],
    examples: [
      {
        text: '创建带 Agent id 的 Session，并通过 SessionApi 更新会话状态。',
        links: { Session: 'type-session', SessionApi: { id: 'type-session', def: 'SessionApi（最小会话接口 trait）' } },
        code: 'use openjiuwen_core::session::{SessionApi, session::Session};\nuse serde_json::json;\nuse std::collections::HashMap;\n\nlet session = Session::with_agent(Some("conversation-001"), "agent-001");\nsession.update_state(&HashMap::from([\n    ("locale".to_string(), json!("zh-CN")),\n]))?;\nassert_eq!(session.get_session_id(), "conversation-001");\nassert_eq!(session.get_state("locale"), Some(json!("zh-CN")));',
      },
      {
        text: 'take_stream_rx 只转移一次接收端；write_stream 仍可通过 Session 的发送端写入 OutputSchema。',
        links: { Session: 'type-session', OutputSchema: 'type-output-schema' },
        code: 'use openjiuwen_core::session::{session::Session, stream::OutputSchema};\n\nlet mut session = Session::new(Some("stream-001"));\nlet mut receiver = session.take_stream_rx().expect("first receiver");\nassert!(session.take_stream_rx().is_none());\n\nsession.write_stream(OutputSchema::answer("hello")).await?;\nlet chunk = receiver.recv().await.expect("stream chunk");\nprintln!("{chunk:?}");',
      },
    ],
    java: {
      name: 'Session（interface；非一一对应的具体类）',
      location: 'crates/openjiuwen-jni/java/com/openjiuwen/core/session/Session.java',
      def: 'crates/openjiuwen-jni/java/com/openjiuwen/core/session/Session.java:18',
      note: 'Java 的 Session 是接口，不是与 Rust Session struct 一一对应的具体类。Java BaseSession 是抽象基类；AgentSessionApi 直接实现 Session 接口，TaskScopedAgentSessionApi 再继承 AgentSessionApi。',
      noteLinks: { AgentSessionApi: 'type-agent-session-api', TaskScopedAgentSessionApi: 'type-task-scoped-agent-session-api' },
    },
  },

  {
    id: 'type-agent-session-api',
    module: '外部接口',
    name: 'AgentSessionApi（agent 会话门面）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/session/agent_session.rs:361',
    summary: '基础 agent 会话门面：session id + 底层 AgentSession + 身份卡 + 运行态与交互上下文。',
    detail: '基础 agent 会话门面（TaskScopedAgentSessionApi 的内嵌底层）：\n'
      + '1. inner：底层 AgentSession（pre_run / 流通道等基础能力）；\n'
      + '2. run_state：运行状态原子标志；interaction：简单交互上下文；\n'
      + '3. 实现 SessionRef 的 as_agent_session_api 受控下转（返回 Some(self)）。\n\n'
      + '构造：with_envs_card_modes（session_id 缺省生成 Uuid）/ create / pre_run 等。',
    detailLinks: { TaskScopedAgentSessionApi: 'type-task-scoped-agent-session-api' },
    fresh: true,
    reviewed: true,
    request: [],
    response: [],
    fields: [
      { name: 'session_id', type: 'String', desc: '会话 id（缺省生成 Uuid）' },
      { name: 'inner', type: 'Arc<AgentSession>', typeLinks: { AgentSession: 'type-agent-session' }, desc: '底层 AgentSession' },
      { name: 'card', type: 'AgentCard', link: { id: 'type-agent-session-api', def: 'AgentCard（会话层枚举）' }, desc: '会话层身份卡兼容枚举' },
      { name: 'run_state', type: 'AtomicU8', desc: '运行状态原子标志' },
      { name: 'interaction', type: 'Mutex<Option<SimpleAgentInteraction>>', typeLinks: { SimpleAgentInteraction: 'type-simple-agent-interaction' }, desc: '简单交互上下文' },
    ],
    methods: [
      { name: 'with_envs_card_modes(session_id, envs, card, stream_modes)', params: 'Option<&str>, Option<&HashMap<String, Value>>, AgentCard, Option<Vec<StreamMode>>', paramsLinks: { AgentCard: { id: 'type-agent-session-api', def: 'AgentCard（会话层枚举）' }, StreamMode: 'type-stream-mode' }, returns: 'Self', desc: '完整构造（session_id 缺省生成 Uuid）' },
      { name: 'pre_run(inputs)', params: 'Option<&serde_json::Value>', returns: 'Result<bool, BaseError>', desc: '会话预跑（async）' },
      { name: 'post_run(snapshot_builder)', params: 'Arc<dyn Fn() -> SessionSnapshot + Send + Sync>', paramsLinks: { SessionSnapshot: 'type-session-snapshot' }, returns: 'Result<bool, BaseError>', desc: '会话结束钩子（async）：仅首次调用关闭流发射器，并使用调用方提供的快照构造器保存 checkpoint；重复调用返回 false' },
      { name: 'interact(value, snapshot_builder)', params: 'Option<&str>, Arc<dyn Fn() -> SessionSnapshot + Send + Sync>', paramsLinks: { SessionSnapshot: 'type-session-snapshot' }, returns: 'Result<(), AgentInterrupt>', desc: '触发交互式中断（async）：先保存当前消息快照，再返回 AgentInterrupt，供上层暂停执行并等待用户输入' },
    ],
    defsTitle: '相关定义',
    defs: [
      {
        name: 'AgentCard（会话层枚举）',
        path: 'crates/openjiuwen-core/src/session/agent_session.rs:56',
        desc: 'AgentSessionApi 与底层 AgentSession 实际持有的会话身份卡兼容类型；不同于 single_agent::agent_card::AgentCard 完整数据结构。Base 保存 id / name / description，Opaque 兼容宿主传入的任意 JSON 卡片，None 表示未提供身份卡。',
        descLinks: { 'single_agent::agent_card::AgentCard': 'type-agent-card' },
        code: 'pub enum AgentCard {\n    Base(BaseCard),\n    Opaque(serde_json::Value),\n    None,\n}',
        codeLinks: { BaseCard: 'type-base-card' },
      },
    ],
    examples: [
      {
        text: 'AgentSessionApi 提供状态、流和一次性生命周期入口：第一次 pre_run / post_run 返回 true，重复调用返回 false；实际资源保存在内部 AgentSession。',
        links: { AgentSessionApi: 'type-agent-session-api', AgentSession: 'type-agent-session', SessionSnapshot: 'type-session-snapshot', OutputSchema: 'type-output-schema', StreamMode: 'type-stream-mode' },
        code: 'use std::collections::HashMap;\nuse std::sync::Arc;\nuse openjiuwen_core::session::{AgentCard, AgentSessionApi};\nuse openjiuwen_core::store::checkpoint::SessionSnapshot;\nuse openjiuwen_core::session::{OutputSchema, StreamMode};\nuse serde_json::json;\n\nlet envs = HashMap::from([(\n    "region".to_string(),\n    json!("cn-east"),\n)]);\nlet session = AgentSessionApi::with_envs_card_modes(\n    Some("conversation-001"),\n    Some(&envs),\n    AgentCard::Opaque(json!({\n        "id": "weather-agent",\n        "name": "Weather Agent"\n    })),\n    Some(vec![StreamMode::Output, StreamMode::Trace]),\n);\n\nlet mut receiver = session\n    .take_stream_receiver()\n    .expect("receiver can only be taken once");\nlet inputs = json!({"query": "查询天气"});\nassert!(session.pre_run(Some(&inputs)).await?);\nassert!(!session.pre_run(Some(&inputs)).await?);\n\nsession\n    .write_stream(OutputSchema::answer("上海明天有雨"))\n    .await?;\n\nlet snapshot_builder: Arc<dyn Fn() -> SessionSnapshot + Send + Sync> =\n    Arc::new(|| SessionSnapshot::from_messages(&[]));\nassert!(session.post_run(Arc::clone(&snapshot_builder)).await?);\nassert!(!session.post_run(snapshot_builder).await?);\n\nwhile let Some(frame) = receiver.recv().await {\n    println!("{frame:?}");\n}',
      },
    ],
  },

  {
    id: 'type-context-engine',
    module: '外部接口',
    name: 'ContextEngine（上下文引擎）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/context/context_engine.rs:162',
    summary: '会话级模型工作记忆管理器：创建/查找 ModelContext，装配处理器，并通过 checkpointer 恢复与保存消息。',
    detail: 'ContextEngine 管理“模型在每个会话中记得什么”，但不直接调用模型、执行工具或调度 Task。它持有 ContextEngineConfig、按 key 保存 ModelContext，并把 ProcessorSpec 实例化为上下文处理器。\n\n'
      + '一次典型生命周期：\n'
      + '1. create_context(session_id) 创建或克隆已有 ModelContext；recover_context(session) 还会从 checkpointer 读取 SessionSnapshot 并覆盖消息；\n'
      + '2. ReActAgent / ReactLoop 在返回的局部 ModelContext 上追加 user、assistant、tool 消息并构造模型窗口；\n'
      + '3. 因 Rust 返回的是 clone，调用方必须用 update_context 写回，否则引擎仍保留修改前的消息；\n'
      + '4. save_contexts 或 save_contexts_for_agent_session 把写回后的消息封装为 SessionSnapshot 交给 checkpointer；未配置 checkpointer 时只保留内存状态；\n'
      + '5. clear_context 只清除引擎内该 key 的上下文，不等同于清理外部持久化快照。\n\n'
      + '处理器机制：new 会幂等注册内置压缩/摘要/卸载/工具结果预算处理器；set_processor_specs 只改变“后续新建上下文”装配的处理器，已经存在的 ModelContext 不会被追溯更新。未知 processor_type 在创建时记录警告并跳过，不会让整个上下文创建失败。\n\n'
      + '并发边界：DuplexController 以 Arc<Mutex<ContextEngine>> 共享本类型。ReactLoop 只在取出或写回上下文时短暂加锁，不在模型和工具的耗时 await 期间持锁；前台通常以 session_id 为 key，后台完成轮可使用 background-{taskId} 隔离上下文。',
    detailLinks: {
      ContextEngineConfig: 'type-context-engine-config',
      ModelContext: 'type-model-context',
      ProcessorSpec: 'type-processor-spec',
      ReActAgent: 'type-react-agent',
      ReactLoop: 'type-react-loop',
      SessionSnapshot: 'type-session-snapshot',
      checkpointer: 'type-shared-checkpointer',
      DuplexController: 'type-duplex-controller',
    },
    fresh: true,
    reviewed: true,
    request: [],
    response: [],
    fields: [
      { name: 'config', type: 'ContextEngineConfig', typeLinks: { ContextEngineConfig: 'type-context-engine-config' }, desc: '消息上限、默认窗口轮次/大小、reload 等上下文策略；创建 ModelContext 时克隆进去' },
      { name: 'contexts', type: 'HashMap<String, ModelContext>', typeLinks: { ModelContext: 'type-model-context' }, desc: '上下文 key → ModelContext；普通 ReAct 路径通常以 session_id 为 key' },
      { name: 'processor_specs', type: 'Vec<ProcessorSpec>', typeLinks: { ProcessorSpec: 'type-processor-spec' }, desc: '只在 fresh_context 时解析并附加到新上下文的处理器声明' },
    ],
    methods: [
      { name: 'new(config)', params: 'ContextEngineConfig', paramsLinks: { ContextEngineConfig: 'type-context-engine-config' }, returns: 'Self', desc: '创建空引擎，并幂等注册八类内置处理器工厂' },
      { name: 'set_processor_specs(specs)', params: 'Vec<ProcessorSpec>', paramsLinks: { ProcessorSpec: 'type-processor-spec' }, returns: '()', desc: '替换处理器声明；只影响之后 fresh 创建的上下文，已有上下文保持原处理器集合' },
      { name: 'create_context(session_id)', params: '&str', returns: 'ModelContext', returnsLinks: { ModelContext: 'type-model-context' }, desc: '存在时返回其 clone；不存在时按 config 和 processor_specs 创建、存入并返回 clone' },
      { name: 'get_context(session_id)', params: '&str', returns: 'Option<&ModelContext>', returnsLinks: { ModelContext: 'type-model-context' }, desc: '只读借用内存中的上下文；不存在时返回 None，不会创建或恢复' },
      { name: 'update_context(session_id, context)', params: '&str, ModelContext', paramsLinks: { ModelContext: 'type-model-context' }, returns: '()', desc: '将调用方修改后的 clone 覆盖写回；应在 save_contexts 前调用以避免保存旧消息' },
      { name: 'recover_context(session)', params: '&Session', paramsLinks: { Session: 'type-session' }, returns: 'Result<ModelContext, BaseError>', returnsLinks: { ModelContext: 'type-model-context' }, desc: '以同进程内存上下文或 fresh 上下文为基础；有 checkpointer 快照时用完整消息覆盖并缓存，恢复错误向上传播', descLinks: { checkpointer: 'type-shared-checkpointer' } },
      { name: 'save_contexts(session)', params: '&Session', paramsLinks: { Session: 'type-session' }, returns: 'Result<(), BaseError>', desc: '单 agent Session 保存入口；从已写回的上下文构造 SessionSnapshot 并调用 checkpointer.save', descLinks: { Session: 'type-session', SessionSnapshot: 'type-session-snapshot', checkpointer: 'type-shared-checkpointer' } },
      { name: 'save_contexts_for_agent_session(session)', params: '&AgentSessionApi', paramsLinks: { AgentSessionApi: 'type-agent-session-api' }, returns: 'Result<(), BaseError>', desc: 'duplex ReactLoop 使用的保存重载；从 AgentSessionApi.inner 取得 session id 与 checkpointer后走相同保存核心', descLinks: { ReactLoop: 'type-react-loop', checkpointer: 'type-shared-checkpointer' } },
      { name: 'clear_context(session_id)', params: '&str', returns: '()', desc: '移除内存 map 中的上下文；不会调用 checkpointer.clear，也不会影响已发出的 clone', descLinks: { checkpointer: 'type-shared-checkpointer' } },
      { name: 'register_processor(type, factory) / has_processor(type)', params: '&str, ProcessorFactory / &str', returns: '() / bool', desc: '模块级全局处理器工厂注册与查询；同名注册覆盖旧 factory，new 会据此避免覆盖宿主自定义实现' },
    ],
    methodsNote: '重要：create_context/recover_context 返回 ModelContext 的值拷贝。消息缓冲和 offload_buffer 随 clone 独立复制，处理器通过 Arc 共享状态；局部消息修改不会自动回到 ContextEngine，必须显式 update_context。',
    methodsNoteLinks: { ModelContext: 'type-model-context', ContextEngine: 'type-context-engine' },
    defsTitle: '内置处理器与执行关系',
    defs: [
      {
        name: '内置处理器类型',
        path: 'crates/openjiuwen-core/src/context/context_engine.rs:118',
        desc: 'ContextEngine::new 注册下列 factory；只有 ProcessorSpec 声明的处理器才会实例化并附加到新 ModelContext。',
        descLinks: { ContextEngine: 'type-context-engine', ProcessorSpec: 'type-processor-spec', ModelContext: 'type-model-context' },
        code: 'CurrentRoundCompressor\nDialogueCompressor\nFullCompactProcessor\nMicroCompactProcessor\nMessageOffloader\nMessageSummaryOffloader\nToolResultBudgetProcessor\nRoundLevelCompressor',
      },
    ],
    examples: [
      {
        text: '普通一轮的最小写回流程。get_context_window 返回的是本次交给模型的窗口，完整缓冲仍由 ModelContext 管理。',
        links: { get_context_window: 'fn-model-context-get-context-window', ModelContext: 'type-model-context' },
        code: 'let mut engine = ContextEngine::new(ContextEngineConfig::default());\nlet mut context = engine.create_context("session-1");\n\ncontext.add_messages(new_messages).await;\nlet window = context\n    .get_context_window(system_messages, tools, None, None, &mut kwargs)\n    .await;\n\n// 模型/工具执行完成后，把新增消息加入 context。\ncontext.add_messages(result_messages).await;\nengine.update_context("session-1", context);\nengine.save_contexts(&session).await?;',
      },
    ],
    java: {
      name: 'ContextEngine（类）',
      location: 'Java agent 创建/取得 ModelContext；行为经 JniContextEngine 下沉到 Rust',
      def: 'crates/openjiuwen-jni/java/com/openjiuwen/core/context/ContextEngine.java:28',
      note: 'Java contextPool 使用 sessionId + contextId 复合 key，并返回共享的 JniModelContext；Rust 本类型使用一个 String key 且返回 ModelContext clone，因此 Rust 调用链多出显式 update_context 写回步骤。',
      noteLinks: { ModelContext: 'type-model-context' },
    },
  },

  {
    id: 'type-async-task-manager',
    module: '内部类',
    name: 'AsyncTaskManager（异步任务管理器）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/controller/modules/task_manager.rs:133',
    summary: '异步任务管理器：TaskManager 的互斥包装（元组结构体）。',
    detail: '异步任务管理器：TaskManager 的 Mutex 包装（元组结构体 pub struct AsyncTaskManager(pub Mutex<TaskManager>)。\n\n'
      + 'DuplexController.task_manager 即本类型（Arc 共享）：任务登记、状态推进与完成后台回调都经它。',
    fresh: true,
    request: [],
    response: [],
    fields: [
      { name: '0', type: 'Mutex<TaskManager>', typeLinks: { TaskManager: 'type-task-manager' }, desc: '内包 TaskManager（互斥访问）' },
    ],
  },

  {
    id: 'type-checkpointer-config',
    module: '内部数据结构',
    name: 'CheckpointerConfig（checkpointer 配置）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/store/checkpoint/mod.rs:502',
    summary: 'checkpointer 配置：type（"in_memory" / "persistence"）+ conf 泛型 map。',
    detail: 'checkpointer 配置：type + conf 两个字段。\n\n'
      + '1. new() 缺省：type "in_memory"、空 conf；\n'
      + '2. RunnerConfig.checkpointer_config 是泛型 map，Runner::start 解析后经 CheckpointerFactory::create(type, conf) 初始化默认 checkpointer；\n'
      + '3. persistence 类型 conf 常用 {db_type: sqlite, db_path}。',
    fresh: true,
    request: [],
    response: [],
    fields: [
      { name: 'type_', type: 'String', desc: '存储类型："in_memory" / "persistence"' },
      { name: 'conf', type: 'HashMap<String, Value>', desc: '存储配置（如 persistence 的 db_type / db_path）' },
    ],
    methods: [
      { name: 'new()', params: '无', returns: 'Self', desc: '缺省：in_memory + 空 conf' },
    ],
  },
{
    id: 'type-parallel-event-queue',
    module: '内部类',
    name: 'ParallelEventQueue（并行事件队列）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/duplexagent/scheduler/parallel_event_queue.rs:42',
    summary: '并行事件队列：主题订阅 / 事件分发 / 运行开关（调度三件套之一）。',
    detail: '并行事件队列（DuplexController.event_queue）：\n'
      + '1. subscriptions：主题 → TopicRegistration（refs 计数 + active 标志，stop 后在途分发短路）；\n'
      + '2. event_handler：事件处理器槽（set_event_handler 挂载）；\n'
      + '3. running：运行开关。\n\n'
      + '调度三件套之一（事件队列 / 任务调度器 / 路由事件处理器），构造于 DuplexController::new。',
    fresh: true,
    request: [],
    response: [],
    fields: [
      { name: 'config', type: 'Arc<RwLock<ControllerConfig>>', desc: '基础配置（共享）' },
      { name: 'event_handler', type: 'Arc<TokioMutex<Option<Arc<dyn EventHandler>>>>', desc: '事件处理器槽' },
      { name: 'subscriptions', type: 'Arc<RwLock<HashMap<String, Arc<TopicRegistration>>>>', desc: '主题订阅表' },
      { name: 'running', type: 'Arc<AtomicBool>', desc: '运行开关' },
    ],
  },

  {
    id: 'type-duplex-task-scheduler',
    module: '内部类',
    name: 'DuplexTaskScheduler（任务调度器）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/duplexagent/scheduler/duplex_task_scheduler.rs:104',
    summary: '任务调度器：任务执行管线 / 执行器与会话注册表 / 后台完成 pin 策略 / 生命周期发布（调度三件套之一）。',
    detail: '任务调度器（DuplexController.task_scheduler，调度三件套之一）：\n'
      + '1. executor_registry / session_registry：任务执行器与会话注册表；\n'
      + '2. execute_pipeline：任务执行管线（后台 checkpoint postRun 需要活消息）；\n'
      + '3. pin_policy / lifecycle_publisher：后台完成 pin 策略与生命周期发布；\n'
      + '4. running_tasks：task id → 运行条目（互斥保护）；session_ua_gate：UA 闸门共享槽。',
    fresh: true,
    detailLinks: { TaskLifecyclePublisher: 'type-task-lifecycle-publisher' },
    request: [],
    response: [],
    fields: [
      { name: 'config', type: 'Arc<RwLock<DuplexControllerConfig>>', desc: '配置（共享）', typeLinks: { DuplexControllerConfig: 'type-duplex-controller-config' } },
      { name: 'task_manager', type: 'Arc<AsyncTaskManager>', desc: '任务管理器', typeLinks: { AsyncTaskManager: 'type-async-task-manager' } },
      { name: 'event_queue', type: 'Arc<ParallelEventQueue>', desc: '事件队列', typeLinks: { ParallelEventQueue: 'type-parallel-event-queue' } },
      { name: 'card', type: 'AgentCard', desc: '身份卡', typeLinks: { AgentCard: 'type-agent-card' } },
      { name: 'executor_registry / session_registry', type: 'Arc<...>', desc: '任务执行器 / 调度会话注册表' },
      { name: 'execute_pipeline', type: 'Arc<TaskExecutePipeline>', desc: '任务执行管线' },
      { name: 'running_tasks', type: 'Arc<Mutex<HashMap<String, RunningTaskEntry>>>', desc: '运行中任务表' },
      { name: 'session_ua_gate', type: 'Arc<RwLock<Option<Arc<SessionUaGate>>>>', desc: 'UA 闸门共享槽', typeLinks: { SessionUaGate: 'type-session-ua-gate' } },
      { name: 'running', type: 'Arc<AtomicBool>', desc: '运行开关' },
    ],
  },

  {
    id: 'type-matcher-registry',
    module: '内部类',
    name: 'MatcherRegistry（matcher 注册表）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/duplexagent/matcher/matcher_registry.rs:20',
    summary: 'task matcher 注册表：按优先级有序的 matcher 列表 + id 索引。',
    detail: 'task matcher 注册表（DuplexController.matcher_registry）：\n'
      + '1. matchers：按优先级有序的 matcher 列表（低值先跑）；\n'
      + '2. matcher_by_id：稳定 id 索引（日志与查找）。\n\n'
      + 'DuplexController 的 add_matcher / add_matcher_with_priority / remove_matcher 即操作本表。',
    fresh: true,
    request: [],
    response: [],
    fields: [
      { name: 'matchers', type: 'Vec<Arc<dyn TaskMatcher>>', desc: '按优先级有序的 matcher 列表' },
      { name: 'matcher_by_id', type: 'HashMap<String, Arc<dyn TaskMatcher>>', desc: 'id → matcher 索引' },
    ],
  },

  {
    id: 'type-session-ua-gate',
    module: '内部类',
    name: 'SessionUaGate（会话 UA 闸门）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/duplexagent/ua/session_ua_gate.rs:22',
    summary: '会话级 UA 原子性闸门：按轮次序号协调 User+Assistant 对的提交。',
    detail: '会话级 UA 原子性闸门（DuplexController.session_ua_gate）：\n'
      + '1. sessions：会话 → SessionState（next_turn / last_completed_turn / skipped_turns 轮次簿记 + watch 通知）；\n'
      + '2. enable_session_ua_atomicity 开启时，User+Assistant 对按轮次顺序原子提交。',
    fresh: true,
    request: [],
    response: [],
    fields: [
      { name: 'sessions', type: 'RwLock<HashMap<String, Arc<SessionState>>>', desc: '会话状态表（轮次簿记 + 通知）' },
    ],
  },

  {
    id: 'type-event-handler',
    module: '内部类',
    name: 'EventHandler（路由事件处理器）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/controller/modules/event_handler.rs:33',
    summary: '路由事件处理器 trait（Any 下转）：input / task 交互 / 完成 / 失败 / follow-up 五类事件。',
    detail: '路由事件处理器 trait（带 Any 下转）：\n'
      + '五个处理入口：handle_input / handle_task_interaction / handle_task_completion / handle_task_failed / handle_follow_up，入参 EventHandlerInput、返回可选 JSON。\n\n'
      + 'DuplexController.set_event_handler 挂载（共享槽位，set_config 会传播到已挂载的处理器）。',
    fresh: true,
    request: [],
    response: [],
    methods: [
      { name: 'handle_input(input)', params: 'EventHandlerInput', paramsLinks: { EventHandlerInput: 'type-event-handler-input' }, returns: 'Option<serde_json::Value>', desc: '用户输入事件' },
      { name: 'handle_task_interaction(input)', params: 'EventHandlerInput', returns: 'Option<serde_json::Value>', desc: '任务交互事件' },
      { name: 'handle_task_completion(input)', params: 'EventHandlerInput', returns: 'Option<serde_json::Value>', desc: '任务完成事件' },
      { name: 'handle_task_failed(input)', params: 'EventHandlerInput', returns: 'Option<serde_json::Value>', desc: '任务失败事件' },
      { name: 'handle_follow_up(input)', params: 'EventHandlerInput', returns: 'Option<serde_json::Value>', desc: 'follow-up 事件' },
    ],
  },

  {
    id: 'type-ua-commit-listener',
    module: '内部类',
    name: 'UaCommitListener（UA 提交监听器）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/duplexagent/ua/ua_commit_listener.rs:8',
    summary: 'UA 提交监听器 trait：UA 对提交后的回调（session + 轮次序号）。',
    detail: 'UA 提交监听器 trait：UA 对（User+Assistant）提交成功后回调 on_ua_pair_committed(session_id, ua_turn_seq)。\n\n'
      + 'DuplexController.ua_commit_listener 持有（Arc<RwLock<...>> 读写；NoOpUaCommitListener 为缺省空实现）。',
    fresh: true,
    request: [],
    response: [],
    methods: [
      { name: 'on_ua_pair_committed(session_id, ua_turn_seq)', params: '&str, i32', returns: '无', desc: 'UA 对提交回调' },
    ],
  },

  {
    id: 'type-input-event',
    module: '内部数据结构',
    name: 'InputEvent（输入事件）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/controller/schema/event.rs:35',
    summary: '输入事件：flatten Event 基座 + 输入数据帧列表（DuplexController.stream 的入参）。',
    highlight: true,
    top: 7,
    detailLinks: { DuplexController: 'type-duplex-controller', Event: 'type-event', EventType: 'type-event-type', DataFrame: 'type-data-frame' },
    detail: '输入事件（DuplexController.stream 的入参）：\n'
      + '1. base：flatten 的 Event 基座（EventType::Input）；\n'
      + '2. input_data：DataFrame 列表（文本 / JSON 帧）。\n\n'
      + '便捷构造：from_text(text) / from_json(value)。',
    request: [],
    response: [],
    fields: [
      { name: 'base', type: 'Event', typeLinks: { Event: 'type-event' }, desc: '事件基座（flatten 序列化）' },
      { name: 'input_data', type: 'Vec<DataFrame>', typeLinks: { DataFrame: 'type-data-frame' }, desc: '输入数据帧' },
    ],
    methods: [
      { name: 'from_text(text)', params: '&str', returns: 'Self', desc: '文本输入构造（TextDataFrame 单帧）' },
      { name: 'from_json(data)', params: 'serde_json::Value', returns: 'Self', desc: 'JSON 输入构造（JsonDataFrame 单帧）' },
      { name: 'from_user_input(user_input)', params: 'serde_json::Value', returns: 'Result<Self, BaseError>', desc: '原始用户输入构造（镜像 java fromUserInput）：String → from_text；Map/Object → from_json；其他类型 Err("Unsupported user input type")——合成事件与用户入口都走它' },
    ],
  },

  {
    id: 'type-task-matcher',
    module: '内部类',
    name: 'TaskMatcher（任务匹配器）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/duplexagent/matcher/task_matcher.rs:24',
    summary: '任务匹配器 trait：优先级 + 稳定 id + 查询匹配 + 工具调用构建。',
    detail: '任务匹配器 trait（MatcherRegistry 的元素）：\n'
      + '1. get_priority：优先级（低值先跑）；get_matcher_id：稳定标识（日志与注册表查找）；\n'
      + '2. match_query：用户查询匹配（MatchContext → MatchResult）；\n'
      + '3. build_tool_calls：把匹配结果构建成工具调用。',
    fresh: true,
    request: [],
    response: [],
    methods: [
      { name: 'get_priority()', params: '无', returns: 'i32', desc: '优先级（低值先跑）' },
      { name: 'get_matcher_id()', params: '无', returns: '&str', desc: '稳定 matcher 标识' },
      { name: 'match_query(query, context)', params: '&str, &MatchContext', paramsLinks: { MatchContext: 'type-match-context' }, returns: 'MatchResult', returnsLinks: { MatchResult: 'type-match-result' }, desc: '查询匹配' },
      { name: 'build_tool_calls(...)', params: '匹配结果', returns: '工具调用', desc: '从匹配结果构建工具调用' },
    ],
  },
];
