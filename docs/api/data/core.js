// core 体系数据：runner / 资源管理 / session / 错误 / 其他核心类型与零碎结构
// 条目字段说明见 index.html 顶部数据模型注释。
const DOC_CORE = [
{
    id: 'runner-instantiate',
    module: '外部接口',
    name: 'Runner::global()',
    method: '实例化',
    path: 'crates/openjiuwen-core/src/runner/runner.rs:85',
    summary: '进程全局 Runner 单例的懒初始化入口：global() / resource_mgr() / callback_framework() / pubsub()。',
    detail: 'Rust 侧 Runner 为零大小单例结构体（pub struct Runner），无显式构造函数；进程全局组件在首次访问时经 OnceLock 懒初始化：\n\n'
      + '1. global()（resource_mgr() 为其别名）：返回 Arc<RwLock<ResourceMgr>>，首次调用创建 ResourceMgr::new()，所有调用方（含 JNI/PyO3 绑定与运行时调度路径）共享同一实例；\n'
      + '2. callback_framework()：返回 Arc<CallbackFramework>，全局唯一回调注册表；\n'
      + '3. pubsub()：返回 LocalMessageQueue，本地发布订阅门面（no-op 桩）。\n\n'
      + '全局 RunnerConfig 不经构造传入：由 set_config 显式设置，未设置时 get_config 返回默认值。Rust 无集中构造点：各全局组件在首次访问时经 OnceLock 独立懒初始化。',
    request: [],
    response: [
      { name: 'global() / resource_mgr()', type: 'Arc<RwLock<ResourceMgr>>', link: 'type-resource-mgr', desc: '进程全局资源管理器单例，首次调用时懒创建' },
      { name: 'callback_framework()', type: 'Arc<CallbackFramework>', desc: '进程全局回调框架单例，懒创建' },
      { name: 'pubsub()', type: 'LocalMessageQueue', desc: '进程全局本地消息队列（no-op 门面），懒创建' },
      { name: 'get_config()', type: 'RunnerConfig', desc: '全局配置；未经 set_config 时为默认值' },
    ],
    example: '// 真实调用点：jiuwen-va/src-tauri/src/bbp_demo.rs:919（注册 Media 工具）\n'
      + '{\n'
      + '    let manager = Runner::global();\n'
      + '    let mut manager = manager.write().await;\n'
      + '    for tool in &tools {\n'
      + '        manager.add_tool(Arc::clone(tool), true);\n'
      + '        manager.add_tool_with_id(tool.card().id(), Arc::clone(tool), "media-agent");\n'
      + '    }\n'
      + '}\n'
      + '\n'
      + '// 另一处：bbp_demo.rs:1061（注册 System 的 record_delegation_result 工具）\n'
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
    path: 'crates/openjiuwen-core/src/runner/runner.rs:144',
    summary: '启动全局 Runner：置启动标志、注册内置 checkpointer 并初始化默认 checkpointer。',
    detail: 'Runner 生命周期入口，幂等，可重复调用。启动时依次执行：\n\n'
      + '1. 将全局 started 标志置为 true（AtomicBool，SeqCst 顺序）；\n'
      + '2. 向 CheckpointerFactory 注册内置 checkpointer provider（in_memory / persistence），OnceLock 保证进程内只注册一次；宿主若先注册了同名 provider 则优先（register 不覆盖已有槽位）；\n'
      + '3. 若 RunnerConfig.checkpointer_config 存在：解析 type（缺省 "in_memory"）与 conf（缺省空 map），调用 CheckpointerFactory::create；成功则设为进程默认 checkpointer，失败仅记录日志并保留默认 in-memory checkpointer（配置错误不阻塞启动）。\n\n'
      + '分布式模式的 MessageQueue 与 ReplyTopicSubscription 分支未下沉到 rust core（deferred drunner/）；本地 pubsub() 为 no-op。\n\n'
      + '启动状态通过 is_started() / is_stopped() 查询；stop() 将标志复位。',
    request: [],
    response: [],
    example: '// 真实调用点：jiuwen-va/src-tauri/src/bbp_demo.rs:766（build_runtime() 开头第一条语句）\n'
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
    path: 'crates/openjiuwen-core/src/runner/resource.rs:267',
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
      { name: 'mcp_server_resources', type: 'HashMap<String, McpServerResource>', typeLinks: { McpServerResource: 'type-mcp-server-resource' }, desc: 'MCP server 资源：server_id → 存活 client + 已发现工具 id + 刷新时机' },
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
        path: 'runner/resource.rs:54',
        desc: '框架自定义的 id+tag 注册容器（非 Rust 原生类型，底层 std HashMap）。agent / tool / sys_operation 三类注册表都由它承载。',
        code: 'pub struct TaggedRegistry<T> {\n    entries: HashMap<String, TaggedEntry<T>>, // id → 资源+标签\n}',
      },
      {
        name: 'TaggedEntry<T>',
        path: 'runner/resource.rs:47',
        desc: '注册表单个条目：资源值 + 标签集合（私有，仅 TaggedRegistry 内部使用）。',
        code: 'struct TaggedEntry<T> {\n    value: T,\n    tags: HashSet<String>,\n}',
      },
      {
        name: 'RemoveOutcome<T>',
        path: 'runner/resource.rs:38',
        desc: '带标签移除操作的三态结果，区分"id 不存在"与"存在但标签不匹配"，调用方可自定 skip_missing_tag 语义。',
        code: 'pub enum RemoveOutcome<T> {\n    Removed(T),   // 已移除并返回旧值\n    NotFound,     // 该 id 下无资源\n    TagMismatch,  // 资源存在但标签不匹配\n}',
      },
      {
        name: 'TagUpdateStrategy',
        path: 'runner/base/tag_match_strategy.rs:63',
        desc: '更新标签策略：Merge = 合并，Replace = 替换。注意 Replace 的字符串值是 "isReplace"，默认 Merge。',
        code: 'pub enum TagUpdateStrategy { Merge, Replace }  // as_str: "merge" / "isReplace"',
      },
      {
        name: 'tag 常量',
        path: 'runner/base/tag_match_strategy.rs:10',
        desc: '标签常量模块。',
        code: 'pub mod tag {\n    pub const ALL: &str = "*";            // 匹配所有资源\n    pub const GLOBAL: &str = "__global__"; // 无标签资源的默认标签\n    pub const ACTIVE: &str = "__active__";\n    pub const INACTIVE: &str = "__inactive__";\n}',
      },
      {
        name: 'tags_match()',
        path: 'runner/base/tag_match_strategy.rs:103',
        desc: '标签匹配规则的唯一实现点（resource-manager 与 remote-client 都走这里）：query_tags 为空恒匹配；All 要求全命中，Any 命中其一。',
        code: 'pub fn tags_match(\n    resource_tags: &[String],\n    query_tags: &[String],\n    strategy: TagMatchStrategy,\n) -> bool',
      },
      {
        name: 'AgentEntry',
        path: 'runner/resource.rs:213',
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
    summary: 'duplex 控制器组合器：调度三件套（事件队列/任务调度器/路由处理器）+ matcher 注册表 + 并行流式面。',
    detail: 'duplex 控制器：组装 scheduler 三件套（ParallelEventQueue / DuplexTaskScheduler / RoutingEventHandler），'
      + '暴露 matcher registry 与并行流式面。\n\n'
      + '与 AsyncMcpTool 的关系：AsyncTaskKwargs.controller 即本类型——'
      + 'invoke_with_kwargs 的 task 模式需要 controller（lookup_session 按 session_id 解析 TaskScopedAgentSessionApi、'
      + '管理 UA 原子性与事件分发）。\n\n'
      + 'host_agent 是宿主 agent 的 Weak 回引（DuplexReActAgent::init 绑定一次）：'
      + '进度发布方靠它解析宿主的 ProgressQueryFormatterSource 定制 U* 文案；Weak 打破宿主→控制器所有权环。',
    request: [],
    response: [],
    fields: [
      { name: 'card', type: 'AgentCard', desc: '所属 agent 身份卡' },
      { name: 'config', type: 'Arc<RwLock<DuplexControllerConfig>>', desc: '共享可变控制器配置（set_config 对事件处理器可见）' },
      { name: 'ability_manager', type: 'Arc<DuplexAbilityManager>', desc: 'duplex 能力管理器' },
      { name: 'context_engine', type: 'Arc<Mutex<ContextEngine>>', desc: '上下文引擎' },
      { name: 'task_manager', type: 'Arc<AsyncTaskManager>', desc: '异步任务管理器' },
      { name: 'event_queue', type: 'Arc<ParallelEventQueue>', desc: '并行事件队列' },
      { name: 'task_scheduler', type: 'Arc<DuplexTaskScheduler>', desc: '任务调度器' },
      { name: 'event_handler', type: 'Arc<Mutex<Option<Arc<dyn EventHandler>>>>', desc: '路由事件处理器（set_event_handler 挂载）' },
      { name: 'matcher_registry', type: 'Arc<MatcherRegistry>', desc: 'task matcher 注册表' },
      { name: 'session_ua_gate', type: 'Arc<SessionUaGate>', desc: 'UA 原子性闸门' },
      { name: 'ua_commit_listener', type: 'Arc<RwLock<Arc<dyn UaCommitListener>>>', desc: 'UA 提交监听器' },
      { name: 'started', type: 'Arc<Mutex<bool>>', desc: '启动标志' },
      { name: 'host_agent', type: 'OnceLock<Weak<dyn DuplexHostAgent>>', desc: '宿主 agent 的 Weak 回引（bind_host_agent 绑定一次）' },
    ],
    methods: [
      { name: 'new(card, config, ability_manager, context_engine)', params: 'AgentCard, DuplexControllerConfig, Arc<DuplexAbilityManager>, ContextEngine', returns: 'Self', desc: '组装三件套并初始化全部字段' },
      { name: 'start()', params: '无', returns: '()', desc: '启动调度器与事件队列（async）' },
      { name: 'stop()', params: '无', returns: '()', desc: '停止（async）' },
      { name: 'set_event_handler(handler)', params: 'Arc<dyn EventHandler>', returns: '()', desc: '挂载路由事件处理器（async）' },
      { name: 'stream(inputs, session, stream_modes)', params: 'InputEvent, Arc<TaskScopedAgentSessionApi>, Option<Vec<StreamMode>>', returns: 'Result<ParallelControllerStream, BaseError>', desc: '并行/非并行流式入口（按 config 的 parallel_session_queries 分流）' },
      { name: 'add_matcher(matcher) / add_matcher_with_priority / remove_matcher', params: 'Arc<dyn TaskMatcher>, i32 / &str', returns: '&Self', desc: 'matcher 注册/移除（链式）' },
      { name: 'card()', params: '无', returns: '&AgentCard', desc: '身份卡' },
      { name: 'config() / set_config(config)', params: 'DuplexControllerConfig', returns: 'DuplexControllerConfig / ()', desc: '配置读写；set_config 会传播到事件处理器' },
      { name: 'lookup_session(session_id)', params: '&str', returns: 'Option<Arc<TaskScopedAgentSessionApi>>', desc: '按 id 解析 session（AsyncMcpTool kwargs 用它填 session）' },
      { name: 'ability_manager() / context_engine() / task_manager() / event_queue() / task_scheduler() / matcher_registry() / session_ua_gate() / event_handler()', params: '无', returns: '对应组件引用', desc: '各组件访问器' },
      { name: 'ua_commit_listener() / set_ua_commit_listener(listener)', params: 'Arc<dyn UaCommitListener>', returns: 'Arc<dyn UaCommitListener> / ()', desc: 'UA 提交监听器读写（async）' },
      { name: 'wire_ua_atomicity(react_loop)', params: 'Option<&ReactLoop>', returns: '()', desc: '接线 UA 原子性（async）' },
      { name: 'add_task_executor(...)', params: '—', returns: '()', desc: '注册任务执行器（async）' },
      { name: 'host_agent()', params: '无', returns: 'Option<Arc<dyn DuplexHostAgent>>', desc: '升级 Weak 回引取宿主' },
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
    request: [],
    response: [],
    fields: [
      { name: 'inner', type: 'Arc<AgentSessionApi>', desc: '底层 AgentSessionApi（pre_run / 流通道等基础能力）' },
      { name: 'task_writers', type: 'Mutex<HashMap<String, StreamWriter>>', desc: 'task_id → 流写入器（task 级流路由）' },
      { name: 'current_task_id', type: 'Mutex<Option<String>>', desc: '当前 task id' },
      { name: 'attrs', type: 'Mutex<HashMap<String, serde_json::Value>>', desc: '扩展属性 KV' },
      { name: 'pre_run_hooks', type: 'Mutex<Vec<TaskScopedPreRunHook>>', desc: 'pre_run 后置钩子' },
    ],
    methods: [
      { name: 'builder()', params: '无', returns: 'TaskScopedAgentSessionApiBuilder', desc: '流式构造入口' },
      { name: 'create(session_id, envs, card) / create_with_stream_modes(...)', params: 'Option<&str>, Option<&HashMap<String, Value>>, AgentCard', returns: 'Self', desc: '便捷构造' },
      { name: 'from_inner(inner) / new(...)', params: 'Arc<AgentSessionApi>', returns: 'Self', desc: '包装已有 AgentSessionApi' },
      { name: 'session_id()', params: '无', returns: '&str', desc: 'session id' },
      { name: 'get_inner() / inner_arc()', params: '无', returns: '&AgentSessionApi / Arc<AgentSessionApi>', desc: '取底层 session' },
      { name: 'get_attr / get_attr_or / get_attr_typed / put_attr / get_attrs / has_attr', params: 'key 等', returns: 'Option<Value> / Value / T / HashMap', desc: 'attrs KV 读写' },
      { name: 'add_pre_run_hook(hook)', params: 'TaskScopedPreRunHook', returns: '无', desc: '追加 pre_run 钩子' },
      { name: 'pre_run(inputs)', params: 'Option<&serde_json::Value>', returns: 'Result<bool, BaseError>', desc: '先跑 inner.pre_run 再依次执行钩子（async）' },
      { name: 'bind_task_writer / bind_stream_task_writer / unbind_task_writer(task_id)', params: '&str', returns: '无', desc: 'task 级流写入器绑定/解绑' },
      { name: 'set_current_task(task_id) / clear_current_task() / current_task_id()', params: 'Option<&str>', returns: '无 / Option<String>', desc: '当前 task id 管理' },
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
        path: 'sys_operation/card.rs:8',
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
    summary: 'agent 身份/元数据卡：flatten BaseCard + 可选输入/输出参数 schema；tool_info() 把 agent 描述为可调用工具。',
    detail: 'agent 身份/元数据卡：flatten 内嵌 BaseCard，'
      + '另带可选输入/输出参数 schema。\n\n'
      + 'ResourceMgr.add_agent 用它注册；Runner::run_agent 按 id 解析；task_scoped session 构造也持本类型。\n\n'
      + 'tool_info() 把 agent 描述为可调用工具（ToolInfo::new(name, description, input_params_as_map)）——A2A 场景把 agent 当工具调用时用。',
    request: [],
    response: [],
    fields: [
      { name: 'base', type: 'BaseCard', link: 'type-base-card', desc: '身份基卡（id / name / description，flatten 序列化）' },
      { name: 'input_params', type: 'Option<serde_json::Value>', desc: '输入参数 JSON Schema（None 不序列化）' },
      { name: 'output_params', type: 'Option<serde_json::Value>', desc: '输出参数 JSON Schema（None 不序列化）' },
    ],
    methods: [
      { name: 'new(id, name, description)', params: '&str ×3', returns: 'Self', desc: '创建卡片，input/output_params 为 None' },
      { name: 'id() / name() / description()', params: '无', returns: '&str', desc: '读 base 对应字段' },
      { name: 'input_params() / output_params()', params: '无', returns: 'Option<&Value>', desc: '读参数 schema' },
      { name: 'set_input_params(params) / set_output_params(params)', params: 'Option<Value>', returns: '无', desc: '写参数 schema' },
      { name: 'get_input_params_as_map() / get_output_params_as_map()', params: '无', returns: 'Value', desc: '解析为 JSON object（resolve_params：Object→clone，其他→空 object）' },
      { name: 'tool_info()', params: '无', returns: 'ToolInfo', returnsLinks: { ToolInfo: 'type-tool-info' }, desc: '把 agent 描述为可调用工具（name/description/input_params_as_map）' },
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
    path: 'crates/openjiuwen-core/src/foundation/llm/model.rs:24',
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
    path: 'crates/openjiuwen-core/src/foundation/prompt/template.rs:7',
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
    path: 'crates/openjiuwen-core/src/runner/base/tag_match_strategy.rs:27',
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
    path: 'crates/openjiuwen-core/src/runner/resource.rs:209',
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
        path: 'runner/resource.rs:209',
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
    path: 'crates/openjiuwen-core/src/common/exception.rs:1379',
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
    detailLinks: { StatusCode: 'type-status-code' },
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
        path: 'common/exception.rs:1581',
        desc: '错误构造辅助（status 的 errmsg 作模板）；另有 build_error_with_cause 带底层原因。外部构造错误的唯一入口。',
        codeLinks: { StatusCode: 'type-status-code', BaseError: 'type-base-error' },
        code: 'pub fn build_error(status: StatusCode, message: impl Into<String>) -> BaseError',
      },
      {
        name: 'format_template(template, params)',
        path: 'common/exception.rs',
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
        path: 'common/exception.rs:1875',
        desc: 'Builder 式错误构造辅助：携带 StatusCode + params，new(status) + with(key, value) + build(message) 生成带模板参数的 BaseError。',
        code: 'pub struct StatusCodeTemplate {\n    pub status: StatusCode,\n    pub params: HashMap<String, Value>,\n}\n\nimpl StatusCodeTemplate {\n    pub fn new(status: StatusCode) -> Self {\n        Self { status, params: HashMap::new() }\n    }\n    pub fn with(mut self, key: impl Into<String>, value: Value) -> Self {\n        self.params.insert(key.into(), value);\n        self\n    }\n    pub fn build(self, message: impl Into<String>) -> BaseError {\n        build_error_with_params(self.status, message, self.params)\n    }\n}',
      },
      {
        name: 'StatusCodeSpec',
        path: 'common/exception.rs:1906',
        desc: '状态码数据 spec（code + name + errmsg），StatusCodeSpec::from(status) 从枚举提取三元组（inherent 方法，非 From trait，不能 .into()）。定位：工具/代码生成的对齐辅助（配合 migrate 测试的 codegen 模板对齐）；当前生产代码无调用方，仅 exception.rs 自身测试使用。',
        code: 'pub struct StatusCodeSpec {\n    pub code: i32,\n    pub name: &\'static str,\n    pub errmsg: &\'static str,\n}\n\nimpl StatusCodeSpec {\n    pub fn from(status: StatusCode) -> Self {\n        Self {\n            code: status.code(),\n            name: status.name(),\n            errmsg: status.errmsg(),\n        }\n    }\n}',
      },
      {
        name: 'build_error(status, message)',
        path: 'common/exception.rs:1581',
        desc: '错误构造辅助：errmsg 存为模板（template_message / raw_message），message 参数存为错误的 message 字段——两者并列存储，message 不填进模板；返回 BaseError（不是字符串）。外部构造错误的唯一入口。',
        codeLinks: { BaseError: 'type-base-error' },
        code: 'pub fn build_error(status: StatusCode, message: impl Into<String>) -> BaseError',
      },
      {
        name: 'build_error_with_cause(status, message, cause)',
        path: 'common/exception.rs:1587',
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
];
