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
      { name: 'callback_framework()', type: 'Arc<CallbackFramework>', link: 'type-callback-framework', desc: '进程全局回调框架单例，懒创建' },
      { name: 'pubsub()', type: 'LocalMessageQueue', link: 'type-local-message-queue', desc: '进程全局本地消息队列（no-op 门面），懒创建' },
      { name: 'get_config()', type: 'RunnerConfig', link: 'type-runner-config', desc: '全局配置；未经 set_config 时为默认值' },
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
    detailLinks: { CheckpointerFactory: 'type-checkpointer-factory' },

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
    path: 'crates/openjiuwen-core/src/runner/resource.rs:275',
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
        path: 'runner/resource.rs:55',
        desc: '框架自定义的 id+tag 注册容器（非 Rust 原生类型，底层 std HashMap）。agent / tool / sys_operation 三类注册表都由它承载。',
        code: 'pub struct TaggedRegistry<T> {\n    entries: HashMap<String, TaggedEntry<T>>, // id → 资源+标签\n}',
      },
      {
        name: 'TaggedEntry<T>',
        path: 'runner/resource.rs:48',
        desc: '注册表单个条目：资源值 + 标签集合（私有，仅 TaggedRegistry 内部使用）。',
        code: 'struct TaggedEntry<T> {\n    value: T,\n    tags: HashSet<String>,\n}',
      },
      {
        name: 'RemoveOutcome<T>',
        path: 'runner/resource.rs:39',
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
        path: 'runner/resource.rs:214',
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
      { name: 'config', type: 'Arc<RwLock<DuplexControllerConfig>>', typeLinks: { DuplexControllerConfig: 'type-duplex-controller-config' }, desc: '共享可变控制器配置（set_config 对事件处理器可见）' },
      { name: 'ability_manager', type: 'Arc<DuplexAbilityManager>', desc: 'duplex 能力管理器' },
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
      { name: 'new(card, config, ability_manager, context_engine)', params: 'AgentCard, DuplexControllerConfig, Arc<DuplexAbilityManager>, ContextEngine', returns: 'Self', desc: '组装三件套并初始化全部字段' },
      { name: 'start()', params: '无', returns: '()', desc: '启动调度器与事件队列（async）' },
      { name: 'stop()', params: '无', returns: '()', desc: '停止（async）' },
      { name: 'set_event_handler(handler)', params: 'Arc<dyn EventHandler>', returns: '()', desc: '挂载路由事件处理器（async）' },
      { name: 'stream(inputs, session, stream_modes)', params: 'InputEvent, Arc<TaskScopedAgentSessionApi>, Option<Vec<StreamMode>>', paramsLinks: { StreamMode: 'type-stream-mode', InputEvent: 'type-input-event' }, returns: 'Result<ParallelControllerStream, BaseError>', returnsLinks: { ParallelControllerStream: 'type-parallel-controller-stream' }, desc: '并行/非并行流式入口（按 config 的 parallel_session_queries 分流）' },
      { name: 'add_matcher(matcher) / add_matcher_with_priority / remove_matcher', params: 'Arc<dyn TaskMatcher>, i32 / &str', returns: '&Self', desc: 'matcher 注册/移除（链式）' },
      { name: 'card()', params: '无', returns: '&AgentCard', desc: '身份卡' },
      { name: 'config() / set_config(config)', params: 'DuplexControllerConfig', returns: 'DuplexControllerConfig / ()', desc: '配置读写；set_config 会传播到事件处理器' },
      { name: 'lookup_session(session_id)', params: '&str', returns: 'Option<Arc<TaskScopedAgentSessionApi>>', desc: '按 id 解析 session（AsyncMcpTool kwargs 用它填 session）' },
      { name: 'ability_manager() / context_engine() / task_manager() / event_queue() / task_scheduler() / matcher_registry() / session_ua_gate() / event_handler()', params: '无', returns: '对应组件引用', desc: '各组件访问器' },
      { name: 'ua_commit_listener() / set_ua_commit_listener(listener)', params: 'Arc<dyn UaCommitListener>', returns: 'Arc<dyn UaCommitListener> / ()', desc: 'UA 提交监听器读写（async）' },
      { name: 'wire_ua_atomicity(react_loop)', params: 'Option<&ReactLoop>', paramsLinks: { ReactLoop: 'type-react-loop' }, returns: '()', desc: '接线 UA 原子性（async）' },
      { name: 'add_task_executor(...)', params: '—', returns: '()', desc: '注册任务执行器（async）' },
      { name: 'host_agent()', params: '无', returns: 'Option<Arc<dyn DuplexHostAgent>>', desc: '升级 Weak 回引取宿主' },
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
    request: [],
    response: [],
    fields: [
      { name: 'inner', type: 'Arc<AgentSessionApi>', link: 'type-agent-session-api', desc: '底层 AgentSessionApi（pre_run / 流通道等基础能力）' },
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
    path: 'crates/openjiuwen-core/src/runner/resource.rs:210',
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
        path: 'runner/resource.rs:210',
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
    path: 'crates/openjiuwen-core/src/runner/mq/queue.rs:320',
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
    path: 'crates/openjiuwen-core/src/runner/runner_config.rs:190',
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
    path: 'crates/openjiuwen-core/src/session/checkpointer/mod.rs:460',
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
    summary: 'DuplexController 配置：并行协调 / 会话并发 / UA 原子性 / 后台完成事件 / rail 角色等开关。',
    detail: 'DuplexController 的配置（内嵌 ControllerConfig base + duplex 专属开关）。\n\n'
      + '关键开关：\n'
      + '1. allow_parallel_session_queries：同会话多查询并发；\n'
      + '2. enable_session_ua_atomicity：User+Assistant 对按轮次原子提交；\n'
      + '3. enable_in_flight_delegation_placeholder / enable_background_completion_event：远端委派占位与后台完成事件；\n'
      + '4. rail_role / worker_bg_history_mode / enable_mcp_input_resp：内置 rail 捆绑与 worker 历史模式。\n\n'
      + 'DuplexReActAgent.configure 时传入（configure_with_config），并自动注册标准 Rails。',
    fresh: true,
    request: [],
    response: [],
    fields: [
      { name: 'base', type: 'ControllerConfig', typeLinks: { ControllerConfig: 'type-controller-config' }, desc: '基础控制器配置' },
      { name: 'default_task_type', type: 'String', desc: '默认任务类型（缺省 "default_task_type"）' },
      { name: 'enable_parallel_coordination', type: 'bool', desc: '并行协调开关' },
      { name: 'enable_immediate_matcher_tool_dispatch', type: 'bool', desc: 'matcher 工具即时分发' },
      { name: 'allow_parallel_session_queries', type: 'bool', desc: '同会话多查询并发' },
      { name: 'enable_session_ua_atomicity', type: 'bool', desc: 'UA 按轮次原子提交' },
      { name: 'enable_in_flight_delegation_placeholder', type: 'bool', desc: 'in-flight 委派占位' },
      { name: 'enable_background_completion_event', type: 'bool', desc: '后台完成事件' },
      { name: 'rail_role', type: 'RailRole', typeLinks: { RailRole: 'type-rail-role' }, desc: '内置 duplex rail 捆绑角色' },
      { name: 'worker_bg_history_mode', type: 'WorkerBgHistoryMode', typeLinks: { WorkerBgHistoryMode: 'type-worker-bg-history-mode' }, desc: 'worker 后台历史模式' },
      { name: 'enable_mcp_input_resp', type: 'bool', desc: '安装 McpInputResp 专用 rails' },
    ],
  },

  {
    id: 'type-agent-session-api',
    module: '外部接口',
    name: 'AgentSessionApi（agent 会话门面）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/session/agent_session.rs:349',
    summary: '基础 agent 会话门面：session id + 底层 AgentSession + 身份卡 + 运行态与交互上下文。',
    detail: '基础 agent 会话门面（TaskScopedAgentSessionApi 的内嵌底层）：\n'
      + '1. inner：底层 AgentSession（pre_run / 流通道等基础能力）；\n'
      + '2. run_state：运行状态原子标志；interaction：简单交互上下文；\n'
      + '3. 实现 SessionRef 的 as_agent_session_api 受控下转（返回 Some(self)）。\n\n'
      + '构造：with_envs_card_modes（session_id 缺省生成 Uuid）/ create / pre_run 等。',
    fresh: true,
    request: [],
    response: [],
    fields: [
      { name: 'session_id', type: 'String', desc: '会话 id（缺省生成 Uuid）' },
      { name: 'inner', type: 'Arc<AgentSession>', typeLinks: { AgentSession: 'type-agent-session' }, desc: '底层 AgentSession' },
      { name: 'card', type: 'AgentCard', link: 'type-agent-card', desc: '身份卡' },
      { name: 'run_state', type: 'AtomicU8', desc: '运行状态原子标志' },
      { name: 'interaction', type: 'Mutex<Option<SimpleAgentInteraction>>', typeLinks: { SimpleAgentInteraction: 'type-simple-agent-interaction' }, desc: '简单交互上下文' },
    ],
    methods: [
      { name: 'with_envs_card_modes(session_id, envs, card, stream_modes)', params: 'Option<&str>, Option<&HashMap<String, Value>>, AgentCard, Option<Vec<StreamMode>>', paramsLinks: { StreamMode: 'type-stream-mode' }, returns: 'Self', desc: '完整构造（session_id 缺省生成 Uuid）' },
      { name: 'pre_run(inputs)', params: 'Option<&serde_json::Value>', returns: 'Result<bool, BaseError>', desc: '会话预跑（async）' },
    ],
  },

  {
    id: 'type-context-engine',
    module: '外部接口',
    name: 'ContextEngine（上下文引擎）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/context_engine/engine.rs:162',
    summary: '上下文引擎：配置 + 多 ModelContext 管理 + 处理器 spec 附加。',
    detail: '上下文引擎：\n'
      + '1. contexts：按会话维护的 ModelContext 集合；\n'
      + '2. processor_specs：附加到每个新建上下文的处理器 spec（ReActAgent 从配置注入）；\n'
      + '3. new 时 ensure_default_processors 注册默认处理器。\n\n'
      + 'DuplexController.context_engine 即本类型（Arc<Mutex<...>> 共享，调度器把它穿进执行管线）。',
    fresh: true,
    request: [],
    response: [],
    fields: [
      { name: 'config', type: 'ContextEngineConfig', typeLinks: { ContextEngineConfig: 'type-context-engine-config' }, desc: '引擎配置' },
      { name: 'contexts', type: 'HashMap<String, ModelContext>', typeLinks: { ModelContext: 'type-model-context' }, desc: '会话 → 模型上下文' },
      { name: 'processor_specs', type: 'Vec<ProcessorSpec>', typeLinks: { ProcessorSpec: 'type-processor-spec' }, desc: '新建上下文的处理器 spec' },
    ],
    methods: [
      { name: 'new(config)', params: 'ContextEngineConfig', returns: 'Self', desc: '构造并注册默认处理器' },
      { name: 'set_processor_specs(specs)', params: 'Vec<ProcessorSpec>', returns: '无', desc: '设置处理器 spec（作用于后续新建上下文）' },
    ],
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
    path: 'crates/openjiuwen-core/src/session/checkpointer/mod.rs:390',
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
    detail: '输入事件（DuplexController.stream 的入参）：\n'
      + '1. base：flatten 的 Event 基座（EventType::Input）；\n'
      + '2. input_data：DataFrame 列表（文本 / JSON 帧）。\n\n'
      + '便捷构造：from_text(text) / from_json(value)。',
    fresh: true,
    request: [],
    response: [],
    fields: [
      { name: 'base', type: 'Event', typeLinks: { Event: 'type-event' }, desc: '事件基座（flatten 序列化）' },
      { name: 'input_data', type: 'Vec<DataFrame>', typeLinks: { DataFrame: 'type-data-frame' }, desc: '输入数据帧' },
    ],
    methods: [
      { name: 'from_text(text)', params: '&str', returns: 'Self', desc: '文本输入构造' },
      { name: 'from_json(data)', params: 'serde_json::Value', returns: 'Self', desc: 'JSON 输入构造' },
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
{
    id: 'type-tool-call',
    module: '外部数据结构',
    name: 'ToolCall（工具调用）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/foundation/llm/tool_call.rs:5',
    summary: '模型产出的工具调用：id + type（"function"）+ name + arguments（JSON 字符串）。',
    detail: '模型产出的工具调用（BaseMessage 批里的工具调用元素）：\n'
      + '1. type_：JSON key 为 "type"（OpenAI 约定），缺省 "function"；\n'
      + '2. name / arguments 缺省空（缺失 key 不使整批反序列化失败）；\n'
      + '3. index：批次内序号。\n\n'
      + 'matcher 产出的 tool_calls 与 rail 的 ToolCallInputs 都基于本类型。',
    fresh: true,
    request: [],
    response: [],
    fields: [
      { name: 'id', type: 'Option<String>', desc: '调用 id' },
      { name: 'type_', type: 'String', desc: '类型（JSON key "type"，缺省 "function"）' },
      { name: 'name', type: 'String', desc: '工具名' },
      { name: 'arguments', type: 'String', desc: '参数 JSON 字符串' },
      { name: 'index', type: 'Option<u32>', desc: '批次内序号' },
    ],
  },

  {
    id: 'type-agent-callback-context',
    module: '外部数据结构',
    name: 'AgentCallbackContext（rail 回调上下文）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/single_agent/rail/mod.rs:294',
    summary: 'rail hook 回调上下文：agent / event / inputs / session / extra / 重试与 force-finish 请求。',
    detail: 'rail hook 回调上下文（AgentRail hook 的入参）：\n'
      + '1. inputs：当前事件的输入数据（Invoke / ModelCall / ToolCall 输入，serde Value 序列化）；\n'
      + '2. session / context：会话与模型上下文引用；\n'
      + '3. extra：跨 rail 通信 map；\n'
      + '4. retry_request / force_finish_request：待处理的重试与 force-finish 请求（request_retry / request_force_finish 写入，consume_* 消费）；\n'
      + '5. steering：可绑定的转向队列。',
    fresh: true,
    request: [],
    response: [],
    fields: [
      { name: 'agent', type: 'Option<&AgentRef>', typeLinks: { AgentRef: 'type-agent-ref' }, desc: 'agent 引用' },
      { name: 'event', type: 'Option<AgentCallbackEvent>', desc: '回调事件' },
      { name: 'inputs', type: 'serde_json::Value', desc: '当前事件输入数据' },
      { name: 'session', type: 'Option<&dyn SessionRef>', typeLinks: { SessionRef: 'type-session-ref' }, desc: '会话引用' },
      { name: 'context', type: 'Option<&dyn ModelContextRef>', typeLinks: { ModelContextRef: 'type-model-context-ref' }, desc: '模型上下文引用' },
      { name: 'extra', type: 'HashMap<String, serde_json::Value>', desc: '跨 rail 通信 map' },
      { name: 'retry_request / force_finish_request', type: 'Option<RetryRequest> / Option<ForceFinishRequest>', typeLinks: { RetryRequest: 'type-retry-request', ForceFinishRequest: 'type-force-finish-request' }, desc: '待处理的重试 / force-finish 请求' },
      { name: 'steering', type: 'Option<&dyn SteeringQueue>', typeLinks: { SteeringQueue: 'type-steering-queue' }, desc: '转向队列（bind_steering_queue 绑定）' },
    ],
  },

  {
    id: 'type-tool-message',
    module: '内部数据结构',
    name: 'ToolMessage（工具结果消息）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/foundation/llm/message.rs:232',
    summary: '工具执行结果消息：role（"tool"）+ content + tool_call_id + 可选 name / metadata。',
    detail: '工具执行结果消息（BaseMessage 的工具消息元素）：\n'
      + '1. role 缺省 "tool"；tool_call_id 关联对应 ToolCall；\n'
      + '2. content 为任意 JSON（文本 / 结构化结果）；\n'
      + '3. name / metadata 可选（缺省不序列化）。\n\n'
      + '构造：new(tool_call_id, content)（文本结果）；duplex 适配器构建工具消息也用它。',
    fresh: true,
    request: [],
    response: [],
    fields: [
      { name: 'role', type: 'String', desc: '角色（缺省 "tool"）' },
      { name: 'content', type: 'serde_json::Value', desc: '工具结果内容' },
      { name: 'tool_call_id', type: 'String', desc: '关联的 ToolCall id' },
      { name: 'name', type: 'Option<String>', desc: '工具名（可选）' },
      { name: 'metadata', type: 'Option<serde_json::Value>', desc: '附加元数据（可选）' },
    ],
    methods: [
      { name: 'new(tool_call_id, content)', params: '&str, &str', returns: 'Self', desc: '文本结果构造' },
    ],
  },

  {
    id: 'type-stream-mode',
    module: '内部数据结构',
    name: 'StreamMode（流模式）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/session/stream.rs:24',
    summary: '流模式枚举：Output / Trace / Custom（mode() 输出线缆值）。',
    detail: '流模式枚举：\n'
      + '1. Output：常规输出流；\n'
      + '2. Trace：trace 流；\n'
      + '3. Custom：自定义流。\n\n'
      + 'mode() 输出线缆值（output / trace / custom），desc() 输出人类可读描述。TaskScopedAgentSessionApi / DuplexController.stream 的 stream_modes 参数即 Vec<StreamMode>。',
    fresh: true,
    request: [],
    response: [],
    methods: [
      { name: 'mode()', params: '无', returns: "&'static str", desc: '线缆值：output / trace / custom' },
      { name: 'desc()', params: '无', returns: "&'static str", desc: '人类可读描述' },
    ],
  },

  {
    id: 'type-task-manager',
    module: '内部类',
    name: 'TaskManager（任务管理器）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/controller/modules/task_manager.rs:13',
    summary: '任务管理器：任务表 + 优先级索引 + 父子关系索引 + 提交回调。',
    detail: '任务管理器（AsyncTaskManager 的内包类型）：\n'
      + '1. tasks：任务表；priority_index：优先级 → 任务 id 索引；\n'
      + '2. parent_to_children / child_to_parent / root_tasks：任务父子关系与根任务集合；\n'
      + '3. on_task_submitted：任务提交回调。\n\n'
      + 'AsyncTaskManager 以 Mutex 包装暴露，任务登记与状态推进都经它。',
    fresh: true,
    request: [],
    response: [],
    fields: [
      { name: 'config', type: 'ControllerConfig', desc: '基础配置' },
      { name: 'tasks', type: 'HashMap<String, Task>', typeLinks: { Task: 'type-task' }, desc: '任务表' },
      { name: 'priority_index', type: 'HashMap<i32, Vec<String>>', desc: '优先级索引' },
      { name: 'parent_to_children / child_to_parent / root_tasks', type: 'HashMap / HashSet', desc: '父子关系与根任务' },
      { name: 'on_task_submitted', type: 'Option<Box<dyn Fn() + Send + Sync>>', desc: '任务提交回调' },
    ],
    methods: [
      { name: 'new(config)', params: 'ControllerConfig', returns: 'Self', desc: '构造空任务管理器' },
    ],
  },

  {
    id: 'type-api-param-mapper',
    module: '内部类',
    name: 'ApiParamMapper（API 参数映射器）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/foundation/tool/service_api/api_param.rs:65',
    summary: 'RestfulApi 的四路参数映射器：input_params / queries / headers / paths → 请求组装。',
    detail: 'RestfulApi 的四路参数映射器：\n'
      + '1. input_params：工具输入参数 schema（驱动参数取值）；\n'
      + '2. queries / headers：查询参数与请求头映射；\n'
      + '3. paths：URL 占位路径参数映射。\n\n'
      + 'RestfulApi::new 从 RestfulApiCard 构建，invoke 时按映射组装请求。',
    fresh: true,
    request: [],
    response: [],
    methods: [
      { name: 'new(input_params, queries, headers, paths)', params: 'Value, Value, Value, Value', returns: 'Self', desc: '按卡声明构建映射' },
    ],
  },

  {
    id: 'type-checkpointer-provider',
    module: '内部类',
    name: 'CheckpointerProvider（checkpointer provider）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/session/checkpointer/mod.rs:439',
    summary: 'checkpointer provider trait：按名称 + conf 构建 Checkpointer 的 SPI。',
    detail: 'checkpointer provider SPI（CheckpointerFactory 的注册表元素）：\n'
      + '提供类型名（"in_memory" / "persistence"）并按 conf 构建 Checkpointer。\n\n'
      + '内置两个 provider（InMemory / Persistence）由 Runner::start 注册（first-wins，宿主先注册的优先）。',
    fresh: true,
    request: [],
    response: [],
    methods: [
      { name: '类型名', params: '—', returns: '&str', desc: 'provider 注册键（in_memory / persistence）' },
      { name: 'create(conf)', params: '&HashMap<String, Value>', returns: 'SharedCheckpointer', desc: '按 conf 构建 checkpointer' },
    ],
  },

  {
    id: 'type-shared-checkpointer',
    module: '内部数据结构',
    name: 'SharedCheckpointer（checkpointer 共享句柄）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/session/checkpointer/mod.rs:308',
    summary: '类型别名：Arc<dyn Checkpointer>——checkpointer 的统一共享句柄。',
    detail: '类型别名：checkpointer 的统一共享句柄。\n\n'
      + 'CheckpointerFactory 的 create / get_checkpointer / get_default 与进程默认 checkpointer（get_default_checkpointer / set_default_checkpointer）都用本类型传递。',
    fresh: true,
    request: [],
    response: [],
    defs: [
      {
        name: 'SharedCheckpointer（类型别名）',
        path: 'session/checkpointer/mod.rs:308',
        desc: 'Arc 共享 + trait object。',
        code: 'pub type SharedCheckpointer = Arc<dyn Checkpointer>;',
      },
    ],
  },
{
    id: 'type-controller-config',
    module: '外部数据结构',
    name: 'ControllerConfig（控制器基础配置）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/controller/config.rs:14',
    summary: '控制器基础配置：并发任务数 / 调度间隔 / 任务超时 / 事件队列容量等。',
    detail: '控制器基础配置（DuplexControllerConfig 内嵌的 base）：\n'
      + '1. max_concurrent_tasks：最大并发任务数（0 = 不限制）；\n'
      + '2. schedule_interval：调度循环轮询间隔（秒）；\n'
      + '3. task_timeout：可选任务执行超时；default_task_priority：默认优先级；\n'
      + '4. enable_task_persistence：任务状态跨会话持久化；\n'
      + '5. event_queue_size / event_timeout：事件队列容量与处理超时。\n\n'
      + 'AsyncTaskManager / ParallelEventQueue 构造时都持有本配置（Arc 共享）。',
    fresh: true,
    request: [],
    response: [],
    fields: [
      { name: 'max_concurrent_tasks', type: 'u32', desc: '最大并发任务数（0 = 不限制）' },
      { name: 'schedule_interval', type: 'f64', desc: '调度循环轮询间隔（秒）' },
      { name: 'task_timeout', type: 'Option<f64>', desc: '任务执行超时（可选）' },
      { name: 'default_task_priority', type: 'i32', desc: '默认任务优先级' },
      { name: 'enable_task_persistence', type: 'bool', desc: '任务状态跨会话持久化' },
      { name: 'event_queue_size', type: 'u32', desc: '事件队列容量' },
      { name: 'event_timeout', type: '—', desc: '事件处理超时（秒）' },
    ],
  },

  {
    id: 'type-context-engine-config',
    module: '外部数据结构',
    name: 'ContextEngineConfig（上下文引擎配置）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/context_engine/context_engine_config.rs:12',
    summary: '上下文引擎配置：消息数上限 / 窗口轮次 / 重载与 KV 缓存释放开关。',
    detail: '上下文引擎配置（ContextEngine::new 的入参）：\n'
      + '1. max_context_message_num：上下文消息数上限（JSON null = 用默认上限）；\n'
      + '2. default_window_round_num / default_window_message_num：上下文窗口轮次与消息预算（null = 不切片）；\n'
      + '3. enable_reload / enable_kv_cache_release：重载与 KV 缓存释放开关。',
    fresh: true,
    request: [],
    response: [],
    fields: [
      { name: 'max_context_message_num', type: 'u32', desc: '上下文消息数上限' },
      { name: 'default_window_round_num', type: 'Option<u32>', desc: '上下文窗口轮次' },
      { name: 'default_window_message_num', type: 'Option<u32>', desc: '窗口消息预算（null = 不切片）' },
      { name: 'enable_reload', type: 'bool', desc: '重载开关' },
      { name: 'enable_kv_cache_release', type: 'bool', desc: 'KV 缓存释放开关' },
    ],
  },

  {
    id: 'type-processor-spec',
    module: '外部数据结构',
    name: 'ProcessorSpec（上下文处理器 spec）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/context_engine/schema.rs:29',
    summary: '上下文处理器声明：processor_type + config（附加到每个新建上下文）。',
    detail: '上下文处理器声明：\n'
      + '1. processor_type：处理器类型名（serde alias processorType 兼容跨边界）；\n'
      + '2. config：处理器配置（任意 JSON）。\n\n'
      + 'ContextEngine.set_processor_specs 注入，附加到每个新建的 ModelContext。',
    fresh: true,
    request: [],
    response: [],
    fields: [
      { name: 'processor_type', type: 'String', desc: '处理器类型名' },
      { name: 'config', type: 'Value', desc: '处理器配置' },
    ],
    methods: [
      { name: 'new(processor_type, config)', params: 'impl Into<String>, Value', returns: 'Self', desc: '构造声明' },
    ],
  },

  {
    id: 'type-rail-role',
    module: '外部数据结构',
    name: 'RailRole（rail 捆绑角色）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/duplexagent/base/duplex_controller_config.rs:24',
    summary: '内置 duplex rail 捆绑角色枚举：None / Host（SA）/ Worker（DA）。',
    detail: '内置 duplex rail 捆绑角色（DuplexControllerConfig.rail_role）：\n'
      + '1. None：不自动安装 host/worker 委派 rails（缺省）；\n'
      + '2. Host：SA / host 侧（forHost 捆绑）；\n'
      + '3. Worker：DA / worker 侧（会话 UA 开启时为 forWorkerUaAtomicity 捆绑）。\n\n'
      + 'DuplexReActAgent.configure 时按角色应用 DuplexDelegationRails。',
    fresh: true,
    request: [],
    response: [],
    methods: [
      { name: 'default()', params: '无', returns: 'Self', desc: 'None' },
    ],
  },

  {
    id: 'type-worker-bg-history-mode',
    module: '外部数据结构',
    name: 'WorkerBgHistoryMode（worker 后台历史模式）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/duplexagent/base/duplex_controller_config.rs:44',
    summary: 'worker 后台历史模式枚举：Isolated / FullSession / SincePlaceholder（SCREAMING_SNAKE 序列化）。',
    detail: 'worker 后台历史模式（DuplexControllerConfig.worker_bg_history_mode）：\n'
      + '1. Isolated：隔离（缺省）；\n'
      + '2. FullSession：完整会话历史；\n'
      + '3. SincePlaceholder：自占位符以来的历史。\n\n'
      + 'serde 序列化为 SCREAMING_SNAKE_CASE（ISOLATED / FULL_SESSION / SINCE_PLACEHOLDER）。',
    fresh: true,
    request: [],
    response: [],
  },

  {
    id: 'type-model-context',
    module: '内部类',
    name: 'ModelContext（模型上下文）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/context_engine/context.rs:43',
    summary: '模型上下文：会话 id + 消息缓冲 + 工具列表（ContextEngine 按会话维护）。',
    detail: '模型上下文（ContextEngine.contexts 的元素）：\n'
      + '1. message_buffer：会话历史（ContextMessageBuffer，add_message / add_messages 执行 max_context_message_num 前截断）；\n'
      + '2. tools：当前工具列表（Vec<ToolInfo>）；\n'
      + '3. context_id 缺省 "default_context_id"（多上下文维度在 JNI 桥注册表，rust 侧单会话单上下文）。',
    fresh: true,
    request: [],
    response: [],
    fields: [
      { name: 'session_id', type: 'String', desc: '会话 id' },
      { name: 'context_id', type: 'String', desc: '上下文标识（缺省 default_context_id）' },
      { name: 'message_buffer', type: 'ContextMessageBuffer', typeLinks: { ContextMessageBuffer: 'type-context-message-buffer' }, desc: '会话消息缓冲' },
      { name: 'tools', type: 'Vec<ToolInfo>', desc: '工具列表' },
    ],
  },

  {
    id: 'type-react-loop',
    module: '内部类',
    name: 'ReactLoop（ReAct 循环）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/duplexagent/react/react_loop.rs:92',
    summary: 'ReAct 循环：runtime 配置 + Model + UA 原子性状态（闸门与提交监听器）。',
    detail: 'ReAct 循环（duplex 的 react 执行体）：\n'
      + '1. runtime_config：ReactRuntimeConfig 运行配置；model：统一 LLM 入口；\n'
      + '2. session_ua_atomicity_enabled / session_ua_gate / ua_commit_listener：会话 UA 原子性三件套（barge 轮次检测与占位提交）。\n\n'
      + 'DuplexController.wire_ua_atomicity(react_loop) 接线 UA 原子性。',
    fresh: true,
    request: [],
    response: [],
    fields: [
      { name: 'runtime_config', type: 'ReactRuntimeConfig', typeLinks: { ReactRuntimeConfig: 'type-react-runtime-config' }, desc: '运行配置' },
      { name: 'model', type: 'Model', desc: '统一 LLM 入口', typeLinks: { Model: 'type-model' } },
      { name: 'session_ua_atomicity_enabled', type: 'AtomicBool', desc: 'UA 原子性开关' },
      { name: 'ua_commit_listener', type: 'Mutex<Arc<dyn UaCommitListener>>', desc: 'UA 提交监听器（缺省 NoOp）', typeLinks: { UaCommitListener: 'type-ua-commit-listener' } },
      { name: 'session_ua_gate', type: 'Mutex<Option<Arc<SessionUaGate>>>', desc: 'UA 闸门', typeLinks: { SessionUaGate: 'type-session-ua-gate' } },
    ],
  },
{
    id: 'type-tool-call-inputs',
    module: '外部数据结构',
    name: 'ToolCallInputs（rail 工具调用输入）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/single_agent/rail/mod.rs:112',
    summary: 'rail 工具调用事件输入（EventInputs 实现）：tool_call / tool_name / tool_args / tool_result / tool_msg。',
    detail: 'rail 工具调用事件输入（afterToolCall / beforeToolCall hook 的 inputs）：\n'
      + '1. tool_call：原始工具调用（可空）；tool_name / tool_args：工具名与参数；\n'
      + '2. tool_result / tool_msg：执行结果与工具消息（可空，before 阶段无）。\n\n'
      + '实现 EventInputs（InvokeInputs / ModelCallInputs / ToolCallInputs 三种事件输入之一）。',
    fresh: true,
    request: [],
    response: [],
    fields: [
      { name: 'tool_call', type: 'Option<serde_json::Value>', desc: '原始工具调用' },
      { name: 'tool_name', type: 'String', desc: '工具名' },
      { name: 'tool_args', type: 'serde_json::Value', desc: '工具参数' },
      { name: 'tool_result', type: 'Option<serde_json::Value>', desc: '执行结果（before 阶段无）' },
      { name: 'tool_msg', type: 'Option<serde_json::Value>', desc: '工具消息（before 阶段无）' },
    ],
  },

  {
    id: 'type-react-runtime-config',
    module: '外部数据结构',
    name: 'ReactRuntimeConfig（ReAct 运行配置）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/duplexagent/react/react_runtime_config.rs:30',
    summary: 'ReAct 运行配置：react 配置 + 各场景 system prompt + 查询格式化器 + 策略与处理器。',
    detail: 'ReAct 运行配置（bbp_demo 的 build_runtime 构造）：\n'
      + '1. react_config / system_prompt：基础 ReAct 配置与主 system prompt；\n'
      + '2. 三个场景 prompt：后台完成 / 远端委派进度 / MCP 异步任务进度（各配查询格式化器）；\n'
      + '3. background_completion_policy / foreground_tool_policy：后台完成策略与前台工具暴露策略；\n'
      + '4. context_processors / history_messages / session_history_loader / llm_streaming：处理器、历史与流式开关。',
    fresh: true,
    request: [],
    response: [],
    fields: [
      { name: 'react_config', type: 'ReActAgentConfig', typeLinks: { ReActAgentConfig: 'type-react-agent-config' }, desc: '基础 ReAct 配置' },
      { name: 'system_prompt', type: 'String', desc: '主 system prompt' },
      { name: 'background_completion_system_prompt / remote_delegation_progress_system_prompt', type: 'Option<String>', desc: '后台完成 / 远端委派进度场景 prompt' },
      { name: 'background_completion_query_formatter / in_flight_placeholder_formatter / remote_delegation_progress_query_formatter / mcp_async_task_progress_query_formatter', type: 'Arc<dyn ...QueryFormatter>', typeLinks: { BackgroundCompletionQueryFormatter: { id: 'type-query-formatters', def: 'BackgroundCompletionQueryFormatter' }, InFlightPlaceholderFormatter: { id: 'type-query-formatters', def: 'InFlightPlaceholderFormatter' }, RemoteDelegationProgressQueryFormatter: { id: 'type-query-formatters', def: 'RemoteDelegationProgressQueryFormatter' }, McpAsyncTaskProgressQueryFormatter: { id: 'type-query-formatters', def: 'McpAsyncTaskProgressQueryFormatter' } }, desc: '各场景查询格式化器' },
      { name: 'background_completion_policy / foreground_tool_policy', type: 'BackgroundCompletionPolicy / ToolExposurePolicy', typeLinks: { BackgroundCompletionPolicy: 'type-background-completion-policy', ToolExposurePolicy: 'type-tool-exposure-policy' }, desc: '后台完成与前台工具策略' },
      { name: 'context_processors', type: 'Vec<ProcessorSpec>', desc: '上下文处理器', typeLinks: { ProcessorSpec: 'type-processor-spec' } },
      { name: 'history_messages / agent_id / session_history_loader / llm_streaming', type: '—', desc: '历史消息 / agent id / 历史加载器 / 流式开关' },
    ],
  },

  {
    id: 'type-duplex-react-agent',
    module: '外部接口',
    name: 'DuplexReActAgent（duplex ReAct agent）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/duplexagent/duplex_react_agent.rs:72',
    summary: 'duplex ReAct agent：身份卡 + rail 回调管理 + 能力管理器 + 控制器快照（host 宿主）。',
    detail: 'duplex ReAct agent（bbp_demo 的 Media / System agent 类型）：\n'
      + '1. callback_manager：rail 注册表与回调触发（ReactLoop 经它分发 BEFORE_INVOKE / BEFORE_MODEL_CALL / AFTER_MODEL_CALL / 工具调用 / 异常事件）；\n'
      + '2. duplex_ability_manager：能力注册表（控制器持有同一 Arc——调度器执行管线与 sink 消费方共享一个实例）；\n'
      + '3. 最近应用的配置快照（get_config / merge_controller_config 支撑）；\n'
      + '4. 控制器弱回引（init 绑定 host）。\n\n'
      + '关键入口：new(card, runtime, context) / configure_with_config / register_rail_shared / stream。',
    fresh: true,
    detailLinks: { DuplexDelegationRails: 'type-duplex-delegation-rails',  },
    request: [],
    response: [],
    fields: [
      { name: 'card', type: 'AgentCard', desc: '身份卡', typeLinks: { AgentCard: 'type-agent-card' } },
      { name: 'callback_manager', type: 'AgentCallbackManager', typeLinks: { AgentCallbackManager: 'type-agent-callback-manager' }, desc: 'rail 注册表与回调触发' },
      { name: 'duplex_ability_manager', type: 'Arc<DuplexAbilityManager>', desc: '能力注册表（与控制器共享）', typeLinks: { DuplexAbilityManager: 'type-duplex-ability-manager' } },
      { name: 'config 快照', type: 'Arc<RwLock<...>>', desc: '最近应用的配置快照' },
    ],
  },

  {
    id: 'type-duplex-ability-manager',
    module: '内部类',
    name: 'DuplexAbilityManager（duplex 能力管理器）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/duplexagent/duplex_ability_manager.rs:88',
    summary: 'duplex 能力管理器：BaseAbilityManager + 并行执行开关 + MCP 适配器 + 迟注册工具卡。',
    detail: 'duplex 能力管理器：\n'
      + '1. base：基础注册表（add / add_tool / get_ability / list_all 注册面）；\n'
      + '2. parallel_tool_execution_enabled：并行执行开关（AtomicBool，agent Arc 共享后可切换）；\n'
      + '3. mcp_tool_adapter：MCP duplex 适配器（mcp sink / prompt 配置 / AsyncMcpTool 缓存与整个 MCP 工具分发分支）；\n'
      + '4. 迟注册工具卡（schema only，add_tool_shared）。',
    fresh: true,
    request: [],
    response: [],
    fields: [
      { name: 'base', type: 'BaseAbilityManager', typeLinks: { BaseAbilityManager: 'type-base-ability-manager' }, desc: '基础能力注册表' },
      { name: 'parallel_tool_execution_enabled', type: 'AtomicBool', desc: '并行执行开关' },
      { name: 'mcp_tool_adapter', type: 'DuplexMcpToolAdapter', typeLinks: { DuplexMcpToolAdapter: 'type-duplex-mcp-tool-adapter' }, desc: 'MCP duplex 适配器' },
    ],
  },

  {
    id: 'type-match-context',
    module: '内部数据结构',
    name: 'MatchContext（匹配上下文）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/duplexagent/matcher/match_context.rs:23',
    summary: 'TaskMatcher 的匹配上下文：session + 模型上下文 + 历史查询/消息 + extra + UA 开关。',
    detail: 'TaskMatcher.match_query 的 context 参数：\n'
      + '1. session / model_context：会话与模型上下文；\n'
      + '2. history_queries / history_messages：历史查询与消息；\n'
      + '3. extra：附加数据；session_ua_atomicity_enabled：UA 原子性开关。',
    fresh: true,
    request: [],
    response: [],
    fields: [
      { name: 'session', type: 'Option<Arc<AgentSessionApi>>', desc: '会话', typeLinks: { AgentSessionApi: 'type-agent-session-api' } },
      { name: 'model_context', type: 'Option<ModelContext>', desc: '模型上下文', typeLinks: { ModelContext: 'type-model-context' } },
      { name: 'history_queries / history_messages', type: 'Vec<String> / Vec<BaseMessage>', desc: '历史查询与消息' },
      { name: 'extra', type: 'HashMap<String, Value>', desc: '附加数据' },
      { name: 'session_ua_atomicity_enabled', type: 'bool', desc: 'UA 原子性开关' },
    ],
  },

  {
    id: 'type-match-result',
    module: '内部数据结构',
    name: 'MatchResult（匹配结果）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/duplexagent/matcher/match_result.rs:13',
    summary: 'TaskMatcher 的匹配结果：matched + matcher_id + 优先级 + task_type + params + 预设答案。',
    detail: 'TaskMatcher.match_query 的返回：\n'
      + '1. matched：是否命中；matcher_id / priority：来源 matcher；\n'
      + '2. task_type：任务类型（可空）；params：参数（None = 无参数，空 map 仍为 Some）；\n'
      + '3. preset_answer：预设答案；complete_time_ms：完成耗时。',
    fresh: true,
    request: [],
    response: [],
    fields: [
      { name: 'matched', type: 'bool', desc: '是否命中' },
      { name: 'matcher_id / priority', type: 'String / i32', desc: '来源 matcher 标识与优先级' },
      { name: 'task_type', type: 'Option<String>', desc: '任务类型' },
      { name: 'params', type: 'Option<HashMap<String, Value>>', desc: '参数（None = 无）' },
      { name: 'preset_answer', type: 'Option<Value>', desc: '预设答案' },
      { name: 'complete_time_ms', type: 'i64', desc: '完成耗时' },
    ],
  },

  {
    id: 'type-event-handler-input',
    module: '内部数据结构',
    name: 'EventHandlerInput（事件处理器输入）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/controller/modules/event_handler.rs:13',
    summary: 'EventHandler 五入口的统一入参：ControllerEvent + session_id。',
    detail: 'EventHandler 五个处理入口的统一入参：\n'
      + '1. event：控制器事件（ControllerEvent）；\n'
      + '2. session_id：会话 id。',
    fresh: true,
    request: [],
    response: [],
    fields: [
      { name: 'event', type: 'ControllerEvent', typeLinks: { ControllerEvent: 'type-controller-event' }, desc: '控制器事件' },
      { name: 'session_id', type: 'String', desc: '会话 id' },
    ],
  },

  {
    id: 'type-agent-ref',
    module: '内部类',
    name: 'AgentRef（agent 引用 trait）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/single_agent/rail/mod.rs:201',
    summary: 'agent 引用 trait：rail 上下文里统一访问 agent 的协议（受控下转）。',
    detail: 'agent 引用 trait（AgentCallbackContext.agent 的元素）：\n'
      + '提供 rail 上下文里统一访问 agent 的协议，含受控下转（as_agent_session_api / as_duplex_host_agent 等模式，无 Any 下转）。',
    fresh: true,
    request: [],
    response: [],
  },
{
    id: 'type-base-ability-manager',
    module: '外部接口',
    name: 'BaseAbilityManager（基础能力管理器）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/single_agent/ability.rs:144',
    summary: '基础能力注册表：工具卡 / 工具实例 / workflow / 子 agent 卡 / MCP server 配置。',
    detail: '基础能力注册表（DuplexAbilityManager.base 的内嵌基础）：\n'
      + '1. tools / tool_instances：工具卡与工具实例（execute 先查 agent 自身实例、回退 Runner::global()）；\n'
      + '2. workflows：workflow 描述（opaque Value，执行走 Runner::run_workflow）；\n'
      + '3. agents：子 agent 卡；mcp_servers：MCP server 配置（opaque）。\n\n'
      + '注册面（add / add_tool / get_ability / list_all）由 DuplexAbilityManager 复用。',
    fresh: true,
    request: [],
    response: [],
    fields: [
      { name: 'tools', type: 'HashMap<String, ToolCard>', desc: '工具卡', typeLinks: { ToolCard: 'type-tool-card' } },
      { name: 'tool_instances', type: 'HashMap<String, Arc<dyn Tool>>', desc: '工具实例', typeLinks: { Tool: 'type-tool-trait' } },
      { name: 'workflows', type: 'HashMap<String, serde_json::Value>', desc: 'workflow 描述（opaque）' },
      { name: 'agents', type: 'HashMap<String, AgentCard>', desc: '子 agent 卡', typeLinks: { AgentCard: 'type-agent-card' } },
      { name: 'mcp_servers', type: 'HashMap<String, serde_json::Value>', desc: 'MCP server 配置（opaque）' },
    ],
  },

  {
    id: 'type-tool-call-inputs-with-meta',
    module: '外部数据结构',
    name: 'ToolCallInputsWithMeta（带 _meta 的工具调用输入）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/single_agent/rail/tool_call_inputs_with_meta.rs:31',
    summary: '带 MCP _meta 的工具调用输入：flatten ToolCallInputs + tool_request_meta / tool_response_meta。',
    detail: '带 MCP _meta 的工具调用输入（EventInputs 实现）：\n'
      + '1. base：flatten 的 ToolCallInputs；\n'
      + '2. tool_request_meta：出站 MCP _meta；tool_response_meta：服务端响应的入站 _meta。\n\n'
      + 'DemoMcpSessionMetaRail 等需要读写 _meta 的 rail 使用本类型。',
    fresh: true,
    request: [],
    response: [],
    fields: [
      { name: 'base', type: 'ToolCallInputs', desc: '工具调用输入（flatten）', typeLinks: { ToolCallInputs: 'type-tool-call-inputs' } },
      { name: 'tool_request_meta', type: 'Option<Map<String, Value>>', desc: '出站 MCP _meta' },
      { name: 'tool_response_meta', type: 'Option<Map<String, Value>>', desc: '入站响应 _meta' },
    ],
  },

  {
    id: 'type-agent-callback-event',
    module: '内部数据结构',
    name: 'AgentCallbackEvent（rail 回调事件）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/single_agent/rail/mod.rs:58',
    summary: 'rail 回调事件枚举：invoke / model / tool 三族共 10 个事件点。',
    detail: 'rail 回调事件枚举（AgentCallbackContext.event）：\n'
      + '1. invoke 族：BeforeInvoke / AfterInvoke；\n'
      + '2. model 族：BeforeModelCall / AfterModelCall / OnModelException；\n'
      + '3. tool 族：BeforeToolCall / AfterToolCall / OnToolException；\n'
      + '4. 附加（无 AgentRail hook）：BeforeTaskIteration / AfterTaskIteration。',
    fresh: true,
    request: [],
    response: [],
  },

  {
    id: 'type-retry-request',
    module: '内部数据结构',
    name: 'RetryRequest（重试请求）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/single_agent/rail/mod.rs:128',
    summary: 'rail 重试指令：下次尝试前睡眠秒数（负值钳为 0）。',
    detail: 'rail 重试指令（on_*_exception rail 产出，AgentCallbackContext.retry_request 承载）：\n'
      + 'delay_seconds：下次尝试前睡眠秒数（new 把负值钳为 0）。\n\n'
      + '写入方 request_retry，消费方 consume_retry_request。',
    fresh: true,
    request: [],
    response: [],
    fields: [
      { name: 'delay_seconds', type: 'f64', desc: '下次尝试前睡眠秒数（≥0）' },
    ],
    methods: [
      { name: 'new(delay_seconds)', params: 'f64', returns: 'Self', desc: '构造（负值钳 0）' },
    ],
  },

  {
    id: 'type-force-finish-request',
    module: '内部数据结构',
    name: 'ForceFinishRequest（force-finish 请求）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/single_agent/rail/mod.rs:148',
    summary: 'rail 强制结束指令：终结结果 payload（JSON map）。',
    detail: 'rail 强制结束指令（AgentCallbackContext.force_finish_request 承载）：\n'
      + 'result：终结结果 payload（JSON map）。\n\n'
      + '写入方 request_force_finish，消费方 consume_force_finish（ReAct 循环据此终结）。',
    fresh: true,
    request: [],
    response: [],
    fields: [
      { name: 'result', type: 'serde_json::Value', desc: '终结结果 payload' },
    ],
    methods: [
      { name: 'new(result)', params: 'serde_json::Value', returns: 'Self', desc: '构造' },
    ],
  },

  {
    id: 'type-steering-queue',
    module: '内部类',
    name: 'SteeringQueue（转向队列）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/single_agent/rail/mod.rs:162',
    summary: 'rail 上下文运行时转向的队列契约 trait。',
    detail: 'rail 上下文运行时转向的队列契约 trait（AgentCallbackContext.steering 的元素）：\n'
      + 'bind_steering_queue 绑定 / 解绑，绑定后 rail 可向队列投递转向指令。',
    fresh: true,
    request: [],
    response: [],
  },

  {
    id: 'type-parallel-controller-stream',
    module: '内部数据结构',
    name: 'ParallelControllerStream（并行控制器流）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/duplexagent/duplex_controller.rs:1245',
    summary: 'DuplexController.stream 的返回流类型（并行/非并行统一出口）。',
    detail: 'DuplexController.stream 的返回流类型（并行 / 非并行分支的统一出口）：\n'
      + '并行路径产出多会话并行合并的事件流；非并行路径单流直出。调用方按 OutputSchema 消费。',
    fresh: true,
    request: [],
    response: [],
  },
{
    id: 'type-agent-session',
    module: '外部接口',
    name: 'AgentSession（agent 会话）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/session/agent_session.rs:123',
    summary: '底层 agent 会话：session id + 配置 + 状态 + 流写入器管理 + 回调 + 追踪 + checkpointer。',
    detail: '底层 agent 会话（AgentSessionApi.inner 的内嵌底层，jiuwen-va 直接使用）：\n'
      + '1. stream_writer_manager：流写入器管理（stream_modes 选择写入器集）；\n'
      + '2. callback_manager / tracer：回调与追踪；\n'
      + '3. checkpointer：共享 checkpointer（会话快照 save / recover / clear）；\n'
      + '4. state / current_operator_id：会话状态与当前操作符。',
    fresh: true,
    request: [],
    response: [],
    fields: [
      { name: 'session_id', type: 'String', desc: '会话 id' },
      { name: 'config', type: 'Arc<Config>', typeLinks: { Config: 'type-config' }, desc: '配置（共享）' },
      { name: 'state', type: 'Arc<SessionState>', typeLinks: { SessionState: 'type-session-state' }, desc: '会话状态' },
      { name: 'stream_writer_manager', type: 'Arc<StreamWriterManager>', typeLinks: { StreamWriterManager: 'type-stream-writer-manager' }, desc: '流写入器管理' },
      { name: 'callback_manager / tracer', type: 'Arc<CallbackManager> / Arc<Tracer>', typeLinks: { Tracer: 'type-tracer', CallbackManager: 'type-callback-manager' }, desc: '回调与追踪' },
      { name: 'checkpointer', type: 'SharedCheckpointer', desc: '共享 checkpointer', typeLinks: { SharedCheckpointer: 'type-shared-checkpointer' } },
      { name: 'card', type: 'AgentCard', desc: '身份卡', typeLinks: { AgentCard: 'type-agent-card' } },
    ],
  },

  {
    id: 'type-data-frame',
    module: '外部数据结构',
    name: 'DataFrame（数据帧）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/controller/schema/data_frame.rs:6',
    summary: '输入数据帧枚举：Text / File（bytes 或 uri）/ Json。',
    detail: '输入数据帧（InputEvent.input_data 的元素）：\n'
      + '1. Text：文本帧；\n'
      + '2. File：文件帧（name + mime_type + bytes 或 uri）；\n'
      + '3. Json：JSON 帧。',
    fresh: true,
    request: [],
    response: [],
    fields: [
      { name: 'Text', type: '{ text: String }', desc: '文本帧' },
      { name: 'File', type: '{ name, mime_type, bytes?, uri? }', desc: '文件帧' },
      { name: 'Json', type: '{ data: Value }', desc: 'JSON 帧' },
    ],
  },

  {
    id: 'type-invoke-inputs',
    module: '内部数据结构',
    name: 'InvokeInputs（invoke 事件输入）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/single_agent/rail/mod.rs:89',
    summary: 'invoke 事件输入（EventInputs 实现）：query / query_payload / conversation_id / result。',
    detail: 'invoke 事件输入（BeforeInvoke / AfterInvoke hook 的 inputs）：\n'
      + '1. query：查询文本；query_payload：原始查询 payload（JSON 透明）；\n'
      + '2. conversation_id：会话 id；result：invoke 结果（before 阶段无）。',
    fresh: true,
    request: [],
    response: [],
    fields: [
      { name: 'query', type: 'Option<String>', desc: '查询文本' },
      { name: 'query_payload', type: 'Option<serde_json::Value>', desc: '原始查询 payload' },
      { name: 'conversation_id', type: 'Option<String>', desc: '会话 id' },
      { name: 'result', type: 'Option<serde_json::Value>', desc: 'invoke 结果' },
    ],
  },

  {
    id: 'type-model-call-inputs',
    module: '外部数据结构',
    name: 'ModelCallInputs（model 调用输入）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/single_agent/rail/mod.rs:102',
    summary: 'model 调用事件输入：messages + tools + model_context + response。',
    detail: 'model 调用事件输入（BeforeModelCall / AfterModelCall hook 的 inputs，jiuwen-va rails 使用）：\n'
      + '1. messages：消息列表（JSON）；tools：工具列表（可选）；\n'
      + '2. model_context：模型上下文（可选）；response：模型响应（before 阶段无）。',
    fresh: true,
    request: [],
    response: [],
    fields: [
      { name: 'messages', type: 'Vec<serde_json::Value>', desc: '消息列表' },
      { name: 'tools', type: 'Option<Vec<serde_json::Value>>', desc: '工具列表' },
      { name: 'model_context', type: 'Option<serde_json::Value>', desc: '模型上下文' },
      { name: 'response', type: 'Option<serde_json::Value>', desc: '模型响应（after 阶段）' },
    ],
  },

  {
    id: 'type-checkpointer',
    module: '内部类',
    name: 'Checkpointer（checkpointer 协议）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/session/checkpointer/mod.rs:193',
    summary: 'checkpointer trait：会话快照 save / recover / clear + workflow 快照（缺省 no-op）。',
    detail: 'checkpointer 协议 trait（SharedCheckpointer 的 trait object）：\n'
      + '1. save / recover / clear：会话快照存 / 取 / 清（中断 / 执行前后调用）；\n'
      + '2. save_workflow：workflow 快照（缺省 no-op）；\n'
      + '3. 实现：InMemoryCheckpointer / PersistenceCheckpointer（Runner::start 注册的 provider 产出）。',
    fresh: true,
    request: [],
    response: [],
    methods: [
      { name: 'save(session_id, snapshot)', params: '&str, &SessionSnapshot', paramsLinks: { SessionSnapshot: 'type-session-snapshot' }, returns: 'Result<(), BaseError>', desc: '存会话快照' },
      { name: 'recover(session_id)', params: '&str', returns: 'Result<Option<SessionSnapshot>, BaseError>', returnsLinks: { SessionSnapshot: 'type-session-snapshot' }, desc: '取会话快照（无则 None）' },
      { name: 'clear(session_id)', params: '&str', returns: 'Result<(), BaseError>', desc: '清会话快照' },
      { name: 'save_workflow(...)', params: '—', returns: 'Result<(), BaseError>', desc: 'workflow 快照（缺省 no-op；载荷为 WorkflowSnapshot）' },
    ],
  },

  {
    id: 'type-duplex-controller-api',
    module: '内部类',
    name: 'DuplexControllerApi（duplex 控制器窄接口）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/duplexagent/base/duplex_controller_api.rs:34',
    summary: 'duplex 控制器的窄 trait 面（delegation / mcp 能力包依赖）：宿主反向引用 + 配置 + 三个合成进度 InputEvent 发布口（同步 fire-and-forget 入队）。',
    detail: '面向 delegation / mcp 能力包的窄控制器接口（不依赖根装配类型）。\n\n'
      + '1. host_agent()：宿主 agent 反向引用（DuplexReActAgent::init 绑定一次；embeddings / mock 为 None）——发布面靠它解析 ProgressQueryFormatterSource 定制 U* 文案；\n'
      + '2. config()：duplex 配置（值克隆——配置在 sync RwLock 后，晚 set_config 可见）；\n'
      + '3. 三个发布方法：publish_background_delegation_complete / publish_remote_delegation_progress / publish_mcp_async_task_progress——都是把合成 InputEvent 入队（fire-and-forget，handler 稍后在调度线程跑），故 trait 方法同步；query_formatter 为 None 时控制器回退各自 Default 格式化器。\n\n'
      + 'publish_mcp_async_task_progress 的实现与完整展开见 DuplexController 页详解（①-②）。',
    detailLinks: { DuplexReActAgent: 'type-duplex-react-agent', ProgressQueryFormatterSource: { id: 'type-duplex-controller-api', def: 'ProgressQueryFormatterSource' }, DuplexHostAgent: 'type-duplex-host-agent', DuplexControllerConfig: 'type-duplex-controller-config', DuplexController: 'type-duplex-controller', to_input_event_with_formatter: 'type-mcp-async-task-progress-payload', build_synthetic_user_query: 'type-mcp-async-task-progress-payload', SYNTHETIC_USER_QUERY_PREFIX: 'type-mcp-async-task-progress-payload', InFlightDelegationKeys: 'type-in-flight-delegation-keys' },
    request: [],
    response: [],
    methods: [
      { name: 'host_agent()', params: '无', returns: 'Option<Arc<dyn DuplexHostAgent>>', returnsLinks: { DuplexHostAgent: 'type-duplex-host-agent' }, desc: '宿主 agent 反向引用（默认 None，:40）' },
      { name: 'config()', params: '无', returns: 'DuplexControllerConfig', returnsLinks: { DuplexControllerConfig: 'type-duplex-controller-config' }, desc: 'duplex 配置（值克隆，:49）' },
      { name: 'publish_background_delegation_complete(session, payload, query_formatter)', params: '&Arc<TaskScopedAgentSessionApi>, &BackgroundDelegationCompletionPayload, Option<&dyn BackgroundCompletionQueryFormatter>', paramsLinks: { TaskScopedAgentSessionApi: 'type-task-scoped-agent-session-api', BackgroundDelegationCompletionPayload: { id: 'type-duplex-controller-api', def: 'BackgroundDelegationCompletionPayload' }, BackgroundCompletionQueryFormatter: { id: 'type-query-formatters', def: 'BackgroundCompletionQueryFormatter' } }, returns: '()', desc: '后台委派完成合成事件入队（:56）' },
      { name: 'publish_remote_delegation_progress(session, payload, query_formatter)', params: '&Arc<TaskScopedAgentSessionApi>, &RemoteDelegationProgressPayload, Option<&dyn RemoteDelegationProgressQueryFormatter>', paramsLinks: { TaskScopedAgentSessionApi: 'type-task-scoped-agent-session-api', RemoteDelegationProgressPayload: { id: 'type-duplex-controller-api', def: 'RemoteDelegationProgressPayload' }, RemoteDelegationProgressQueryFormatter: { id: 'type-query-formatters', def: 'RemoteDelegationProgressQueryFormatter' } }, returns: '()', desc: '远程委派增量进度合成事件入队（:67）' },
      { name: 'publish_mcp_async_task_progress(session, payload, query_formatter)', nameLinks: { 'publish_mcp_async_task_progress(session, payload, query_formatter)': { id: 'type-duplex-controller', ex: 'pmp-1' } }, params: '&Arc<TaskScopedAgentSessionApi>, &McpAsyncTaskProgressPayload, Option<&dyn McpAsyncTaskProgressQueryFormatter>', paramsLinks: { TaskScopedAgentSessionApi: 'type-task-scoped-agent-session-api', McpAsyncTaskProgressPayload: 'type-mcp-async-task-progress-payload', McpAsyncTaskProgressQueryFormatter: { id: 'type-query-formatters', def: 'McpAsyncTaskProgressQueryFormatter' } }, returns: '()', desc: 'MCP 异步任务进度合成事件入队（发布器末步调用，:78）——方法名可点跳 DuplexController 页详解', descLinks: { 发布器: 'type-mcp-progress-event-publisher' } },
    ],
    defsTitle: '相关定义',
    defs: [
      {
        name: 'BackgroundDelegationCompletionPayload',
        path: 'duplexagent/schema/background_delegation_completion_payload.rs:23',
        desc: '后台委派完成载荷（publish_background_delegation_complete 的入参）：完成事件经控制器折叠回宿主 ReAct 循环的合成 InputEvent 载荷。',
      },
      {
        name: 'RemoteDelegationProgressPayload',
        path: 'duplexagent/schema/remote_delegation_progress_payload.rs:22',
        desc: '远程委派增量进度载荷（publish_remote_delegation_progress 的入参）；其 STAGE_* 常量族（WORKING / INPUT_REQUIRED / COMPLETED / CANCELLED / FAILED）被 McpAsyncTaskProgressPayload 的阶段判定复用。',
        descLinks: { McpAsyncTaskProgressPayload: 'type-mcp-async-task-progress-payload' },
      },
      {
        name: 'ProgressQueryFormatterSource',
        path: 'duplexagent/schema/progress_query_formatter_source.rs:14',
        desc: 'U* 文案格式化器的窄 SPI（不依赖 react::ReactRuntimeConfig）：由 ReactRuntimeConfig 实现，发布面经它解析 remote / mcp 两种进度格式化器（无宿主时 resolver 回退 Default）。',
        code: 'pub trait ProgressQueryFormatterSource {\n    fn remote_delegation_progress_query_formatter(&self) -> &dyn RemoteDelegationProgressQueryFormatter;\n    fn mcp_async_task_progress_query_formatter(&self) -> &dyn McpAsyncTaskProgressQueryFormatter;\n}',
      },
    ],
  },

  {
    id: 'type-duplex-mcp-tool-adapter',
    module: '内部类',
    name: 'DuplexMcpToolAdapter（MCP duplex 适配器）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/duplexagent/ability/duplex_mcp_tool_adapter.rs:48',
    summary: 'MCP duplex 适配器：AsyncMcpTool 缓存 + 结果 sink + 提示词配置（MCP 工具分发分支）。',
    detail: 'MCP duplex 适配器（DuplexAbilityManager.mcp_tool_adapter）：\n'
      + '1. duplex_mcp_tool_cache：AsyncMcpTool 包装缓存（按工具卡 id）；\n'
      + '2. mcp_async_task_result_sink / mcp_async_task_prompt_config：异步任务结果 sink 与提示词配置；\n'
      + '3. 整个 MCP 工具分发分支：invoke_registered_tool / resolve_duplex_mcp_tool / resolve_task_client_capabilities 等。\n\n'
      + 'task 视图来源：resolve_duplex_mcp_tool / resolve_task_client_capabilities 优先取 McpTool 注册点携带的 task 视图（sse / streamable_http 门面自身的 McpTaskClientCapabilities impl，带 lock / 超时 / 重连 + 读重放）；携带视图为 None 时（stdio / openapi / playwright / 自定义 provider）才 McpTaskClient::new(client) 现包 fallback。',
    fresh: true,
    request: [],
    response: [],
    fields: [
      { name: 'duplex_mcp_tool_cache', type: 'Mutex<HashMap<String, Arc<AsyncMcpTool>>>', desc: 'AsyncMcpTool 包装缓存', typeLinks: { AsyncMcpTool: 'type-async-mcp-tool' } },
      { name: 'mcp_async_task_result_sink', type: 'Mutex<Option<Arc<dyn McpAsyncTaskResultSink>>>', desc: '异步任务结果 sink', typeLinks: { McpAsyncTaskResultSink: 'type-mcp-async-task-result-sink' } },
      { name: 'mcp_async_task_prompt_config', type: 'Mutex<McpAsyncTaskPromptConfig>', desc: '提示词配置', typeLinks: { McpAsyncTaskPromptConfig: 'type-mcp-async-task-prompt-config' } },
    ],
  },

  {
    id: 'type-agent-callback-manager',
    module: '内部类',
    name: 'AgentCallbackManager（rail 回调管理器）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/single_agent/agent_callback_manager.rs:91',
    summary: 'rail 回调管理器：rails 注册表 + 独立回调（按注册顺序触发）。',
    detail: 'rail 回调管理器（DuplexReActAgent.callback_manager）：\n'
      + '1. rails：注册的 rail（注册顺序，每个事件 fire_rail_event 触发；未覆写的 hook 为 no-op）；\n'
      + '2. callbacks：独立回调；\n'
      + '3. 宿主包进全局 Arc 之后注册的 rail 单独维护。',
    fresh: true,
    request: [],
    response: [],
    fields: [
      { name: 'agent_id', type: 'String', desc: '所属 agent id（诊断用）' },
      { name: 'rails', type: 'Vec<Box<dyn AgentRail>>', typeLinks: { AgentRail: 'type-agent-rail' }, desc: '注册的 rail（注册顺序）' },
      { name: 'callbacks', type: 'Vec<RegisteredCallback>', desc: '独立回调' },
    ],
  },

  {
    id: 'type-duplex-host-agent',
    module: '内部类',
    name: 'DuplexHostAgent（duplex 宿主 agent 协议）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/duplexagent/base/duplex_host_agent.rs:23',
    summary: 'duplex 宿主 agent trait：取控制器（借用视图 + 持有 Arc 两种形态）。',
    detail: 'duplex 宿主 agent 协议（DuplexController.host_agent 的 Weak 回引目标）：\n'
      + '1. get_duplex_controller：借用视图（后台完成发布用）；\n'
      + '2. 持有 Arc<DuplexController> 的具体形态（mcp.task 直连链路需要 owned 控制器——AsyncTaskKwargs.controller / McpAsyncTaskContext.controller 持有 Arc，后台任务须超出借用生命周期）。',
    fresh: true,
    request: [],
    response: [],
  },
{
    id: 'type-stream-writer',
    module: '内部类',
    name: 'StreamWriter（流写入器）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/session/stream_emitter.rs:293',
    summary: '流写入器：按流模式绑定 emitter + 可选 validator 强转帧（Clone）。',
    detail: '流写入器（TaskScopedAgentSessionApi.task_writers 的元素）：\n'
      + '1. mode：流模式（StreamMode）；emitter：共享的流发射器；\n'
      + '2. validator：可选校验器（Map → OutputSchema 强转）；\n'
      + '3. Clone（emitter / validator Arc 共享）——task 级流路由按 task_id 绑定本类型。',
    fresh: true,
    request: [],
    response: [],
    fields: [
      { name: 'mode', type: 'StreamMode', desc: '流模式', typeLinks: { StreamMode: 'type-stream-mode' } },
      { name: 'emitter', type: 'Arc<StreamEmitter>', desc: '共享流发射器' },
      { name: 'validator', type: 'Option<Arc<dyn Fn(...)>>', desc: '可选帧强转校验器' },
    ],
  },

  {
    id: 'type-stream-writer-manager',
    module: '内部类',
    name: 'StreamWriterManager（流写入器管理）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/session/stream_emitter.rs:453',
    summary: '流写入器管理：emitter + 默认模式集 + 按模式的写入器表 + 接收端。',
    detail: '流写入器管理（AgentSession.stream_writer_manager）：\n'
      + '1. writers：模式 → StreamWriter 表；default_modes：缺省模式集（None 用 Output / Trace / Custom）；\n'
      + '2. receiver：暂存的 OutputSchema 接收端（供后续取流）。',
    fresh: true,
    request: [],
    response: [],
    fields: [
      { name: 'stream_emitter', type: 'Arc<StreamEmitter>', desc: '共享发射器' },
      { name: 'default_modes', type: 'Vec<StreamMode>', desc: '缺省模式集', typeLinks: { StreamMode: 'type-stream-mode' } },
      { name: 'writers', type: 'Mutex<HashMap<StreamMode, StreamWriter>>', desc: '模式 → 写入器', typeLinks: { StreamWriter: 'type-stream-writer' } },
      { name: 'receiver', type: 'Mutex<Option<mpsc::Receiver<OutputSchema>>>', desc: '暂存接收端' },
    ],
  },

  {
    id: 'type-task-execute-pipeline',
    module: '内部类',
    name: 'TaskExecutePipeline（任务执行管线）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/duplexagent/scheduler/task_execute_pipeline.rs:50',
    summary: '任务执行管线：配置 + 任务管理 + 执行器注册表 + 能力管理器 + 上下文引擎 + 生命周期发布。',
    detail: '任务执行管线（DuplexTaskScheduler.execute_pipeline）：\n'
      + '1. executor_registry：任务执行器注册表；\n'
      + '2. ability_manager：与控制器侧 agent 共享的能力管理器（异步任务结果 sink 所在）；\n'
      + '3. context_engine：与 react 循环共享（后台 checkpoint 轮持久化消息快照——消息在引擎而非会话上）；\n'
      + '4. lifecycle_publisher：生命周期发布。',
    fresh: true,
    request: [],
    response: [],
    fields: [
      { name: 'config', type: 'Arc<RwLock<DuplexControllerConfig>>', desc: '配置', typeLinks: { DuplexControllerConfig: 'type-duplex-controller-config' } },
      { name: 'task_manager', type: 'Arc<AsyncTaskManager>', desc: '任务管理器', typeLinks: { AsyncTaskManager: 'type-async-task-manager' } },
      { name: 'executor_registry', type: 'Arc<DuplexTaskExecutorRegistry>', desc: '执行器注册表' },
      { name: 'ability_manager', type: 'Arc<DuplexAbilityManager>', desc: '能力管理器（共享）', typeLinks: { DuplexAbilityManager: 'type-duplex-ability-manager' } },
      { name: 'context_engine', type: 'Arc<Mutex<ContextEngine>>', desc: '上下文引擎（共享）', typeLinks: { ContextEngine: 'type-context-engine' } },
      { name: 'lifecycle_publisher', type: 'Arc<TaskLifecyclePublisher>', desc: '生命周期发布', typeLinks: { TaskLifecyclePublisher: 'type-task-lifecycle-publisher' } },
    ],
  },

  {
    id: 'type-task-lifecycle-publisher',
    module: '内部类',
    name: 'TaskLifecyclePublisher（任务生命周期发布）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/duplexagent/scheduler/task_lifecycle_publisher.rs:29',
    summary: '任务生命周期发布：配置 + 任务管理 + 事件队列 + 身份卡 + 会话注册表。',
    detail: '任务生命周期发布（DuplexTaskScheduler.lifecycle_publisher）：\n'
      + '任务生命周期事件（提交 / 完成 / 失败等）经 event_queue 发布；session_registry 与会话注册表协作。',
    fresh: true,
    request: [],
    response: [],
    fields: [
      { name: 'config', type: 'Arc<RwLock<DuplexControllerConfig>>', desc: '配置', typeLinks: { DuplexControllerConfig: 'type-duplex-controller-config' } },
      { name: 'task_manager', type: 'Arc<AsyncTaskManager>', desc: '任务管理器', typeLinks: { AsyncTaskManager: 'type-async-task-manager' } },
      { name: 'event_queue', type: 'Arc<ParallelEventQueue>', desc: '事件队列', typeLinks: { ParallelEventQueue: 'type-parallel-event-queue' } },
      { name: 'card', type: 'AgentCard', desc: '身份卡', typeLinks: { AgentCard: 'type-agent-card' } },
      { name: 'session_registry', type: 'Arc<SchedulerSessionRegistry>', desc: '会话注册表' },
    ],
  },

  {
    id: 'type-routing-event-handler',
    module: '内部类',
    name: 'RoutingEventHandler（路由事件处理器）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/duplexagent/scheduler/routing_event_handler.rs:80',
    summary: '路由事件处理器（EventHandler 实现）：react 循环 + 宿主 Weak 回引 + 可替换配置。',
    detail: '路由事件处理器（EventHandler 实现，set_event_handler 挂载的类型）：\n'
      + '1. react_loop：ReAct 循环（事件驱动的执行体）；\n'
      + '2. owner_agent：宿主 Weak 回引（每次分发 upgrade_owner 升级，打破环）；\n'
      + '3. 共享可替换配置（外层 tokio RwLock 让 set_event_handler 换入控制器自己的 config Arc，迟到 set_config 可见）。',
    fresh: true,
    request: [],
    response: [],
    fields: [
      { name: 'react_loop', type: 'Arc<ReactLoop>', desc: 'ReAct 循环', typeLinks: { ReactLoop: 'type-react-loop' } },
      { name: 'owner_agent', type: 'Weak<dyn DuplexHostAgent>', desc: '宿主 Weak 回引', typeLinks: { DuplexHostAgent: 'type-duplex-host-agent' } },
      { name: 'config', type: '共享可替换配置', desc: 'set_config 可见性' },
    ],
  },

  {
    id: 'type-message-queue-in-memory',
    module: '内部数据结构',
    name: 'MessageQueueInMemory（内存消息队列）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/runner/mq/queue.rs:102',
    summary: '内存消息队列（MessageQueueBase 实现）：rust core 的 pub-sub 实现。',
    detail: '内存消息队列（MessageQueueBase 实现）：\n'
      + 'rust core 暴露的内存 pub-sub 实现（LocalMessageQueue 是 no-op 桩；分布式变体由宿主按 RunnerConfig.distributed_config 接线）。',
    fresh: true,
    request: [],
    response: [],
  },

  {
    id: 'type-no-op-ua-commit-listener',
    module: '内部类',
    name: 'NoOpUaCommitListener（空 UA 提交监听器）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/duplexagent/ua/no_op_ua_commit_listener.rs:7',
    summary: 'UaCommitListener 的空实现（单元结构体，缺省值）。',
    detail: 'UaCommitListener 的空实现（单元结构体）：on_ua_pair_committed 不做事。\n\n'
      + 'ReactLoop / DuplexController 的缺省监听器。',
    fresh: true,
    request: [],
    response: [],
  },
{
    id: 'type-react-agent-config',
    module: '外部数据结构',
    name: 'ReActAgentConfig（ReAct agent 配置）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/single_agent/react_agent_config.rs:15',
    summary: 'ReAct agent 配置：模型（name / provider / api）+ prompt 模板 + 迭代上限 + client 配置。',
    detail: 'ReAct agent 配置（ReactRuntimeConfig.react_config，jiuwen-va 直接构造）：\n'
      + '1. 模型组：model_name / model_provider / api_key / api_base / custom_headers；\n'
      + '2. prompt 组：prompt_template_name / prompt_template / prompt_mode（缺省 "full"，rebuild_prompt_builder_from_config 组装 system prompt）；\n'
      + '3. max_iterations：迭代上限；model_client_config / model_config_obj：client 与请求配置。',
    fresh: true,
    request: [],
    response: [],
    fields: [
      { name: 'model_name / model_provider / api_key / api_base', type: 'String', desc: '模型四件套' },
      { name: 'prompt_template_name / prompt_template / prompt_mode', type: 'String / Vec<Value> / String', desc: 'prompt 模板（mode 缺省 full）' },
      { name: 'max_iterations', type: 'u32', desc: '迭代上限' },
      { name: 'model_client_config', type: 'Option<ModelClientConfig>', typeLinks: { ModelClientConfig: 'type-model-client-config' }, desc: 'client 配置' },
      { name: 'model_config_obj', type: 'Option<ModelRequestConfig>', typeLinks: { ModelRequestConfig: 'type-model-request-config' }, desc: '请求配置' },
    ],
  },

  {
    id: 'type-base-message',
    module: '外部数据结构',
    name: 'BaseMessage（基础消息）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/foundation/llm/message.rs:12',
    summary: 'LLM 会话基础消息：role + content + 工具调用与推理内容（jiuwen-va rails 使用）。',
    detail: 'LLM 会话基础消息（Model 的 messages 参数元素）：\n'
      + '1. role / content：角色与内容（任意 JSON）；\n'
      + '2. tool_call_id / tool_calls：工具消息关联与模型产出的工具调用；\n'
      + '3. reasoning_content：推理内容（可选）；metadata：附加元数据。\n\n'
      + 'content_str()：内容统一取字符串（String 直接取，其他 to_string）。',
    fresh: true,
    request: [],
    response: [],
    fields: [
      { name: 'role', type: 'String', desc: '角色' },
      { name: 'content', type: 'serde_json::Value', desc: '内容（任意 JSON）' },
      { name: 'name', type: 'Option<String>', desc: '名称' },
      { name: 'tool_call_id', type: 'Option<String>', desc: '工具消息关联 id' },
      { name: 'tool_calls', type: 'Option<Vec<ToolCall>>', desc: '工具调用列表', typeLinks: { ToolCall: 'type-tool-call' } },
      { name: 'reasoning_content / metadata', type: 'Option<String> / Option<Value>', desc: '推理内容 / 元数据' },
    ],
    methods: [
      { name: 'content_str()', params: '无', returns: 'String', desc: '内容统一取字符串' },
    ],
  },

  {
    id: 'type-assistant-message',
    module: '外部数据结构',
    name: 'AssistantMessage（助手消息）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/foundation/llm/message.rs:40',
    summary: 'LLM 响应消息：role（"assistant"）+ content + tool_calls + usage + finish_reason。',
    detail: 'LLM 响应消息（Model.invoke 的返回类型）：\n'
      + '1. tool_calls：模型产出的工具调用；\n'
      + '2. usage_metadata / finish_reason：用量与结束原因；\n'
      + '3. reasoning_content / prompt_token_ids / completion_token_ids / logprobs：推理与 token 级信息。',
    fresh: true,
    request: [],
    response: [],
    fields: [
      { name: 'role', type: 'String', desc: '角色（缺省 "assistant"）' },
      { name: 'content', type: 'serde_json::Value', desc: '内容' },
      { name: 'tool_calls', type: 'Option<Vec<ToolCall>>', desc: '工具调用', typeLinks: { ToolCall: 'type-tool-call' } },
      { name: 'usage_metadata / finish_reason', type: 'Option<UsageMetadata> / Option<String>', desc: '用量 / 结束原因' },
      { name: 'reasoning_content', type: 'Option<String>', desc: '推理内容' },
      { name: 'prompt_token_ids / completion_token_ids / logprobs', type: 'Option<...>', desc: 'token 级信息' },
    ],
  },

  {
    id: 'type-context-message-buffer',
    module: '内部类',
    name: 'ContextMessageBuffer（上下文消息缓冲）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/context_engine/context_message_buffer.rs:31',
    summary: '上下文消息缓冲：max 上限 + 消息列表 + 历史尺寸（ModelContext.message_buffer）。',
    detail: '上下文消息缓冲（ModelContext.message_buffer）：\n'
      + '1. new：无上限空缓冲（plain Vec 语义）；\n'
      + '2. add_message / add_messages：执行 max_context_message_num 前截断；\n'
      + '3. from_history：历史跟踪（opt-in）。',
    fresh: true,
    request: [],
    response: [],
    fields: [
      { name: 'max_buffer_size', type: 'Option<usize>', desc: '缓冲上限' },
      { name: 'context_messages', type: 'Vec<BaseMessage>', desc: '消息列表', typeLinks: { BaseMessage: 'type-base-message' } },
      { name: 'history_messages_size', type: 'usize', desc: '历史尺寸' },
    ],
  },

  {
    id: 'type-duplex-task-executor-registry',
    module: '内部类',
    name: 'DuplexTaskExecutorRegistry（任务执行器注册表）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/duplexagent/scheduler/duplex_task_executor.rs:73',
    summary: '任务执行器注册表：task_type → DuplexTaskExecutor。',
    detail: '任务执行器注册表（DuplexTaskScheduler.executor_registry）：\n'
      + '按 task_type 注册 / 查找任务执行器（register_executor 写入，执行管线按任务类型解析执行器）。',
    fresh: true,
    request: [],
    response: [],
    fields: [
      { name: 'executors', type: 'RwLock<HashMap<String, Arc<dyn DuplexTaskExecutor>>>', desc: 'task_type → 执行器' },
    ],
  },

  {
    id: 'type-scheduler-session-registry',
    module: '内部类',
    name: 'SchedulerSessionRegistry（调度会话注册表）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/duplexagent/scheduler/scheduler_session_registry.rs:20',
    summary: '调度会话注册表：会话 id → 主会话 + 任务 id → task 级会话。',
    detail: '调度会话注册表（DuplexTaskScheduler.session_registry）：\n'
      + '1. sessions：会话 id → 主会话；\n'
      + '2. task_sessions：任务 id → task 级会话。',
    fresh: true,
    request: [],
    response: [],
    fields: [
      { name: 'sessions', type: 'RwLock<HashMap<String, Arc<TaskScopedAgentSessionApi>>>', desc: '主会话表', typeLinks: { TaskScopedAgentSessionApi: 'type-task-scoped-agent-session-api' } },
      { name: 'task_sessions', type: 'RwLock<HashMap<String, Arc<TaskScopedAgentSessionApi>>>', desc: 'task 级会话表' },
    ],
  },

  {
    id: 'type-background-completion-pin-policy',
    module: '内部类',
    name: 'BackgroundCompletionPinPolicy（后台完成 pin 策略）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/duplexagent/scheduler/background_completion_pin_policy.rs:28',
    summary: '后台完成 pin 策略：运行任务快照 + 延迟释放 + 释放回调。',
    detail: '后台完成 pin 策略（DuplexTaskScheduler.pin_policy）：\n'
      + '1. running_tasks：运行中 taskId → 条目快照；\n'
      + '2. deferred_background_pin_releases：延迟释放表；\n'
      + '3. background_completion_pin_releaser：释放回调（按会话执行）。',
    fresh: true,
    request: [],
    response: [],
    fields: [
      { name: 'task_manager', type: 'Arc<AsyncTaskManager>', desc: '任务管理器', typeLinks: { AsyncTaskManager: 'type-async-task-manager' } },
      { name: 'running_tasks', type: 'RunningTasksMap', typeLinks: { RunningTasksMap: 'type-running-tasks-map' }, desc: '运行中任务快照' },
      { name: 'deferred_background_pin_releases', type: 'RwLock<HashMap<String, u32>>', desc: '延迟释放表' },
      { name: 'background_completion_pin_releaser', type: 'RwLock<Option<Arc<dyn Fn(&TaskScopedAgentSessionApi) + Send + Sync>>>', desc: '释放回调' },
    ],
  },
{
    id: 'type-agent-rail',
    module: '外部接口',
    name: 'AgentRail（agent rail trait）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/single_agent/rail/mod.rs:459',
    summary: 'agent rail 协议：优先级 + 自带工具 + 生命周期 + 十类 hook（jiuwen-va rails 实现它）。',
    detail: 'agent rail 协议（jiuwen-va 的 bbp_demo_rails 全部实现本 trait）：\n'
      + '1. priority：执行优先级（高者先跑，缺省 50）；tools：注册时自动挂到 agent 的工具；\n'
      + '2. init / uninit：注册 / 注销生命周期；\n'
      + '3. hook 十入口：before/after_invoke、before/after_model_call、on_model_exception、before/after_tool_call、on_tool_exception（+ 任务迭代事件无 hook）。\n\n'
      + '注册：agent.register_rail_shared(Box::new(rail))（duplex）或 register_rail。hook 经 AgentCallbackContext 读写 inputs / extra，或请求 force-finish。',
    fresh: true,
    request: [],
    response: [],
    methods: [
      { name: 'priority()', params: '无', returns: 'i32', desc: '执行优先级（缺省 50）' },
      { name: 'tools()', params: '无', returns: 'Vec<ToolCard>', desc: '注册时自动挂载的工具', returnsLinks: { ToolCard: 'type-tool-card' } },
      { name: 'init(agent) / uninit(agent)', params: '&dyn AgentRef', returns: '无', desc: '注册 / 注销生命周期' },
      { name: 'before_invoke / after_invoke / before_model_call / after_model_call / on_model_exception / before_tool_call / after_tool_call / on_tool_exception(ctx)', params: '&AgentCallbackContext', returns: '无', desc: '八类 hook（async，缺省空实现）', paramsLinks: { AgentCallbackContext: 'type-agent-callback-context' } },
    ],
  },

  {
    id: 'type-event-inputs',
    module: '内部类',
    name: 'EventInputs（事件输入协议）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/single_agent/rail/mod.rs:85',
    summary: '事件输入标记 trait（Serialize）：InvokeInputs / ModelCallInputs / ToolCallInputs 三种实现。',
    detail: '事件输入标记 trait（Serialize）：\n'
      + '实现者：InvokeInputs / ModelCallInputs / ToolCallInputs（WithMeta 变体）。\n\n'
      + 'AgentCallbackContext.inputs 以 serde Value 序列化承载（跨边界保留 EventInputs 多态）。',
    fresh: true,
    request: [],
    response: [],
  },

  {
    id: 'type-tool-exposure-policy',
    module: '外部数据结构',
    name: 'ToolExposurePolicy（工具暴露策略）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/duplexagent/react/tool_exposure_policy.rs:25',
    summary: '前台工具暴露策略（ReactRuntimeConfig.foreground_tool_policy）。',
    detail: '前台工具暴露策略（ReactRuntimeConfig.foreground_tool_policy）：控制哪些工具在哪个阶段暴露给模型（前台 / 后台完成 / 委派进度等阶段维度）。',
    fresh: true,
    request: [],
    response: [],
  },

  {
    id: 'type-background-completion-policy',
    module: '内部数据结构',
    name: 'BackgroundCompletionPolicy（后台完成策略）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/duplexagent/react/background_completion_policy.rs:51',
    summary: '后台完成策略（ReactRuntimeConfig.background_completion_policy；Builder 构造）。',
    detail: '后台完成策略（ReactRuntimeConfig.background_completion_policy）：\n'
      + '后台任务完成时的行为策略（何时触发后台完成轮、占位符处理等），由 BackgroundCompletionPolicyBuilder 构造。',
    fresh: true,
    request: [],
    response: [],
  },

  {
    id: 'type-stream-emitter',
    module: '内部类',
    name: 'StreamEmitter（流发射器）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/session/stream_emitter.rs:179',
    summary: '流发射器：OutputSchema 的发送端（StreamWriter / StreamWriterManager 共享）。',
    detail: '流发射器（StreamWriter / StreamWriterManager 共享的发送端）：\n'
      + '把 OutputSchema 帧发往流的统一出口；写入器持有 Arc 共享。',
    fresh: true,
    request: [],
    response: [],
  },

  {
    id: 'type-session-snapshot',
    module: '外部数据结构',
    name: 'SessionSnapshot（会话快照）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/session/checkpointer/mod.rs:118',
    summary: '会话快照：schema 版本 + 顺序消息列表（Checkpointer.save / recover 的载荷）。',
    detail: '会话快照（Checkpointer.save / recover 的载荷，jiuwen-va 使用）：\n'
      + '1. version：schema 版本（字段变更时递增，recover 拒绝不匹配版本；当前 VERSION=1）；\n'
      + '2. messages：顺序会话消息（user / assistant / tool）。\n\n'
      + 'from_messages：从消息构建快照。',
    fresh: true,
    request: [],
    response: [],
    fields: [
      { name: 'version', type: 'u32', desc: 'schema 版本（当前 1）' },
      { name: 'messages', type: 'Vec<BaseMessage>', desc: '顺序会话消息', typeLinks: { BaseMessage: 'type-base-message' } },
    ],
    methods: [
      { name: 'from_messages(messages)', params: '&[BaseMessage]', returns: 'Self', desc: '从消息构建快照' },
    ],
  },

  {
    id: 'type-assistant-message-chunk',
    module: '内部数据结构',
    name: 'AssistantMessageChunk（助手消息流块）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/foundation/llm/chunk.rs:8',
    summary: '助手消息流式增量块（Model.stream 的元素）。',
    detail: '助手消息流式增量块（Model.stream 的流元素）：\n'
      + '流式输出按 chunk 增量产出，调用方汇总为 AssistantMessage。',
    fresh: true,
    request: [],
    response: [],
  },
{
    id: 'type-event',
    module: '外部数据结构',
    name: 'Event（事件基座）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/controller/schema/event.rs:16',
    summary: '控制器事件基座：event_type + event_id + metadata（InputEvent 等 flatten 内嵌）。',
    detail: '控制器事件基座（jiuwen-va 22 文件引用）：\n'
      + '1. event_type：事件类型；event_id：事件 id（Uuid 生成）；\n'
      + '2. metadata：附加元数据（可选）。\n\n'
      + 'InputEvent 等具体事件 flatten 内嵌本基座。',
    fresh: true,
    request: [],
    response: [],
    fields: [
      { name: 'event_type', type: 'EventType', desc: '事件类型' },
      { name: 'event_id', type: 'String', desc: '事件 id（Uuid）' },
      { name: 'metadata', type: 'Option<serde_json::Value>', desc: '附加元数据' },
    ],
    methods: [
      { name: 'new(event_type)', params: 'EventType', returns: 'Self', desc: '构造（event_id 自动生成）' },
    ],
  },

  {
    id: 'type-controller-event',
    module: '内部数据结构',
    name: 'ControllerEvent（控制器事件）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/controller/schema/event.rs:201',
    summary: '控制器事件枚举：Input / TaskInteraction / TaskCompletion / TaskFailed / FollowUp。',
    detail: '控制器事件枚举（EventHandlerInput.event）：\n'
      + '五个变体：Input(InputEvent) / TaskInteraction / TaskCompletion / TaskFailed / FollowUp。\n\n'
      + 'event_type()：取具体变体的事件类型。',
    fresh: true,
    request: [],
    response: [],
    fields: [
      { name: 'Input', type: 'InputEvent', desc: '输入事件', typeLinks: { InputEvent: 'type-input-event' } },
      { name: 'TaskInteraction / TaskCompletion / TaskFailed / FollowUp', type: '对应事件类型', typeLinks: { TaskInteractionEvent: { id: 'type-task-events', def: 'TaskInteractionEvent' }, TaskCompletionEvent: { id: 'type-task-events', def: 'TaskCompletionEvent' }, TaskFailedEvent: { id: 'type-task-events', def: 'TaskFailedEvent' }, FollowUpEvent: { id: 'type-task-events', def: 'FollowUpEvent' } }, desc: '任务交互 / 完成 / 失败 / 追问' },
    ],
  },

  {
    id: 'type-model-request-config',
    module: '外部数据结构',
    name: 'ModelRequestConfig（模型请求配置）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/foundation/llm/model_request_config.rs:147',
    summary: '模型请求配置：model + temperature / top_p / max_tokens / stop / user / seed + 扩展字段。',
    detail: '模型请求配置（Model 的请求参数，jiuwen-va 直接构造）：\n'
      + '1. model_name（serde alias "model"）：模型名；\n'
      + '2. temperature / top_p / max_tokens / stop：采样参数；\n'
      + '3. user / seed：OpenAI 用户标识与采样种子；\n'
      + '4. 额外 provider 专属参数（flatten 捕获未命名 JSON key）。',
    fresh: true,
    request: [],
    response: [],
    fields: [
      { name: 'model_name', type: 'String', desc: '模型名（alias "model"）' },
      { name: 'temperature / top_p', type: 'f64', desc: '采样参数（缺省值）' },
      { name: 'max_tokens / stop', type: 'Option<u32> / Option<String>', desc: '长度与停止词' },
      { name: 'user / seed', type: 'Option<String> / Option<u32>', desc: '用户标识 / 采样种子' },
    ],
  },

  {
    id: 'type-model-client-config',
    module: '外部数据结构',
    name: 'ModelClientConfig（模型 client 配置）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/foundation/llm/model_request_config.rs:41',
    summary: '模型 client 配置：决定 create_model_client 构建哪个 BaseModelClient。',
    detail: '模型 client 配置（Model::new 的入参，jiuwen-va 直接构造）：\n'
      + '决定 create_model_client 构建哪个 BaseModelClient（按 provider / client_type 分发）。',
    fresh: true,
    request: [],
    response: [],
  },

  {
    id: 'type-base-model-client',
    module: '内部类',
    name: 'BaseModelClient（模型 client 协议）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/foundation/llm/model_clients/client.rs:137',
    summary: '模型 client trait：invoke / stream 的底层实现协议（Model 代理目标）。',
    detail: '模型 client 协议（Model.client 的 trait object）：\n'
      + 'invoke / stream 的底层实现（按 provider 有不同的实现；Model 统一代理）。',
    fresh: true,
    request: [],
    response: [],
  },

  {
    id: 'type-duplex-task-executor',
    module: '内部类',
    name: 'DuplexTaskExecutor（任务执行器协议）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/duplexagent/scheduler/duplex_task_executor.rs:40',
    summary: '任务执行器 trait：DuplexTaskExecutorRegistry 的元素。',
    detail: '任务执行器协议（DuplexTaskExecutorRegistry 的元素）：\n'
      + '按 task_type 注册、按任务执行（ReActTaskExecutor 是主要实现）。',
    fresh: true,
    request: [],
    response: [],
  },

  {
    id: 'type-react-task-executor',
    module: '内部类',
    name: 'ReActTaskExecutor（ReAct 任务执行器）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/duplexagent/react/react_task_executor.rs:80',
    summary: 'ReAct 任务执行器（DuplexTaskExecutor 实现）：驱动 ReAct 循环执行任务；MCP 异步进度的消费侧（读标路由 / 兜底回捞 / settle 回流）。',
    detail: 'ReAct 任务执行器（DuplexTaskExecutor 的主要实现）：\n'
      + '1. 驱动 ReactLoop 执行任务，持宿主 Weak 回引（打破环）；\n'
      + '2. MCP 异步进度消费侧：合成进度 InputEvent 入队后由本执行器读标路由——身份判定（is_mcp_async_task_progress_task）、阶段绑定（read_progress_stage → rrc）、载荷读取（read_progress_payload，缺失时按 mcp_task_id 从 McpAsyncTaskProgressHolder::peek 兜底回捞）、MCP handoff 后台轮判定、终态标记、以及按 a2a_task_id 把 react 结果 settle 回 deferred 槽。完整链路见下方详解。',
    detailLinks: { McpAsyncTaskProgressPayload: 'type-mcp-async-task-progress-payload', McpAsyncTaskProgressHolder: 'type-mcp-async-task-progress-holder' },
    fresh: true,
    request: [],
    response: [],
    fields: [
      { name: 'react_loop', type: 'Arc<ReactLoop>', typeLinks: { ReactLoop: 'type-react-loop' }, desc: 'react 循环（任务执行主体，:82）' },
      { name: 'owner_agent', type: 'Weak<dyn DuplexHostAgent>', typeLinks: { DuplexHostAgent: 'type-duplex-host-agent' }, desc: '宿主 agent 弱回引（Arc 环打破；执行时 upgrade，宿主已亡则任务报错，:90）' },
      { name: 'task_manager', type: 'Arc<AsyncTaskManager>', typeLinks: { AsyncTaskManager: 'type-async-task-manager' }, desc: '异步任务管理器（按 task_id 查任务，:92）' },
      { name: 'context_engine', type: 'Arc<Mutex<ContextEngine>>', typeLinks: { ContextEngine: 'type-context-engine' }, desc: '上下文引擎（:93）' },
      { name: 'TASK_TYPE', type: '"react"', desc: '关联常量：本执行器处理的任务类型（Java TASK_TYPE 镜像）' },
    ],
    methodsTitle: '主要方法',
    methods: [
      { name: 'new(deps, react_loop, owner_agent)', params: 'TaskExecutorDependencies, Arc<ReactLoop>, Arc<dyn DuplexHostAgent>', paramsLinks: { ReactLoop: 'type-react-loop', DuplexHostAgent: 'type-duplex-host-agent' }, returns: 'Self', desc: '构造：只取 deps 的 task_manager / context_engine（ability_manager 由宿主 agent 提供，遮蔽 deps 同 Java）；强引用 downgrade 成 Weak（:105）' },
      { name: 'execute_ability(task_id, session)', params: '&str, Arc<TaskScopedAgentSessionApi>', paramsLinks: { TaskScopedAgentSessionApi: 'type-task-scoped-agent-session-api' }, returns: 'Result<Vec<ControllerOutputChunk>, String>', returnsLinks: { ControllerOutputChunk: 'type-controller-output-chunk' }, desc: '执行入口（固有方法）：查任务 → extract_task_inputs → llm_pending_task_registry::take → 宿主解析 ability_manager → 跑 react 循环（MCP 进度消费链见下方详解，:121）' },
    ],
    methodsGroups: [
      {
        title: 'DuplexTaskExecutor trait 实现（5）',
        rows: [
          { name: 'execute_ability(task_id, session)', params: '&str, Arc<TaskScopedAgentSessionApi>', paramsLinks: { TaskScopedAgentSessionApi: 'type-task-scoped-agent-session-api' }, returns: 'Result<Vec<ControllerOutputChunk>, String>', returnsLinks: { ControllerOutputChunk: 'type-controller-output-chunk' }, desc: '委托固有方法（非递归——固有方法优先于 trait 方法，:796）' },
          { name: 'can_pause(task_id, session_id)', params: '&str, &str', returns: 'PauseCheckResult', desc: 'PauseCheckResult(false, "react task cannot be paused")（:806）' },
          { name: 'pause(task_id, session_id)', params: '&str, &str', returns: 'bool', desc: 'false——react 任务不可暂停（:812）' },
          { name: 'can_cancel(task_id, session_id)', params: '&str, &str', returns: 'CancelCheckResult', desc: 'CancelCheckResult(true, "")——react 任务恒可取消（:817）' },
          { name: 'cancel(task_id, session_id)', params: '&str, &str', returns: 'bool', desc: 'true（:820）' },
        ],
      },
    ],
    examplesTitle: '详解',
    examples: [
      {
        exId: 'rte-mcp-consume',
        text: 'MCP 进度消费链详解（字段作用见 McpAsyncTaskProgressPayload 页「字段下游作用」）：\n**① 身份与阶段**：is_mcp_async_task_progress_task 判定事件身份 → read_progress_stage 绑定阶段进 rrc（input_required 走输入回填、终态走 settle 收口）；\n**② 载荷读取 + holder 兜底**：read_progress_payload 取 metadata 精简载荷，取不到时按 mcp_task_id 从 McpAsyncTaskProgressHolder::peek 回捞完整 payload；\n**③ MCP handoff 后台轮判定**（is_mcp_async_handoff_background_task，:732）：任务 metadata 带 mcp_task_id 即 MCP handoff 派生——本轮只发 UI，settle 槽由 MCP 进度完成；\n**④ 终态标记**（mark_mcp_progress_terminal_if_needed，:746）：终态 continue_react 轮后标任务生命周期终态；\n**⑤ settle 回流**（read_deferred_a2a_task_id :600 + settle_deferred_a2a_handoff :619）：读 a2a_task_id，按当前 A2A 任务号把 react 结果 settle 回 deferred 槽——完成沿正确流回 SA。',
        links: { McpAsyncTaskProgressHolder: 'type-mcp-async-task-progress-holder', McpAsyncTaskProgressPayload: 'type-mcp-async-task-progress-payload', InFlightDelegationKeys: 'type-in-flight-delegation-keys', settle_deferred_a2a_handoff: { id: 'type-react-task-executor', ex: 'rte-settle' } },
        code: '// ① 身份与阶段\nlet mcp_async_progress = McpAsyncTaskProgressPayload::is_mcp_async_task_progress_task(&task);\nrrc::bind_remote_delegation_progress_stage(Some(\n    &McpAsyncTaskProgressPayload::read_progress_stage(&task),\n));\n// ② 载荷读取 + holder 兜底\nlet mut mcp_progress_payload = McpAsyncTaskProgressPayload::read_progress_payload(&task);\nif mcp_progress_payload.is_none() {\n    if let Some(mcp_task_id) = McpAsyncTaskProgressPayload::read_mcp_task_id(&task) {\n        mcp_progress_payload = McpAsyncTaskProgressHolder::peek(&mcp_task_id);\n    }\n}\nrrc::bind_mcp_async_task_progress_payload(mcp_progress_payload.clone());\n\n// ③ MCP handoff 后台轮判定（:732）\nfn is_mcp_async_handoff_background_task(task: &Task) -> bool {\n    task.metadata.as_ref().and_then(Value::as_object)\n        .and_then(|m| m.get(InFlightDelegationKeys::METADATA_EVENT_MCP_TASK_ID))\n        .and_then(value_to_string)\n        .map(|s| !s.trim().is_empty()).unwrap_or(false)\n}\n\n// ④ 终态标记（:746）\nfn mark_mcp_progress_terminal_if_needed(payload: Option<&McpAsyncTaskProgressPayload>) {\n    let Some(payload) = payload else { return };\n    // …按 mcp_task_id 标任务生命周期终态\n}\n\n// ⑤ settle 回流（:600 / :619）\nfn read_deferred_a2a_task_id(task: &Task) -> Option<String> {\n    let metadata = task.metadata.as_ref().and_then(Value::as_object)?;\n    if let Some(v) = metadata.get(InFlightDelegationKeys::METADATA_EVENT_DEFERRED_A2A_TASK_ID) {\n        if let Some(s) = value_to_string(v).filter(|s| !s.trim().is_empty()) { return Some(s); }\n    }\n    if let Some(v) = metadata.get(InFlightDelegationKeys::METADATA_EVENT_A2A_TASK_ID) {\n        if let Some(s) = value_to_string(v).filter(|s| !s.trim().is_empty()) { return Some(s); }\n    }\n    None\n}\n// settle_deferred_a2a_handoff(task, result)：按 a2a 任务号把 react 结果 settle 回 deferred 槽（展开见下一框）',
      },
      {
        exId: 'rte-settle',
        links: { deferred_a2a_settle: 'type-deferred-a2a-handoff-settle', METADATA_EVENT_DEFERRED_A2A_TASK_ID: 'type-in-flight-delegation-keys' },
        text: 'settle_deferred_a2a_handoff 详解（:619-718）\n**① 取槽**：metadata 的 METADATA_EVENT_DEFERRED_A2A_TASK_ID（非空才继续——只有登记了 deferred 槽的任务才 settle；注意 read_deferred_a2a_task_id 有 DEFERRED → A2A 两级回退，而 settle 入口只认 DEFERRED 键）；\n**② 组装 settle map**：result 为对象则逐键复制；\n**③ MCP 长挂跳过判定**（should_skip_mcp_long_hang_background_settle）：任务带 mcp_task_id（MCP handoff 派生）且槽仍开且结果不是 mid-flight delegation_progress → 跳过（MCP 进度自己 settle、本轮只发 UI）；若是 delegation_progress 仍需 settle 并 rearm 槽（barge 取代的 notify 要送达 SA）；\n**④ result_type 兜底**：空 → "answer"；background_delegation_handoff → "answer" 归一；\n**⑤ output 选择**：优先非空 output → 回退 response → 兜底文案 "后台委派结果已同步"（绝不从原始 search tool JSON 现造）；\n**⑥ deferred_a2a_settle::complete(a2a_task_id, settle)**：完成 deferred 槽，等待方（宿主流的 deferred settle）收到结果。',
        code: 'fn settle_deferred_a2a_handoff(task: &Task, result: &Value) {\n    let Some(metadata) = task.metadata.as_ref().and_then(Value::as_object) else { return };\n    let Some(a2a_task_id) = metadata.get(METADATA_EVENT_DEFERRED_A2A_TASK_ID) else { return };\n    let Some(a2a_task_id_str) = value_to_string(a2a_task_id).filter(|s| !s.trim().is_empty()) else { return };\n\n    let mut settle = Map::new();\n    if let Value::Object(map) = result {\n        for (k, v) in map { settle.insert(k.clone(), v.clone()); }\n    }\n    // ③ MCP 长挂跳过：MCP handoff 派生 + 槽开 + 非 delegation_progress → 本轮只发 UI\n    if should_skip_mcp_long_hang_background_settle(task, &a2a_task_id_str, settle.get("result_type")) {\n        log::info!("[DEFERRED-SETTLE] skip background complete; MCP long-hang owns a2aTaskId={}", a2a_task_id_str);\n        return;\n    }\n    // ④ result_type 兜底\n    if settle.get("result_type").and_then(|v| value_to_string(v).map(|s| s.trim().is_empty())).unwrap_or(true) {\n        settle.insert("result_type".to_string(), Value::String("answer".to_string()));\n    }\n    if "background_delegation_handoff".eq_ignore_ascii_case(settle.get("result_type").and_then(Value::as_str).unwrap_or("")) {\n        settle.insert("result_type".to_string(), Value::String("answer".to_string()));\n    }\n    // ⑤ output：output → response → 兜底文案\n    let output_val = settle.get("output").cloned()\n        .filter(|v| value_to_string(v).map(|s| !s.trim().is_empty()).unwrap_or(false))\n        .or_else(|| settle.get("response").cloned()\n            .filter(|v| value_to_string(v).map(|s| !s.trim().is_empty()).unwrap_or(false)));\n    match output_val.as_ref().and_then(value_to_string).filter(|s| !s.trim().is_empty()) {\n        Some(s) => { settle.insert("output".to_string(), Value::String(s)); }\n        None => { settle.insert("output".to_string(), Value::String("后台委派结果已同步".to_string())); }\n    }\n    // ⑥ 完成 deferred 槽\n    deferred_a2a_settle::complete(&a2a_task_id_str, Some(Value::Object(settle)));\n}',
      },
    ],
  },

  {
    id: 'type-workflow-snapshot',
    module: '内部数据结构',
    name: 'WorkflowSnapshot（workflow 快照）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/session/checkpointer/mod.rs:149',
    summary: 'workflow 快照：schema 版本 + 组装状态（分区 JSON）+ 待提交更新。',
    detail: 'workflow 快照（Checkpointer.save_workflow 的载荷）：\n'
      + '1. version：schema 版本（当前 1）；\n'
      + '2. state：组装的工作流状态（io / global / comp / workflow / trace 分区）；\n'
      + '3. updates：待提交更新（非 commit 状态为 None）。',
    fresh: true,
    request: [],
    response: [],
    fields: [
      { name: 'version', type: 'u32', desc: 'schema 版本（当前 1）' },
      { name: 'state', type: 'serde_json::Value', desc: '组装状态（分区 JSON）' },
      { name: 'updates', type: 'Option<serde_json::Value>', desc: '待提交更新' },
    ],
  },
{
    id: 'type-task-events',
    module: '内部数据结构',
    name: '任务事件族（合集）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/controller/schema/event.rs',
    summary: 'ControllerEvent 的任务事件四个载荷类型：完成 / 交互 / 失败 / 追问。',
    detail: 'ControllerEvent 的任务事件载荷（ControllerEvent 除 Input 外的四个变体）：\n'
      + '1. TaskCompletionEvent：任务完成事件（事件基座 + 任务结果）；\n'
      + '2. TaskInteractionEvent：任务交互事件；\n'
      + '3. TaskFailedEvent：任务失败事件；\n'
      + '4. FollowUpEvent：追问事件。\n\n'
      + 'EventHandler 各入口（handle_task_completion 等）经 EventHandlerInput.event 收到。',
    fresh: true,
    request: [],
    response: [],
    defs: [
      {
        name: 'TaskCompletionEvent',
        path: 'controller/schema/event.rs:84',
        desc: '任务完成事件载荷。',
        code: 'pub struct TaskCompletionEvent { /* 事件基座 + 任务结果 */ }',
      },
      {
        name: 'TaskInteractionEvent',
        path: 'controller/schema/event.rs:111',
        desc: '任务交互事件载荷。',
        code: 'pub struct TaskInteractionEvent { /* 事件基座 + 交互数据 */ }',
      },
      {
        name: 'TaskFailedEvent',
        path: 'controller/schema/event.rs:146',
        desc: '任务失败事件载荷。',
        code: 'pub struct TaskFailedEvent { /* 事件基座 + 失败原因 */ }',
      },
      {
        name: 'FollowUpEvent',
        path: 'controller/schema/event.rs:174',
        desc: '追问事件载荷。',
        code: 'pub struct FollowUpEvent { /* 事件基座 + 追问数据 */ }',
      },
    ],
  },

  {
    id: 'type-event-type',
    module: '内部数据结构',
    name: 'EventType（事件类型）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/controller/schema/event_type.rs:12',
    summary: '事件类型枚举：Input / TaskInteraction / TaskCompletion / TaskFailed / FollowUp 等。',
    detail: '事件类型枚举（Event.event_type 的取值）：\n'
      + 'Input / TaskInteraction / TaskCompletion / TaskFailed / FollowUp（对应 ControllerEvent 五个变体）。',
    fresh: true,
    request: [],
    response: [],
  },

  {
    id: 'type-usage-metadata',
    module: '内部数据结构',
    name: 'UsageMetadata（用量元数据）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/foundation/llm/usage.rs:17',
    summary: 'LLM 用量元数据（AssistantMessage.usage_metadata）。',
    detail: 'LLM 用量元数据（AssistantMessage.usage_metadata）：\n'
      + 'token 用量等信息（Model.invoke / stream 产出）。',
    fresh: true,
    request: [],
    response: [],
  },

  {
    id: 'type-callback-chain',
    module: '内部类',
    name: 'CallbackChain（回调链）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/runner/callback/chain.rs:27',
    summary: '回调链（CallbackFramework.chains 的元素）：按序编排的一组回调。',
    detail: '回调链（CallbackFramework.chains 的元素）：\n'
      + '把多个回调按序编排成链执行（register 的链条形态）。',
    fresh: true,
    request: [],
    response: [],
  },

  {
    id: 'type-event-filter',
    module: '内部类',
    name: 'EventFilter（事件过滤器）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/runner/callback/filter.rs:36',
    summary: '事件过滤器 trait（CallbackFramework.filters / global_filters 的元素）。',
    detail: '事件过滤器协议（CallbackFramework.filters / global_filters 的元素）：\n'
      + '按事件 / 全局过滤回调触发（熔断器 CircuitBreakerFilter 是其实现之一）。',
    fresh: true,
    request: [],
    response: [],
  },
{
    id: 'type-session-ref',
    module: '内部类',
    name: 'SessionRef（会话引用协议）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/single_agent/rail/mod.rs:242',
    summary: '会话引用 trait（受控下转）：rail 上下文里统一访问会话的协议。',
    detail: '会话引用协议（AgentCallbackContext.session 的元素）：\n'
      + '受控下转（as_agent_session_api 返回 Some(self) 等模式），rail / parser 经它触达会话状态面。',
    fresh: true,
    request: [],
    response: [],
  },

  {
    id: 'type-model-context-ref',
    module: '内部类',
    name: 'ModelContextRef（模型上下文引用协议）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/single_agent/rail/mod.rs:252',
    summary: '模型上下文引用 trait：rail 上下文里统一访问模型上下文的协议。',
    detail: '模型上下文引用协议（AgentCallbackContext.context 的元素）：\n'
      + 'rail 经它触达模型上下文面（消息 / 工具等）。',
    fresh: true,
    request: [],
    response: [],
  },

  {
    id: 'type-task',
    module: '内部数据结构',
    name: 'Task（任务）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/controller/task.rs:83',
    summary: '任务：会话 / 类型 / 优先级 / 输入帧 / 输出 / 状态 / 父子关系。',
    detail: '任务（TaskManager.tasks 的元素）：\n'
      + '1. session_id / task_id / task_type / description：身份与类型；\n'
      + '2. priority：优先级；inputs / outputs：输入帧与输出；\n'
      + '3. status：任务状态；parent_task_id / context_id：父子与上下文。',
    fresh: true,
    request: [],
    response: [],
    fields: [
      { name: 'session_id / task_id / task_type', type: 'String', desc: '会话 / 任务 / 类型' },
      { name: 'description / priority', type: 'Option<String> / i32', desc: '描述与优先级' },
      { name: 'inputs / outputs', type: 'Vec<DataFrame> / Vec<OutputSchema>', desc: '输入帧与输出', typeLinks: { DataFrame: 'type-data-frame' } },
      { name: 'status', type: 'TaskStatus', typeLinks: { TaskStatus: 'type-task-status' }, desc: '任务状态' },
      { name: 'parent_task_id / context_id', type: 'Option<String>', desc: '父子与上下文' },
    ],
  },

  {
    id: 'type-running-tasks-map',
    module: '内部数据结构',
    name: 'RunningTasksMap（运行任务表）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/duplexagent/scheduler/background_completion_pin_policy.rs:25',
    summary: '类型别名：Arc<Mutex<HashMap<String, RunningTaskEntry>>>——运行中任务快照表。',
    detail: '类型别名：运行中任务快照表（BackgroundCompletionPinPolicy.running_tasks）。\n\n'
      + 'RunningTaskEntry 为私有类型（task_scheduler.rs 内部），本别名是共享访问入口。',
    fresh: true,
    request: [],
    response: [],
    defs: [
      {
        name: 'RunningTasksMap（类型别名）',
        path: 'duplexagent/scheduler/background_completion_pin_policy.rs:25',
        desc: 'taskId → 运行条目，互斥 + Arc 共享。',
        code: 'pub type RunningTasksMap = Arc<Mutex<HashMap<String, RunningTaskEntry>>>;',
      },
    ],
  },

  {
    id: 'type-react-agent',
    module: '内部类',
    name: 'ReActAgent（单 agent ReAct 执行体）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/single_agent/react_agent.rs:45',
    summary: '单 agent ReAct 执行体（singleagent 侧；duplex 用 ReactLoop）。',
    detail: '单 agent ReAct 执行体（singleagent 侧）：\n'
      + 'callback_manager + 能力注册表 + ReAct 循环（duplex 侧对应 ReactLoop）。',
    fresh: true,
    request: [],
    response: [],
  },
{
    id: 'type-task-status',
    module: '内部数据结构',
    name: 'TaskStatus（任务状态）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/controller/task.rs:17',
    summary: '任务状态枚举：Submitted / Working / Paused / InputRequired / Completed / Canceled / Failed / Waiting / Unknown。',
    detail: '任务状态枚举（Task.status / AgentResult.status 的取值）：\n'
      + '九个状态：Submitted / Working / Paused / InputRequired / Completed / Canceled / Failed / Waiting / Unknown。\n\n'
      + 'as_str()：线缆值（kebab-case，AgentResult.status 的 serde 匹配）。',
    fresh: true,
    request: [],
    response: [],
    methods: [
      { name: 'as_str()', params: '无', returns: "&'static str", desc: '线缆值（kebab-case）' },
    ],
  },

  {
    id: 'type-task-manager-state',
    module: '内部数据结构',
    name: 'TaskManagerState（任务管理器状态）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/controller/modules/task_manager.rs:537',
    summary: '任务管理器状态（enable_task_persistence 时的持久化载荷）。',
    detail: '任务管理器状态（TaskManager 的持久化载荷）：\n'
      + 'ControllerConfig.enable_task_persistence 开启时，任务状态跨会话存 / 取。',
    fresh: true,
    request: [],
    response: [],
  },

  {
    id: 'type-hook-type',
    module: '内部数据结构',
    name: 'HookType（钩子类型）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/runner/callback/types.rs:64',
    summary: '回调钩子类型枚举（CallbackFramework.hooks 的键）。',
    detail: '回调钩子类型枚举（CallbackFramework.hooks 的键）：\n'
      + '事件生命周期各阶段的钩子分类。',
    fresh: true,
    request: [],
    response: [],
  },

  {
    id: 'type-circuit-breaker-filter',
    module: '内部类',
    name: 'CircuitBreakerFilter（熔断过滤器）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/runner/callback/filter.rs:374',
    summary: '熔断过滤器（EventFilter 实现）：连续失败后熔断回调触发。',
    detail: '熔断过滤器（EventFilter 实现，CallbackFramework.circuit_breakers 的元素）：\n'
      + '连续失败达到阈值后熔断，阻止后续回调触发（保护下游）。',
    fresh: true,
    request: [],
    response: [],
  },

  {
    id: 'type-simple-agent-interaction',
    module: '内部数据结构',
    name: 'SimpleAgentInteraction（简单交互上下文）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/session/interaction.rs:208',
    summary: '简单交互上下文（AgentSessionApi.interaction 的元素）。',
    detail: '简单交互上下文（AgentSessionApi.interaction 的元素）：\n'
      + '会话交互的简单上下文（交互轮次等）。',
    fresh: true,
    request: [],
    response: [],
  },
{
    id: 'type-tracer',
    module: '内部类',
    name: 'Tracer（追踪器）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/session/tracer/tracer.rs:27',
    summary: '会话追踪器（AgentSession.tracer）：trace 流的 span 管理。',
    detail: '会话追踪器（AgentSession.tracer）：\n'
      + 'trace 流的 span 管理（TraceAgentSpan 等）。',
    fresh: true,
    request: [],
    response: [],
  },

  {
    id: 'type-trace-agent-span',
    module: '内部数据结构',
    name: 'TraceAgentSpan（agent trace span）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/session/tracer/span.rs:205',
    summary: 'agent 的 trace span（AgentSession.agent_span）。',
    detail: 'agent 的 trace span（AgentSession.agent_span）：\n'
      + 'trace 流里 agent 级的 span（起止与属性）。',
    fresh: true,
    request: [],
    response: [],
  },

  {
    id: 'type-callback-metrics',
    module: '内部数据结构',
    name: 'CallbackMetrics（回调指标）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/runner/callback/types.rs:330',
    summary: '回调指标（CallbackFramework.metrics 的元素；Builder 构造）。',
    detail: '回调指标（CallbackFramework.metrics 的元素）：\n'
      + '回调触发次数 / 耗时等指标（CallbackMetricsBuilder 构造）。',
    fresh: true,
    request: [],
    response: [],
  },

  {
    id: 'type-react-runtime-config-builder',
    module: '内部类',
    name: 'ReactRuntimeConfigBuilder（ReAct 运行配置构造器）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/duplexagent/react/react_runtime_config.rs:165',
    summary: 'ReactRuntimeConfig 的 Builder（链式构造）。',
    detail: 'ReactRuntimeConfig 的 Builder（链式构造）：\n'
      + '逐项设置 react_config / prompt / 策略 / 处理器等后 build 出 ReactRuntimeConfig。',
    fresh: true,
    request: [],
    response: [],
  },

  {
    id: 'fn-model-client-factory',
    module: '内部类',
    name: 'create_model_client()（模型 client 工厂）',
    method: '函数',
    path: 'crates/openjiuwen-core/src/foundation/llm/model_clients/client.rs:391',
    summary: '按 ModelClientConfig 构建 BaseModelClient（register_factory 注册的工厂优先）。',
    detail: '模型 client 工厂函数（Model::new 内部调用）：\n'
      + '1. 按 ModelClientConfig 的 provider 查已注册工厂（register_factory）；\n'
      + '2. 命中 → 工厂构建；未命中 → 内置实现（错误）。',
    fresh: true,
    request: [],
    response: [],
    methods: [
      { name: 'create_model_client(config, request_config)', params: '&ModelClientConfig, &ModelRequestConfig', returns: 'Result<Box<dyn BaseModelClient>, BaseError>', desc: '构建模型 client', paramsLinks: { ModelClientConfig: 'type-model-client-config', ModelRequestConfig: 'type-model-request-config' }, returnsLinks: { BaseModelClient: 'type-base-model-client' } },
      { name: 'register_factory(factory)', params: 'Arc<dyn ModelClientFactory>', paramsLinks: { ModelClientFactory: 'type-model-client-factory' }, returns: '无', desc: '注册自定义工厂（provider 覆盖）' },
    ],
  },
{
    id: 'type-model-client-factory',
    module: '内部类',
    name: 'ModelClientFactory（模型 client 工厂协议）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/foundation/llm/model_clients/client.rs:335',
    summary: '模型 client 工厂 trait：register_factory 注册、create_model_client 按配置构建。',
    detail: '模型 client 工厂协议（register_factory / create_model_client 的 SPI）：\n'
      + '按 ModelClientConfig 的 provider 分发构建 BaseModelClient；宿主可注册自定义工厂覆盖内置实现。',
    fresh: true,
    request: [],
    response: [],
  },

  {
    id: 'type-callback-manager',
    module: '内部类',
    name: 'CallbackManager（会话回调管理器）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/session/callback.rs:41',
    summary: '会话回调管理器（AgentSession.callback_manager）。',
    detail: '会话回调管理器（AgentSession.callback_manager）：\n'
      + '会话级的回调注册与触发（区别于 rail 层的 AgentCallbackManager）。',
    fresh: true,
    request: [],
    response: [],
  },

  {
    id: 'type-config',
    module: '内部数据结构',
    name: 'Config（会话配置）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/session/config.rs:160',
    summary: '会话配置（AgentSession.config，Arc 共享）。',
    detail: '会话配置（AgentSession.config，Arc 共享）：\n'
      + '会话级配置（envs 等）。',
    fresh: true,
    request: [],
    response: [],
  },

  {
    id: 'type-in-flight-delegation-keys',
    module: '内部类',
    name: 'InFlightDelegationKeys（in-flight 委派键常量族）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/duplexagent/schema/in_flight_delegation_keys.rs:9',
    summary: 'in-flight / 后台委派的状态与 metadata 键常量族（24 个 &str 常量，单元结构体关联常量）：状态键 + background 事件族 + remote/mcp 进度事件族。',
    detail: 'in-flight / 后台委派的状态与 metadata 键常量族（单元结构体 + 关联 &str 常量，调用处写法 InFlightDelegationKeys::STATE_KEY）。\n\n'
      + '三大用途：\n'
      + '1. 会话状态键（STATE_KEY / SUPERSEDED_HOST_STATE_KEY / STATE_HOST_A2A_TASK_MAP）：pending remote delegation store 与宿主→A2A 映射的状态存取；\n'
      + '2. 事件身份与字段 metadata：合成 InputEvent 按这些键打标（mcp_async_task_progress / remote_delegation_progress / background_delegation_complete 三族），执行器与 rail 按同键读标路由；\n'
      + '3. 载荷随行键（*_PAYLOAD）：to_notify_map 完整载荷随事件走。\n\n'
      + '消费方：react_task_executor（读标路由 / settle）、McpAsyncTaskProgressPayload / RemoteDelegationProgressPayload / BackgroundDelegationCompletionPayload（to_input_event* 打标）、消息 metadata 一致性（METADATA_BACKGROUND_COMPLETION 与 MessageMetadataKeys 对齐）。',
    detailLinks: { McpAsyncTaskProgressPayload: 'type-mcp-async-task-progress-payload' },
    request: [],
    response: [],
    fieldsTitle: '常量清单（24 个，按用途分组）',
    fields: [
      { name: 'STATE_KEY', type: '"in_flight_delegations"', desc: 'in-flight 委派状态键（会话 state）' },
      { name: 'SUPERSEDED_HOST_STATE_KEY', type: '"superseded_host_tasks"', desc: '被取代的宿主任务状态键' },
      { name: 'STATE_HOST_A2A_TASK_MAP', type: '"host_a2a_task_map"', desc: '宿主 → A2A 任务映射状态键' },
      { name: 'METADATA_SYNTHETIC / METADATA_IN_FLIGHT', type: '"synthetic" / "in_flight"', desc: '合成 / 在途标记' },
      { name: 'METADATA_DELEGATION_STATUS / _EXECUTING', type: '"delegation_status" / "executing"', desc: '委派状态与执行中标记' },
      { name: 'METADATA_TOOL_NAME', type: '"tool_name"', desc: '工具名 metadata 键' },
      { name: 'SUPPRESS_TOOL_RESULT', type: '"_background_delegation_suppress_tool_result"', desc: '抑制工具结果回显的 metadata 键' },
      { name: 'METADATA_BACKGROUND_COMPLETION', type: '"background_completion"', desc: '后台完成标记（与 MessageMetadataKeys 对齐）' },
      { name: 'METADATA_EVENT_BACKGROUND_COMPLETION / CALL_ID / HOST_TASK_ID / TOOL_NAME / DEFERRED_A2A_TASK_ID', type: '"background_delegation_complete" / "background_delegation_call_id" / "background_delegation_host_task_id" / "background_delegation_tool_name" / "background_delegation_a2a_task_id"', desc: 'background 完成事件族：身份 + call / host task / tool / 延迟 A2A 任务号' },
      { name: 'METADATA_EVENT_REMOTE_DELEGATION_PROGRESS', type: '"remote_delegation_progress"', desc: 'remote 委派进度事件身份' },
      { name: 'METADATA_EVENT_PROGRESS_STAGE / MCP_TASK_ID / CORRELATION_ID / A2A_TASK_ID', type: '"remote_delegation_progress_stage" / "remote_delegation_mcp_task_id" / "remote_delegation_correlation_id" / "remote_delegation_a2a_task_id"', desc: 'remote 进度事件字段族（阶段 / 任务号 / 相关标识 / A2A 任务号）' },
      { name: 'METADATA_EVENT_REMOTE_DELEGATION_PAYLOAD', type: '"remote_delegation_payload"', desc: 'remote 载荷随行键' },
      { name: 'METADATA_EVENT_MCP_ASYNC_TASK_PROGRESS', type: '"mcp_async_task_progress"', desc: 'MCP 异步任务进度事件身份' },
      { name: 'METADATA_EVENT_SA_SESSION_ID', type: '"mcp_async_task_sa_session_id"', desc: '宿主会话随行键（MCP 进度事件）' },
      { name: 'METADATA_EVENT_MCP_ASYNC_TASK_PAYLOAD', type: '"mcp_async_task_payload"', desc: 'MCP 载荷随行键（to_notify_map 全量）' },
    ],
  },

  {
    id: 'type-query-formatters',
    module: '内部类',
    name: '查询格式化器族（合集）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/duplexagent/schema/',
    summary: 'ReactRuntimeConfig 的四个查询格式化器 trait：后台完成 / in-flight 占位 / 远端委派进度 / MCP 异步任务进度。',
    detail: 'ReactRuntimeConfig 的四个查询格式化器 trait：\n'
      + '1. BackgroundCompletionQueryFormatter：后台完成查询格式化；\n'
      + '2. InFlightPlaceholderFormatter：in-flight 委派占位格式化；\n'
      + '3. RemoteDelegationProgressQueryFormatter：远端委派进度查询格式化；\n'
      + '4. McpAsyncTaskProgressQueryFormatter：MCP 异步任务进度查询格式化。\n\n'
      + '各自把场景数据格式化成模型查询（U* 文案定制点）。',
    fresh: true,
    request: [],
    response: [],
    defs: [
      { name: 'BackgroundCompletionQueryFormatter', path: 'duplexagent/schema/background_completion_query_formatter.rs:14', desc: '后台完成查询格式化 trait。', code: 'pub trait BackgroundCompletionQueryFormatter: Send + Sync { /* ... */ }' },
      { name: 'InFlightPlaceholderFormatter', path: 'duplexagent/schema/in_flight_synthetic_ta_formatter.rs:20', desc: 'in-flight 委派占位格式化 trait。', code: 'pub trait InFlightPlaceholderFormatter: Send + Sync { /* ... */ }' },
      { name: 'RemoteDelegationProgressQueryFormatter', path: 'duplexagent/schema/remote_delegation_progress_query_formatter.rs:14', desc: '远端委派进度查询格式化 trait。', code: 'pub trait RemoteDelegationProgressQueryFormatter: Send + Sync { /* ... */ }' },
      { name: 'McpAsyncTaskProgressQueryFormatter', path: 'duplexagent/async_tasks/api/mcp_async_task_progress_query_formatter.rs:15', desc: 'MCP 异步任务进度查询格式化 trait。', code: 'pub trait McpAsyncTaskProgressQueryFormatter: Send + Sync { /* ... */ }' },
    ],
  },
{
    id: 'type-output-schema',
    module: '外部数据结构',
    name: 'OutputSchema（流输出 schema）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/session/stream.rs:79',
    summary: '流输出 schema（Runner.run_agent_streaming / 流通道的元素，jiuwen-va 使用）。',
    detail: '流输出 schema（Runner.run_agent_streaming 的流元素、StreamWriter 的输出帧类型）：\n'
      + 'LLM token / 工具调用与结果 / 推理 / 用量 / 最终答案等输出块的统一 schema。',
    fresh: true,
    request: [],
    response: [],
  },

  {
    id: 'type-session-state',
    module: '内部数据结构',
    name: 'SessionState（会话状态）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/session/state.rs:15',
    summary: '会话状态：全局 KV（Mutex 保护的 global map）。',
    detail: '会话状态（AgentSession.state，Arc 共享）：\n'
      + 'global：全局 KV map（Mutex 保护）。',
    fresh: true,
    request: [],
    response: [],
    fields: [
      { name: 'global', type: 'Mutex<HashMap<String, serde_json::Value>>', desc: '全局 KV' },
    ],
  },

  {
    id: 'type-base-agent',
    module: '外部接口',
    name: 'BaseAgent（基础 agent 协议）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/single_agent/base.rs:36',
    summary: '基础 agent trait：card + 能力管理器 + prompt 构建器 + rail 注册 + invoke / stream（jiuwen-va 使用）。',
    detail: '基础 agent 协议（Runner 调度 / AgentFactory 产出的 trait object，jiuwen-va 使用）：\n'
      + '1. card / ability_manager / prompt_builder：身份卡、能力管理器、prompt 构建器；\n'
      + '2. register_rail：rail 注册；\n'
      + '3. invoke / stream：批量与流式执行。\n\n'
      + 'Runner::run_agent / run_agent_streaming 按本 trait 调度。',
    fresh: true,
    request: [],
    response: [],
    methods: [
      { name: 'card()', params: '无', returns: '&AgentCard', desc: '身份卡', returnsLinks: { AgentCard: 'type-agent-card' } },
      { name: 'invoke(inputs, session)', params: 'serde_json::Value, Option<Session>', returns: 'Result<Value, BaseError>', desc: '批量执行（async）' },
      { name: 'stream(inputs, session)', params: 'serde_json::Value, Option<Session>', returns: 'Pin<Box<dyn Stream<Item = OutputSchema> + Send>>', desc: '流式执行', returnsLinks: { OutputSchema: 'type-output-schema' } },
    ],
  },
{
    id: 'fn-chain-load-agent-json',
    module: '外部接口',
    name: '加载 Agent JSON（serde_json::from_str::<AgentSpec>）',
    method: '函数',
    path: 'jiuwen-va/src-tauri/src/bbp_demo.rs:817',
    summary: '主调用链第 2 步：解析 agent JSON 为 AgentSpec（id / description / prompt / react / context / background / trace）。',
    detail: '主调用链第 2 步（bbp_demo::build_runtime 内）：\n'
      + 'serde_json::from_str::<AgentSpec>(json) 解析 agent 定义 JSON（system / media 各一份）为 AgentSpec。\n\n'
      + 'AgentSpec 是宿主（jiuwen-va）本地类型（bbp_demo.rs:60+），非 agent-core-rust 类型；解析出的字段（id / description / prompt / react / context / background / trace）驱动后续构造运行配置与 AgentCard。',
    fresh: true,
    request: [
      { name: 'json', type: '&str', required: true, desc: 'agent 定义 JSON 文本' },
    ],
    response: [
      { name: 'spec', type: 'Result<AgentSpec, serde_json::Error>', desc: '解析出的 agent 定义（宿主本地类型）' },
    ],
  },

  {
    id: 'fn-chain-build-runtime-config',
    module: '外部接口',
    name: '构造运行配置（agent_runtime_config）',
    method: '函数',
    path: 'jiuwen-va/src-tauri/src/bbp_demo.rs:576',
    summary: '主调用链第 3 步：由 AppConfig + AgentSpec + 处理器组装 ReactRuntimeConfig。',
    detail: '主调用链第 3 步（bbp_demo 的 agent_runtime_config）：\n'
      + '输入 AppConfig、AgentSpec、Vec<ProcessorSpec>、expose_all 标志，产出 ReactRuntimeConfig：\n'
      + '1. 设置模型（model name / provider / api）、迭代上限、system prompt；\n'
      + '2. 后台完成 / 委派进度等场景 prompt 与 formatter；\n'
      + '3. 上下文处理器与后台配置。',
    fresh: true,
    request: [
      { name: 'config / spec / processors / expose_all', type: '&AppConfig, &AgentSpec, Vec<ProcessorSpec>, bool', required: true, desc: '应用配置 + agent 定义 + 处理器列表 + 工具暴露开关' },
    ],
    defs: [
      {
        name: 'AppConfig',
        path: 'jiuwen-va/src-tauri/src/config.rs（宿主本地类型）',
        desc: '宿主侧应用配置（jiuwenva_duplex 等），agent_runtime_config 的入参；非 agent-core-rust 类型。',
        code: 'pub struct AppConfig { /* 宿主本地定义 */ }',
      },
    ],
    response: [
      { name: 'runtime', type: 'ReactRuntimeConfig', link: 'type-react-runtime-config', desc: '组装完成的运行配置' },
    ],
  },

  {
    id: 'fn-chain-build-agent-card',
    module: '外部接口',
    name: '构造 AgentCard（AgentCard::new + set_input_params）',
    method: '函数',
    path: 'crates/openjiuwen-core/src/single_agent/agent_card.rs:48',
    summary: '主调用链第 4 步：由 AgentSpec 构造 AgentCard（id / name / description + 输入参数 schema）。',
    detail: '主调用链第 4 步：\n'
      + '1. AgentCard::new(id, name, description) 构造身份卡；\n'
      + '2. set_input_params 挂输入参数 JSON Schema。\n\n'
      + '产出的 AgentCard 用于 DuplexReActAgent::new 与 A2A 注册。',
    fresh: true,
    request: [
      { name: 'id / name / description', type: '&str ×3', required: true, desc: '来自 AgentSpec 的身份字段' },
    ],
    response: [
      { name: 'card', type: 'AgentCard', link: 'type-agent-card', desc: 'agent 身份卡' },
    ],
  },

  {
    id: 'fn-chain-build-agent',
    module: '外部接口',
    name: '构造 Agent（DuplexReActAgent::new）',
    method: '函数',
    path: 'crates/openjiuwen-core/src/duplexagent/duplex_react_agent.rs:205',
    summary: '主调用链第 5 步：card + ReactRuntimeConfig + 上下文引擎配置组装 DuplexReActAgent。',
    detail: '主调用链第 5 步（bbp_demo.rs:790/932）：\n'
      + 'DuplexReActAgent::new(card, runtime, Some(context)).await：\n'
      + '1. 建立 rail 回调管理器与能力管理器；\n'
      + '2. 上下文引擎（Some(context) 传入配置，None 用于嵌入 / 测试）；\n'
      + '3. 返回 Arc<DuplexReActAgent>（host 宿主形态）。',
    fresh: true,
    request: [
      { name: 'card / runtime / context', type: 'AgentCard, ReactRuntimeConfig, Option<ContextEngineConfig>', required: true, desc: '身份卡 + 运行配置 + 上下文引擎配置' },
    ],
    response: [
      { name: 'agent', type: 'Result<Arc<DuplexReActAgent>, BaseError>', desc: '组装完成的 agent', typeLinks: { DuplexReActAgent: 'type-duplex-react-agent' } },
    ],
  },

  {
    id: 'fn-chain-configure-controller',
    module: '外部接口',
    name: '配置 DuplexController（configure_with_config）',
    method: '函数',
    path: 'crates/openjiuwen-core/src/duplexagent/duplex_react_agent.rs:653',
    summary: '主调用链第 6 步：注入 DuplexControllerConfig（Host / Worker、并发、UA 原子性、后台配置）并自动注册标准 Rails。',
    detail: '主调用链第 6 步（bbp_demo.rs:806/948）：\n'
      + 'configure_with_config(controller)：\n'
      + '1. 按 RailRole（Host / Worker）应用 DuplexDelegationRails 标准捆绑；\n'
      + '2. 设置 Host/Worker、并发、UA 原子性、后台完成配置；\n'
      + '3. 初始化 DuplexController（调度三件套 + matcher 注册表 + 并行流面）。',
    fresh: true,
    request: [
      { name: 'controller', type: 'DuplexControllerConfig', required: true, desc: 'duplex 控制器配置', link: 'type-duplex-controller-config' },
    ],
    response: [
      { name: '—', type: 'Result<(), BaseError>', desc: '配置结果' },
    ],
  },

  {
    id: 'fn-chain-register-rails',
    module: '外部接口',
    name: '注册业务 Rail（register_rail_shared）',
    method: '函数',
    path: 'crates/openjiuwen-core/src/duplexagent/duplex_react_agent.rs:558',
    summary: '主调用链第 8 步：把 Demo 业务 Rail 逐个挂入 agent 的 model / tool 生命周期。',
    detail: '主调用链第 8 步（bbp_demo.rs:810-845/952-959）：\n'
      + 'register_rail_shared(Box::new(XxxRail))：\n'
      + '1. rail 注册进 AgentCallbackManager（注册顺序触发）；\n'
      + '2. rail.tools() 声明的工具自动挂到 agent；\n'
      + '3. hook 经 AgentCallbackContext 读写 inputs / extra 或 force-finish。\n\n'
      + 'Media / System 各自注册的 Rail 清单见 bbp_demo_rails.rs。',
    fresh: true,
    request: [
      { name: 'rail', type: 'Box<dyn AgentRail>', required: true, desc: '业务 rail 实例', link: 'type-agent-rail' },
    ],
    response: [
      { name: '—', type: 'Result<(), BaseError>', desc: '注册结果' },
    ],
  },

  {
    id: 'fn-chain-publish-a2a',
    module: '外部接口',
    name: '发布 Media A2A（register_duplex_react_agent + serve_with_listener）',
    method: '函数',
    path: 'crates/openjiuwen-core/src/extension/a2a/server/registry/agent_registry.rs:72',
    summary: '主调用链第 9 步：把 agent 注册进 A2A registry 并以 Axum 服务发布（Tokio/Axum 替代 Spring 宿主）。',
    detail: '主调用链第 9 步（bbp_demo.rs:864/885）：\n'
      + '1. register_duplex_react_agent(id, Arc<DuplexReActAgent>)：登记 A2A agent；\n'
      + '2. OpenJiuwenA2aAgentExecutor 包装执行；\n'
      + '3. serve_with_listener(card, executor, listener, ...)（lf_axum_server.rs:109）：以 Axum 起 HTTP 服务（JSON-RPC 端点 + 健康检查）。',
    fresh: true,
    request: [
      { name: 'id / agent', type: '&str, Arc<DuplexReActAgent>', required: true, desc: 'A2A 注册 id 与 agent' },
    ],
    response: [
      { name: 'server', type: 'Result<..., BaseError>', desc: '服务启动结果' },
    ],
  },

  {
    id: 'fn-chain-register-remote-da',
    module: '外部接口',
    name: '发现并注册远端 DA（resolver → A2aRemoteClient → register_remote_agent）',
    method: '函数',
    path: 'crates/openjiuwen-core/src/runner/drunner/remoteclient/remote_agent_registry.rs:23',
    summary: '主调用链第 10 步：WellKnownAgentCardResolver 发现远端 → A2aRemoteClient 建连 → StreamingRemoteAgent 包装并注册。',
    detail: '主调用链第 10 步（bbp_demo.rs:698/655/658/904/974）：\n'
      + '1. WellKnownAgentCardResolver 解析远端 agent 卡；\n'
      + '2. A2aRemoteClient::new（drunner/remoteclient/mod.rs:420）建连；\n'
      + '3. StreamingRemoteAgent::new（streaming_remote_agent.rs:59）包装；\n'
      + '4. register_remote_agent（remote_agent_registry.rs:23）+ agent.add_agent_shared(card) 挂入。',
    fresh: true,
    request: [
      { name: 'url / id / config / card', type: '远端端点与 agent 卡', required: true, desc: '远端 DA 的发现信息' },
    ],
    response: [
      { name: 'agent', type: 'Arc<dyn A2aCapableRemoteAgent>', desc: '注册完成的远端 agent' },
    ],
  },

  {
    id: 'fn-chain-create-session',
    module: '外部接口',
    name: '创建请求 Session（TaskScopedAgentSessionApi::new）',
    method: '函数',
    path: 'crates/openjiuwen-core/src/session/task_scoped_agent_session_api.rs:154',
    summary: '主调用链第 11 步：为一次请求创建 task 级 session 门面（稳定 session id + 身份卡 + task scope）。',
    detail: '主调用链第 11 步（bbp_demo.rs:1275）：\n'
      + 'TaskScopedAgentSessionApi::new(...)：稳定 session id、身份卡、task scope 的 session 门面（流路由 / attrs / preRun hooks）。\n\n'
      + '后续 stream 调用与 AsyncMcpTool kwargs.session 都使用本门面。',
    fresh: true,
    request: [
      { name: 'session_id / card / ...', type: '稳定 session id + AgentCard + task scope', required: true, desc: '会话构造参数' },
    ],
    response: [
      { name: 'session', type: 'TaskScopedAgentSessionApi', link: 'type-task-scoped-agent-session-api', desc: 'task 级 session 门面' },
    ],
  },

  {
    id: 'fn-chain-run-stream',
    module: '外部接口',
    name: '运行流（system_agent.stream）',
    method: '函数',
    path: 'crates/openjiuwen-core/src/duplexagent/duplex_react_agent.rs:280',
    summary: '主调用链第 12 步：提交 query 与 session 启动并行流式执行（ParallelControllerStream）。',
    detail: '主调用链第 12 步（bbp_demo.rs:1284）：\n'
      + 'system_agent.stream(inputs, session, None)：\n'
      + '1. 校验流模式并分流（parallel_session_queries 开 → 并行，关 → 非并行）；\n'
      + '2. 返回 ParallelControllerStream 供前端逐块消费。',
    fresh: true,
    request: [
      { name: 'inputs / session / stream_modes', type: 'Value / Arc<TaskScopedAgentSessionApi> / Option<Vec<StreamMode>>', required: true, desc: '查询 + 会话 + 流模式' },
    ],
    response: [
      { name: 'stream', type: 'ParallelControllerStream', link: 'type-parallel-controller-stream', desc: '流式输出' },
    ],
  },

  {
    id: 'fn-chain-execute-remote-a2a',
    module: '外部接口',
    name: '执行远端 A2A（HostDelegationRail + execute_remote_a2a_streaming）',
    method: '函数',
    path: 'crates/openjiuwen-core/src/duplexagent/ability/remote_a2a_tool_executor.rs:169',
    summary: '主调用链第 13 步：Host 委派 rail 捕获 media-agent ToolCall，走 A2A 流式执行并产出 ToolMessage。',
    detail: '主调用链第 13 步：\n'
      + '1. HostDelegationRail（remote_agent_delegation_rail.rs）捕获远端 ToolCall，写 in-flight / delegation 状态；\n'
      + '2. execute_remote_a2a_streaming（remote_a2a_tool_executor.rs:169）：A2A 流式调用远端，产出 ToolMessage / A2A progress。',
    fresh: true,
    request: [
      { name: 'tool_call / session', type: 'ToolCall 与会话上下文', required: true, desc: '远端工具调用' },
    ],
    response: [
      { name: '—', type: 'ToolMessage / A2A progress', desc: '远端执行结果', typeLinks: { ToolMessage: 'type-tool-message' } },
    ],
  },

  {
    id: 'fn-chain-execute-async-mcp',
    module: '外部接口',
    name: '执行异步 MCP（AsyncMcpTool.maybe_invoke_async_task）',
    method: '函数',
    path: 'crates/openjiuwen-core/src/duplexagent/async_tasks/tool/async_mcp_tool.rs:276',
    summary: '主调用链第 14 步：task 模式分支下创建 MCP task 并 spawn 轮询器。',
    detail: '主调用链第 14 步：\n'
      + 'AsyncMcpTool.maybe_invoke_async_task（invoke_with_kwargs 的 task 分支）：\n'
      + '1. 占位 pending-N 任务 id + McpAsyncTaskContext；\n'
      + '2. bind_delegation_bridge_if_needed 绑定委派桥；\n'
      + '3. 创建 task 并 spawn 轮询器（进度 / 完成经 sink 发布）。',
    fresh: true,
    request: [
      { name: 'arguments / request_meta / kwargs / controller / sink / timeout', type: 'Value, Option<&Value>, AsyncTaskKwargs, Arc<DuplexController>, Option<Arc<dyn McpAsyncTaskResultSink>>, f32', required: true, desc: 'task 模式全参' },
    ],
    response: [
      { name: '—', type: 'Result<Value, BaseError>', desc: '任务创建与首帧结果' },
    ],
  },

  {
    id: 'fn-chain-cancel',
    module: '外部接口',
    name: '显式取消（cancel_remote_task + cancel_task + JoinHandle::abort）',
    method: '函数',
    path: 'jiuwen-va/src-tauri/src/bbp_demo.rs:1410',
    summary: '主调用链第 15 步：依次取消远端 A2A / MCP task，再 abort 本地流任务。',
    detail: '主调用链第 15 步（bbp_demo.rs:1410-1430）：\n'
      + '1. cancel_remote_task：远端 A2A 任务取消；\n'
      + '2. cancel_task(mcp_task_id)（mcp_async_task_operations.rs:18）：MCP 异步任务取消；\n'
      + '3. JoinHandle::abort：本地流任务中止。\n\n'
      + '按"先远端和 MCP、再本地流"的顺序收口。',
    fresh: true,
    request: [
      { name: 'task ids', type: 'A2A / MCP task id', required: true, desc: '待取消的任务标识' },
    ],
    response: [
      { name: '—', type: 'bool / Result / ()', desc: '各层取消结果' },
    ],
  },
{
    id: 'type-a2a-capable-remote-agent',
    module: '外部接口',
    name: 'A2aCapableRemoteAgent（A2A 远端 agent 协议）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/runner/drunner/remoteclient/a2a_capable_remote_agent.rs:33',
    summary: 'A2A 远端 agent trait（register_remote_agent 的元素，jiuwen-va 使用）。',
    detail: 'A2A 远端 agent 协议（remote_agent_registry 的元素，StreamingRemoteAgent 实现）：\n'
      + '远端 DA 的统一协议面（流式调用 / 取消等）。',
    fresh: true,
    request: [],
    response: [],
  },

  {
    id: 'type-agent-card-resolver',
    module: '外部接口',
    name: 'AgentCardResolver（agent 卡解析协议）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/extension/a2a/client/discovery/card/agent_card_resolver.rs:19',
    summary: 'agent 卡解析 trait：按 agent 名解析 AgentCard（jiuwen-va 使用）。',
    detail: 'agent 卡解析协议（WellKnownAgentCardResolver 实现）：\n'
      + 'get_agent_card(agent_name)：按名解析远端 agent 卡（JSON 字符串）。',
    fresh: true,
    request: [],
    response: [],
    methods: [
      { name: 'get_agent_card(agent_name)', params: '&str', returns: 'Result<String, BaseError>', desc: '解析 agent 卡（async）' },
    ],
  },

  {
    id: 'type-well-known-agent-card-resolver',
    module: '外部接口',
    name: 'WellKnownAgentCardResolver（Well-Known 卡解析器）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/extension/a2a/client/discovery/card/well_known_agent_card_resolver.rs:33',
    summary: 'A2A Well-Known URI 卡解析器：base_url + 卡路径 + 认证 + TLS（jiuwen-va 使用）。',
    detail: 'A2A Well-Known URI 卡解析器（AgentCardResolver 实现，jiuwen-va 发现远端用）：\n'
      + '1. base_url：远端 Well-Known 基地址；agent_card_path：卡路径（可选）；\n'
      + '2. auth_headers：认证头；verify_ssl / ssl_cert：TLS 校验与 CA。\n\n'
      + '构造：well_known(base_url) / builder()。',
    fresh: true,
    request: [],
    response: [],
    fields: [
      { name: 'base_url', type: 'String', desc: 'Well-Known 基地址' },
      { name: 'agent_card_path', type: 'Option<String>', desc: '卡路径（可选）' },
      { name: 'auth_headers', type: 'Option<serde_json::Value>', desc: '认证头' },
      { name: 'verify_ssl / ssl_cert', type: 'bool / Option<String>', desc: 'TLS 校验与 CA' },
    ],
    methods: [
      { name: 'well_known(base_url)', params: 'impl Into<String>', returns: 'Self', desc: 'Well-Known 解析器构造' },
    ],
  },

  {
    id: 'type-rust-a2a-executor',
    module: '内部类',
    name: 'RustA2aExecutor（A2A 执行器）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/extension/a2a/server/openjiuwen_a2a_agent_executor.rs:78',
    summary: 'A2A server 侧执行器：JSON-RPC 分发 + 每请求上下文 + settle 规则。',
    detail: 'A2A server 侧执行器（serve_with_listener 的执行面）：\n'
      + '1. JSON-RPC 方法分发（message/send 与 task 族）；\n'
      + '2. 每请求上下文（buildRequestContext）；\n'
      + '3. settle 规则（answer / input_required / progress 等终态判定）。',
    fresh: true,
    request: [],
    response: [],
  },

  {
    id: 'type-host-delegation-rail',
    module: '内部类',
    name: 'HostDelegationRail（Host 委派 rail）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/duplexagent/delegation/remote_agent_delegation_rail.rs:105',
    summary: 'Host 侧标准 rail（priority 22）：捕获远端 ToolCall，写 in-flight / delegation 状态。',
    detail: 'Host 侧标准 rail（单元结构体，AgentRail 实现，configure 时由 DuplexDelegationRails 自动注册）：\n'
      + 'before_tool_call：解析远端工具调用，写入 in-flight / delegation 状态（供进度发布与 place-holder 判定）。',
    fresh: true,
    request: [],
    response: [],
  },

  {
    id: 'type-streaming-remote-agent',
    module: '外部接口',
    name: 'StreamingRemoteAgent（流式远端 agent）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/runner/drunner/remoteclient/streaming_remote_agent.rs:59',
    summary: '流式远端 agent（A2aCapableRemoteAgent 实现）：A2aRemoteClient 的流式包装。',
    detail: '流式远端 agent（A2aCapableRemoteAgent 实现，主调用链第 10 步包装产物）：\n'
      + '包装 A2aRemoteClient 提供流式远端调用面（register_remote_agent 注册的类型）。',
    fresh: true,
    request: [],
    response: [],
  },
{
    id: 'type-a2a-remote-client',
    module: '外部接口',
    name: 'A2aRemoteClient（A2A 远端 client）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/runner/drunner/remoteclient/mod.rs:420',
    summary: 'A2A 远端 client（jiuwen-va 使用）：远端 DA 的建连与调用面。',
    detail: 'A2A 远端 client（StreamingRemoteAgent 的底层，jiuwen-va 直接使用）：\n'
      + '远端 DA 的建连与调用面（A2A JSON-RPC / 流式）。',
    fresh: true,
    request: [],
    response: [],
  },

  {
    id: 'fn-a2a-register-duplex-agent',
    module: '外部接口',
    name: 'register_duplex_react_agent()（A2A agent 注册）',
    method: '函数',
    path: 'crates/openjiuwen-core/src/extension/a2a/server/registry/agent_registry.rs:72',
    summary: '把 DuplexReActAgent 登记进 A2A server registry（发布 Media A2A 的第一步）。',
    detail: 'A2A agent 注册函数（主调用链第 9 步，jiuwen-va 直接调用）：\n'
      + '按 id 把 Arc<DuplexReActAgent> 登记进 A2A registry；remove_duplex_react_agent 对应注销。',
    fresh: true,
    request: [
      { name: 'id / agent', type: '&str, Arc<DuplexReActAgent>', required: true, desc: 'A2A 注册 id 与 agent' },
    ],
    response: [],
  },

  {
    id: 'fn-a2a-serve-with-listener',
    module: '外部接口',
    name: 'serve_with_listener()（A2A 服务发布）',
    method: '函数',
    path: 'crates/openjiuwen-core/src/extension/a2a/server/lf_axum_server.rs:109',
    summary: '以 Axum 起 A2A HTTP 服务（JSON-RPC 端点 + 可选健康检查，jiuwen-va 直接调用）。',
    detail: 'A2A 服务发布函数（主调用链第 9 步，jiuwen-va 直接调用）：\n'
      + 'serve_with_listener(card, executor, listener, shutdown, health_json)：\n'
      + '1. 挂载 A2A JSON-RPC 端点（message/send 与 task 族）；\n'
      + '2. health_json 为 Some 时挂健康检查路由；\n'
      + '3. Tokio/Axum 替代 Spring 宿主。',
    fresh: true,
    request: [
      { name: 'card / executor / listener / shutdown / health_json', type: 'AgentCard, AgentExecutor, Listener, Shutdown, Option<Value>', required: true, desc: '服务配置' },
    ],
    response: [
      { name: '—', type: 'Result<..., BaseError>', desc: '服务启动结果' },
    ],
  },

  {
    id: 'type-duplex-delegation-rails',
    module: '内部类',
    name: 'DuplexDelegationRails（标准委派 rail 捆绑）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/duplexagent/duplex_delegation_rails.rs:51',
    summary: '内置标准 rail 捆绑：HostDelegationRail / InFlightLocalToolInterruptRail / BackgroundHistoryRail / McpInputRespRail / TaskScopedModelFilterRail。',
    detail: '内置标准 rail 捆绑（单元结构体，configure_with_config 时按 RailRole 自动应用）：\n'
      + '1. HostDelegationRail：Host 远端委派；\n'
      + '2. InFlightLocalToolInterruptRail：Worker 旧本地工具中断 / supersede；\n'
      + '3. BackgroundHistoryRail：Worker 后台完成轮历史合并（WorkerBgHistory 模式）；\n'
      + '4. McpInputRespRail：MCP input response / resume（System 开启，Media 关闭）；\n'
      + '5. TaskScopedModelFilterRail：并发 task scope 模型上下文隔离。',
    fresh: true,
    detailLinks: { InFlightLocalToolInterruptRail: 'type-in-flight-local-tool-interrupt-rail', BackgroundHistoryRail: 'type-background-history-rail', McpInputRespRail: 'type-mcp-input-resp-rail', TaskScopedModelFilterRail: 'type-task-scoped-model-filter-rail',  },
    request: [],
    response: [],
    defs: [
      {
        name: 'WorkerBgHistory',
        path: 'duplexagent/duplex_delegation_rails.rs',
        desc: '后台历史合并模式枚举：Isolated（不合并）/ FullSession（合并完整共享会话历史）等。',
        code: 'pub enum WorkerBgHistory { Isolated, /* FullSession, ... */ }',
      },
    ],
  },
{
    id: 'type-in-flight-local-tool-interrupt-rail',
    module: '内部类',
    name: 'InFlightLocalToolInterruptRail（in-flight 本地工具中断 rail）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/duplexagent/delegation/in_flight_local_tool_interrupt_rail.rs:32',
    summary: 'Worker 侧标准 rail：新请求对旧本地工具的中断 / supersede。',
    detail: 'Worker 侧标准 rail（单元结构体，AgentRail 实现，DuplexDelegationRails 自动注册）：\n'
      + '新请求到达时中断 / supersede 旧的本地工具调用。',
    fresh: true,
    request: [],
    response: [],
  },

  {
    id: 'type-background-history-rail',
    module: '内部类',
    name: 'BackgroundHistoryRail（后台历史合并 rail）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/duplexagent/react/background_history_rail.rs:47',
    summary: 'Worker 侧标准 rail：后台完成轮历史合并（BackgroundHistoryMode + 上下文引擎）。',
    detail: 'Worker 侧标准 rail（DuplexDelegationRails 自动注册）：\n'
      + '1. mode：历史合并模式；\n'
      + '2. context_engine：上下文引擎（合并共享会话历史）。',
    fresh: true,
    request: [],
    response: [],
    fields: [
      { name: 'mode', type: 'BackgroundHistoryMode', desc: '历史合并模式' },
      { name: 'context_engine', type: 'Arc<Mutex<ContextEngine>>', desc: '上下文引擎', typeLinks: { ContextEngine: 'type-context-engine' } },
    ],
  },

  {
    id: 'type-mcp-input-resp-rail',
    module: '内部类',
    name: 'McpInputRespRail（MCP input response rail）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/duplexagent/async_tasks/rails/mcp_input_resp_rail.rs:40',
    summary: 'MCP input response / resume 处理 rail（System 开启，Media 关闭）。',
    detail: 'MCP input response / resume 处理 rail（单元结构体，DuplexDelegationRails 按配置注册）：\n'
      + '处理 MCP 任务挂起后的用户补充输入（resume Path C）。',
    fresh: true,
    request: [],
    response: [],
  },

  {
    id: 'type-task-scoped-model-filter-rail',
    module: '内部类',
    name: 'TaskScopedModelFilterRail（task scope 模型过滤 rail）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/duplexagent/react/task_scoped_model_filter_rail.rs:31',
    summary: '并发 task scope 模型上下文隔离 rail。',
    detail: '并发 task scope 模型上下文隔离 rail（单元结构体，DuplexDelegationRails 自动注册）：\n'
      + '隔离并发 task scope 的模型上下文（各任务互不串扰）。',
    fresh: true,
    request: [],
    response: [],
  },
{
    id: 'fn-a2a-build-card-from-json',
    module: '外部接口',
    name: 'build_card_from_json()（A2A 卡构建）',
    method: '函数',
    path: 'crates/openjiuwen-core/src/extension/a2a/server/a2a_agent_card_builder.rs:29',
    summary: '把 JSON 解析为 AgentCard（A2A server 侧的卡构建入口）。',
    detail: 'A2A server 侧卡构建函数：\n'
      + '把远端 / 配置 JSON 解析为 AgentCard（serve_with_listener 的卡参数来源之一）。',
    fresh: true,
    request: [
      { name: 'json', type: '&serde_json::Value', required: true, desc: 'agent 卡 JSON' },
    ],
    response: [
      { name: 'card', type: 'Result<AgentCard, BaseError>', desc: '解析出的身份卡', typeLinks: { AgentCard: 'type-agent-card' } },
    ],
  },

  {
    id: 'type-a2a-request-context',
    module: '外部数据结构',
    name: 'A2aRequestContext（A2A 请求上下文）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/extension/a2a/server/a2a_request_context.rs:24',
    summary: 'A2A 每请求上下文：task_id + session_id + metadata + HTTP 头。',
    detail: 'A2A 每请求上下文（RustA2aExecutor 的 buildRequestContext 产物）：\n'
      + '1. task_id / session_id：任务与会话标识；\n'
      + '2. metadata：请求元数据；http_headers：HTTP 头。',
    fresh: true,
    request: [],
    response: [],
    fields: [
      { name: 'task_id / session_id', type: 'String', desc: '任务 / 会话标识' },
      { name: 'metadata', type: 'Map<String, Value>', desc: '请求元数据' },
      { name: 'http_headers', type: 'HashMap<String, String>', desc: 'HTTP 头' },
    ],
  },

  {
    id: 'type-a2a-task-execution-registry',
    module: '内部类',
    name: 'A2aTaskExecutionRegistry（A2A 任务执行注册表）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/extension/a2a/server/a2a_task_execution_registry.rs:21',
    summary: 'A2A 任务执行注册表：task_id → AbortHandle（register / unregister / cancel）。',
    detail: 'A2A 任务执行注册表（cancel → abort 已真实接线）：\n'
      + '1. register(task_id, abort)：登记任务中止句柄（RegisteredExecution）；\n'
      + '2. unregister：注销；cancel：按 task_id 中止。',
    fresh: true,
    request: [],
    response: [],
    methods: [
      { name: 'register(task_id, abort)', params: '&str, AbortHandle', returns: 'Option<Arc<RegisteredExecution>>', desc: '登记执行句柄' },
      { name: 'unregister(task_id, execution)', params: '&str, &Arc<RegisteredExecution>', returns: 'bool', desc: '注销' },
      { name: 'cancel(task_id)', params: '&str', returns: 'bool', desc: '中止任务执行' },
    ],
  },
{
    id: 'type-a2a-agent-handler',
    module: '内部类',
    name: 'A2aAgentHandler（A2A agent 处理器协议）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/extension/a2a/server/a2a_agent_handler.rs:31',
    summary: 'A2A 处理器协议：agent 名 / 描述 + invoke / stream（RunnerA2aAgentHandler 实现）。',
    detail: 'A2A 处理器协议（RustA2aExecutor 的底层执行面）：\n'
      + '1. get_agent_name / get_agent_description：发布卡的身份信息；\n'
      + '2. invoke：阻塞式调用（rust 侧驱动流至完成返回终态）；\n'
      + '3. stream：流式调用。',
    fresh: true,
    request: [],
    response: [],
    methods: [
      { name: 'get_agent_name() / get_agent_description()', params: '无', returns: 'String', desc: '发布卡身份' },
      { name: 'invoke(inputs, context)', params: 'Value, &A2aRequestContext', returns: 'Result<Value, BaseError>', desc: '阻塞式调用', paramsLinks: { A2aRequestContext: 'type-a2a-request-context' } },
      { name: 'stream(...)', params: 'Value, &A2aRequestContext', returns: '流', desc: '流式调用' },
    ],
  },

  {
    id: 'type-runner-a2a-agent-handler',
    module: '内部类',
    name: 'RunnerA2aAgentHandler（Runner 驱动的 A2A 处理器）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/extension/a2a/server/runner_a2a_agent_handler.rs:36',
    summary: 'A2aAgentHandler 实现：经 Runner 调度 agent 执行（invoke / stream）。',
    detail: 'A2aAgentHandler 的 Runner 驱动实现：\n'
      + '把 A2A 请求转为 Runner 调度（run_agent / run_agent_streaming），上下文透传 A2aRequestContext。',
    fresh: true,
    request: [],
    response: [],
  },

  {
    id: 'fn-a2a-stream-mapper',
    module: '内部类',
    name: 'A2A 流事件映射（openjiuwen_a2a_agent_executor_mapper）',
    method: '函数',
    path: 'crates/openjiuwen-core/src/extension/a2a/server/stream/openjiuwen_a2a_agent_executor_mapper.rs:40',
    summary: 'ControllerOutputPayload → A2A 流事件的映射函数族（chunk / 事件解析 / llm delta / artifact）。',
    detail: 'A2A 流事件映射函数族：\n'
      + '1. map_controller_chunk：控制器输出块 → A2A 块；\n'
      + '2. parse_agent_stream_event：payload 解析为 AgentStreamEvent；\n'
      + '3. map_agent_stream_event_payload / llm_delta_text：事件载荷映射与 LLM 增量文本；\n'
      + '4. ui_stream_metadata_from_payload / map_react_schema / artifact_update：UI 元数据、schema 与 artifact 更新。',
    fresh: true,
    request: [],
    response: [],
  },
{
    id: 'type-controller-output-payload',
    module: '外部数据结构',
    name: 'ControllerOutputPayload（控制器输出载荷）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/controller/schema/controller_output.rs:7',
    summary: '控制器输出载荷（A2A 流事件映射的输入，jiuwen-va 流处理使用）。',
    detail: '控制器输出载荷（A2A 流事件映射族的输入）：\n'
      + '控制器产出的统一输出载荷（文本 / 工具调用 / 元数据等），map_controller_chunk / parse_agent_stream_event 消费。',
    fresh: true,
    request: [],
    response: [],
  },

  {
    id: 'type-controller-output-chunk',
    module: '外部数据结构',
    name: 'ControllerOutputChunk（控制器输出 chunk）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/controller/schema/controller_output.rs:73',
    summary: '控制器输出 chunk：index + type（controller_output）+ ControllerOutputPayload + last_chunk，经 OutputSchema 流给会话。',
    detail: '控制器输出 chunk（controller_output 流的单块）：\n'
      + '1. index：块序号；type_：线上 key 为 type（恒 controller_output）；controller_payload：强类型载荷（gold 字段名 controllerPayload）；last_chunk：末块标记。\n'
      + '2. 经 to_output_schema 转 OutputSchema 写入会话流；drain_stream_for_answer（McpAsyncTaskContext LLM 续轮）消费。',
    detailLinks: { ControllerOutputPayload: 'type-controller-output-payload' },
    request: [],
    response: [],
    fields: [
      { name: 'index', type: 'u32', desc: '块序号' },
      { name: 'type_', type: 'String', desc: '线上 key "type"（恒 controller_output）' },
      { name: 'controller_payload', type: 'ControllerOutputPayload', link: 'type-controller-output-payload', desc: '强类型载荷' },
      { name: 'last_chunk', type: 'bool', desc: '末块标记（默认 false）' },
    ],
    methods: [
      { name: 'new(index, payload)', params: 'u32, ControllerOutputPayload', paramsLinks: { ControllerOutputPayload: 'type-controller-output-payload' }, returns: 'Self', desc: '构造（type_ 填 CONTROLLER_OUTPUT_TYPE，last_chunk 默认 false）' },
      { name: 'with_last_chunk()', params: '无', returns: 'Self', desc: '标记末块（builder 式，消耗 self）' },
      { name: 'to_output_schema()', params: '无', returns: 'OutputSchema', desc: '转 OutputSchema 写入会话流' },
    ],
  },

  {
    id: 'type-agent-stream-event',
    module: '外部数据结构',
    name: 'AgentStreamEvent（agent 流事件）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/duplexagent/stream/agent_stream_event.rs:19',
    summary: 'agent 流事件（前端流入口的配对事件，llm_output 兜底）。',
    detail: 'agent 流事件（前端流入口的配对事件）：\n'
      + 'duplex 流的前端事件形态（llm_output 兜底之外的结构化事件）。',
    fresh: true,
    request: [],
    response: [],
  },

  {
    id: 'fn-a2a-message-convert',
    module: '内部类',
    name: 'A2A 消息转换工具（server_message_convert_util）',
    method: '函数',
    path: 'crates/openjiuwen-core/src/extension/a2a/server/server_message_convert_util.rs:18',
    summary: 'A2A 消息 → wire map / 输入 / 文本提取的转换函数族。',
    detail: 'A2A server 侧消息转换函数族：\n'
      + '1. message_to_wire_map：消息转 wire map；\n'
      + '2. message_to_inputs：消息 + task_id / context_id 转输入；\n'
      + '3. first_non_blank_text：首个非空文本；is_internal_agent_stream_event_text：内部流事件文本判定。',
    fresh: true,
    request: [],
    response: [],
  },

  {
    id: 'type-a2a-client-config',
    module: '外部数据结构',
    name: 'A2aClientConfig（A2A client 配置）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/extension/a2a/mod.rs:142',
    summary: 'A2A client 配置（远端发现与建连的配置面）。',
    detail: 'A2A client 配置（A2aRemoteClient 建连的配置面）。',
    fresh: true,
    request: [],
    response: [],
  },
{
    id: 'type-agent-stream-event-emitter',
    module: '内部类',
    name: 'AgentStreamEventEmitter（agent 流事件发射器）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/duplexagent/stream/agent_stream_event_emitter.rs:47',
    summary: 'agent 流事件发射器：会话 + reply 绑定 + 文本块 / 工具调用开启状态机。',
    detail: 'agent 流事件发射器（JNI 流回调用绑定）：\n'
      + '1. reply_id → 活动 JNI streamCb 绑定（live drain 不回退）；\n'
      + '2. agent_started / model_call_open / text_block_open：开启状态原子标志；\n'
      + '3. open_tool_calls / open_tool_results / streamed_tool_result_ids：工具调用与结果簿记。',
    fresh: true,
    request: [],
    response: [],
    fields: [
      { name: 'session / reply_id', type: 'Arc<AgentSession> / String', desc: '会话与回复绑定' },
      { name: 'agent_started / model_call_open / text_block_open', type: 'AtomicBool', desc: '开启状态标志' },
      { name: 'open_tool_calls / open_tool_results / streamed_tool_result_ids', type: 'Mutex<HashSet<String>>', desc: '工具调用 / 结果簿记' },
    ],
  },

  {
    id: 'type-a2a-task-store',
    module: '内部类',
    name: 'A2aTaskStore（A2A 任务存储）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/extension/a2a/server/tasks/a2a_task_store.rs:26',
    summary: 'A2A 任务存储工厂：redis(redis_url) 构造 RedisA2aTaskStore。',
    detail: 'A2A 任务存储（tasks 模块）：\n'
      + 'redis(redis_url)：构造 RedisA2aTaskStore（A2A task 持久化）。',
    fresh: true,
    request: [],
    response: [],
    methods: [
      { name: 'redis(redis_url)', params: '&str', returns: 'Result<RedisA2aTaskStore, BaseError>', desc: 'Redis 任务存储构造' },
    ],
  },

  {
    id: 'type-redis-a2a-task-store',
    module: '内部类',
    name: 'RedisA2aTaskStore（Redis A2A 任务存储）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/extension/a2a/server/tasks/redis_a2a_task_store.rs:117',
    summary: 'Redis 后端的 A2A 任务存储实现。',
    detail: 'Redis 后端的 A2A 任务存储（RedisBackend 抽象 + RealRedisBackend 实现）：\n'
      + 'A2A task 的 Redis 持久化。',
    fresh: true,
    request: [],
    response: [],
  },
];
