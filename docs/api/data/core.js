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
        code: 'use std::sync::{Arc, atomic::{AtomicBool, Ordering}};\nuse openjiuwen_core::session::TaskScopedAgentSessionApi;\nuse openjiuwen_core::session::stream::{OutputSchema, StreamMode};\nuse serde_json::json;\n\nlet hook_called = Arc::new(AtomicBool::new(false));\nlet hook_flag = Arc::clone(&hook_called);\nlet session = TaskScopedAgentSessionApi::builder()\n    .session_id("conversation-001")\n    .stream_modes(vec![StreamMode::Output])\n    .attr("deviceId", json!("device-01"))\n    .on_pre_run(Arc::new(move |session, _inputs| {\n        if session.has_attr("deviceId") {\n            hook_flag.store(true, Ordering::SeqCst);\n        }\n    }))\n    .build();\n\nlet mut receiver = session\n    .take_stream_receiver()\n    .expect("receiver can only be taken once");\nsession.bind_stream_task_writer("task-001");\nsession.set_current_task(Some("task-001"));\n\nlet inputs = json!({"query": "查询天气"});\nlet first_pre_run = session.pre_run(Some(&inputs)).await?;\nassert!(first_pre_run);\nassert!(hook_called.load(Ordering::SeqCst));\n\nsession\n    .write_stream(OutputSchema::answer("任务 001 的回答"))\n    .await?;\nsession.clear_current_task();\nsession.unbind_task_writer("task-001");\n\nlet frame = receiver.recv().await.expect("one task frame");\nprintln!("{frame:?}");',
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
    id: 'type-session',
    module: '外部数据结构',
    name: 'Session（基础调用会话结构体）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/session/session.rs:22',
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
    methods: [
      { name: 'new(session_id)', params: 'Option<&str>', returns: 'Self', desc: '创建会话；None 自动生成 Uuid，同时初始化状态、流通道和默认 checkpointer' },
      { name: 'with_agent(session_id, agent_id)', params: 'Option<&str>, &str', returns: 'Self', desc: '创建会话并绑定 Agent id' },
      { name: 'create_agent_session(session_id, agent_id)', params: 'Option<&str>, Option<&str>', returns: 'Session', returnsLinks: { Session: 'type-session' }, desc: '模块级便捷函数：有 agent_id 时调用 with_agent，否则调用 new' },
      { name: 'get_session_id() / agent_id()', params: '无', returns: '&str / Option<&str>', desc: '读取会话 id 与可选 Agent id' },
      { name: 'config() / config_mut()', params: '无', returns: '&Config / &mut Config', returnsLinks: { Config: 'type-config' }, desc: '读取或修改会话配置' },
      { name: 'checkpointer() / set_checkpointer(cp)', params: '无 / Option<SharedCheckpointer>', paramsLinks: { SharedCheckpointer: 'type-shared-checkpointer' }, returns: 'Option<SharedCheckpointer> / ()', returnsLinks: { SharedCheckpointer: 'type-shared-checkpointer' }, desc: '克隆读取共享 checkpointer，或替换/清除当前会话的 checkpointer；设置本身不会触发恢复' },
      { name: 'write_stream(schema)', params: 'OutputSchema', paramsLinks: { OutputSchema: 'type-output-schema' }, returns: 'Result<(), String>', desc: '异步写入实际单 Agent 输出通道；接收端关闭时返回错误' },
      { name: 'take_stream_rx()', params: '&mut self', returns: 'Option<mpsc::Receiver<OutputSchema>>', returnsLinks: { OutputSchema: 'type-output-schema' }, desc: '转移唯一 receiver 的所有权；第二次及以后调用返回 None' },
      { name: 'stream_sender()', params: '无', returns: 'mpsc::Sender<OutputSchema>', returnsLinks: { OutputSchema: 'type-output-schema' }, desc: '克隆并返回发送端，可交给其他异步任务' },
      { name: 'get_state(key) / dump_state()', params: '&str / 无', returns: 'Option<Value> / HashMap<String, Value>', desc: '读取单个全局状态值，或取得全局状态快照' },
    ],
    methodsNote: 'BaseAgent::invoke / stream 接收 Option<Session> 并取得 Session 的所有权；需要继续从外部消费流时，应在移动 Session 前先通过 take_stream_rx 取出 receiver。',
    methodsNoteLinks: { BaseAgent: 'type-base-agent', Session: 'type-session' },
    defsTitle: '实现的接口',
    defs: [
      {
        name: 'SessionApi（最小会话接口 trait）',
        path: 'crates/openjiuwen-core/src/session/session_api.rs:15',
        desc: '面向 ContextEngine、回调、tracer 和 operator 的最小会话协议：会话 id、状态读写、流写入以及当前 operator id。Session 是其一个具体实现；它不是 Session 的父结构体。',
        descLinks: { ContextEngine: 'type-context-engine', Session: 'type-session' },
        code: 'pub trait SessionApi: Send + Sync {\n    fn get_session_id(&self) -> &str;\n    fn get_state(&self, key: &str) -> Option<Value>;\n    fn update_state(&self, state: &HashMap<String, Value>) -> Result<(), BaseError>;\n    // write_stream / current_operator_id 有默认实现\n}',
      },
      {
        name: 'CheckpointSession 实现关系',
        path: 'crates/openjiuwen-core/src/session/session.rs:39',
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
    path: 'crates/openjiuwen-core/src/session/agent_session.rs:349',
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
        code: 'use std::collections::HashMap;\nuse std::sync::Arc;\nuse openjiuwen_core::session::agent_session::{AgentCard, AgentSessionApi};\nuse openjiuwen_core::session::checkpointer::SessionSnapshot;\nuse openjiuwen_core::session::stream::{OutputSchema, StreamMode};\nuse serde_json::json;\n\nlet envs = HashMap::from([(\n    "region".to_string(),\n    json!("cn-east"),\n)]);\nlet session = AgentSessionApi::with_envs_card_modes(\n    Some("conversation-001"),\n    Some(&envs),\n    AgentCard::Opaque(json!({\n        "id": "weather-agent",\n        "name": "Weather Agent"\n    })),\n    Some(vec![StreamMode::Output, StreamMode::Trace]),\n);\n\nlet mut receiver = session\n    .take_stream_receiver()\n    .expect("receiver can only be taken once");\nlet inputs = json!({"query": "查询天气"});\nassert!(session.pre_run(Some(&inputs)).await?);\nassert!(!session.pre_run(Some(&inputs)).await?);\n\nsession\n    .write_stream(OutputSchema::answer("上海明天有雨"))\n    .await?;\n\nlet snapshot_builder: Arc<dyn Fn() -> SessionSnapshot + Send + Sync> =\n    Arc::new(|| SessionSnapshot::from_messages(&[]));\nassert!(session.post_run(Arc::clone(&snapshot_builder)).await?);\nassert!(!session.post_run(snapshot_builder).await?);\n\nwhile let Some(frame) = receiver.recv().await {\n    println!("{frame:?}");\n}',
      },
    ],
  },

  {
    id: 'type-context-engine',
    module: '外部接口',
    name: 'ContextEngine（上下文引擎）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/context_engine/engine.rs:162',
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
        path: 'crates/openjiuwen-core/src/context_engine/engine.rs:118',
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
{
    id: 'type-tool-call',
    module: '外部数据结构',
    name: 'ToolCall（工具调用）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/foundation/llm/tool_call.rs:5',
    summary: '模型产出的工具调用：id + type（"function"）+ name + arguments（JSON 字符串）。',
    highlight: true,
    top: true,
    detail: '模型产出的工具调用（BaseMessage 批里的工具调用元素）：\n'
      + '1. type_：JSON key 为 "type"（OpenAI 约定），缺省 "function"；\n'
      + '2. name / arguments 缺省空（缺失 key 不使整批反序列化失败）；\n'
      + '3. index：批次内序号。\n\n'
      + 'matcher 产出的 tool_calls 与 rail 的 ToolCallInputs 都基于本类型。',
    request: [],
    response: [],
    fields: [
      { name: 'id', type: 'Option<String>', desc: '调用 id：模型/供应商为这次 tool_call 分配的唯一标识（call_xxx 形态）——跨消息对账键：tool_call 帧与 tool_result 帧携带同一个 tc_id（react_agent.rs:749/763），模型侧 ToolMessage 靠 tool_call_id 把结果对回对应调用；流式 delta 中 id 随 index 归槽；本地构造/部分 API 无 id 时为 None（按位置兜底）', descLinks: { ToolCall: 'type-tool-call' } },
      { name: 'type_', type: 'String', desc: '类型（JSON key "type"，缺省 "function"）' },
      { name: 'name', type: 'String', desc: '工具名' },
      { name: 'arguments', type: 'String', desc: '参数 JSON 字符串' },
      { name: 'index', type: 'Option<u32>', desc: '批次内序号：本次 LLM 输出里第几个 tool_call（0 起）——流式场景的归槽键：OpenAI 兼容流把同一个 tool_call 的 name/id/arguments 拆成多片 delta、每片带同一 index，AssistantMessageChunk.add 按 index 把碎片并进对应槽；非全局唯一 id（那个是 id 字段）', descLinks: { AssistantMessageChunk: 'type-assistant-message-chunk' } },
    ],
  },

  {
    id: 'type-agent-callback-context',
    module: '外部数据结构',
    name: 'AgentCallbackContext（rail 回调上下文）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/single_agent/rail/mod.rs:294',
    summary: 'rail hook 回调上下文：agent / event / inputs / session / extra / 重试与 force-finish 请求。',
    detailLinks: { AgentRail: 'type-agent-rail', ModelCall: 'type-model-call-inputs', ToolCall: 'type-tool-call', AgentCallbackEvent: 'type-agent-callback-event' },
    detail: 'rail hook 回调上下文（AgentRail hook 的入参）：\n'
      + '1. inputs：当前事件的输入数据（Invoke / ModelCall / ToolCall 输入，serde Value 序列化）；\n'
      + '2. session / context：会话与模型上下文引用；\n'
      + '3. extra：跨 rail 通信 map；\n'
      + '4. retry_request / force_finish_request：待处理的重试与 force-finish 请求（request_retry / request_force_finish 写入，consume_* 消费）；\n'
      + '5. steering：可绑定的转向队列。',
    request: [],
    response: [],
    fields: [
      { name: 'agent', type: 'Option<&AgentRef>', typeLinks: { AgentRef: 'type-agent-ref' }, desc: 'agent 引用' },
      { name: 'event', type: 'Option<AgentCallbackEvent>', typeLinks: { AgentCallbackEvent: 'type-agent-callback-event' }, desc: '回调事件' },
      { name: 'inputs', type: 'serde_json::Value', desc: '当前事件输入数据' },
      { name: 'session', type: 'Option<&dyn SessionRef>', typeLinks: { SessionRef: 'type-session-ref' }, desc: '会话引用' },
      { name: 'context', type: 'Option<&dyn ModelContextRef>', typeLinks: { ModelContextRef: 'type-model-context-ref' }, desc: '模型上下文引用' },
      { name: 'extra', type: 'HashMap<String, serde_json::Value>', desc: '跨 rail 通信 map' },
      { name: 'retry_request / force_finish_request', type: 'Option<RetryRequest> / Option<ForceFinishRequest>', typeLinks: { RetryRequest: 'type-retry-request', ForceFinishRequest: 'type-force-finish-request' }, desc: '待处理的重试 / force-finish 请求' },
      { name: 'steering', type: 'Option<&dyn SteeringQueue>', typeLinks: { SteeringQueue: 'type-steering-queue' }, desc: '转向队列（bind_steering_queue 绑定）' },
      { name: 'config', type: 'Option<serde_json::Value>', desc: '配置（JSON 透传）' },
      { name: 'exception', type: 'Option<String>', desc: '当前异常消息（模型异常路径写入）' },
      { name: 'retry_attempt', type: 'u32', desc: '重试次数（每次 BeforeModelCall 轮循环累加）' },
    ],
    methodsTitle: '主要方法',
    methods: [
      { name: 'new()', params: '无', returns: 'Self', desc: '默认构造（inputs 为 Value::Null，镜像 Java @Builder 默认）' },
      { name: 'set_event(event)', params: 'AgentCallbackEvent', paramsLinks: { AgentCallbackEvent: 'type-agent-callback-event' }, returns: '()', desc: '设置当前事件' },
      { name: 'fire(event, firer)', params: 'AgentCallbackEvent, Option<&dyn AgentCallbackFirer>', paramsLinks: { AgentCallbackEvent: 'type-agent-callback-event' }, returns: '()', desc: '（async）触发该事件的全部注册回调：先 set_event 再委托 agent 的 firer（逐 rail await）——镜像 Java fire' },
      { name: 'request_retry(delay_seconds)', params: 'f64', returns: '()', desc: '请求外层 rail 方法再重试一次（delay 截断到 ≥0）' },
      { name: 'consume_retry_request()', params: '无', returns: 'Option<RetryRequest>', returnsLinks: { RetryRequest: 'type-retry-request' }, desc: '读并清空待处理重试请求（take）' },
      { name: 'request_force_finish(result)', params: 'serde_json::Value', returns: '()', desc: '请求外层 agent 循环立即终止并返回该结果' },
      { name: 'consume_force_finish()', params: '无', returns: 'Option<ForceFinishRequest>', returnsLinks: { ForceFinishRequest: 'type-force-finish-request' }, desc: '读并清空 force-finish 请求' },
      { name: 'has_force_finish_request()', params: '无', returns: 'bool', desc: '是否有待处理 force-finish' },
      { name: 'bind_steering_queue(queue)', params: 'Option<&dyn SteeringQueue>', paramsLinks: { SteeringQueue: 'type-steering-queue' }, returns: '()', desc: '绑定转向队列（None 清除）' },
      { name: 'push_steering(message)', params: '&str', returns: '()', desc: '向绑定队列推一条转向指令（未绑定 no-op）' },
      { name: 'drain_steering()', params: '无', returns: 'Vec<String>', desc: '取走全部待处理转向指令（未绑定返回空）' },
      { name: 'has_steering_queue()', params: '无', returns: 'bool', desc: '是否绑定转向队列' },
      { name: 'lifecycle(before, after, firer, body)', params: 'AgentCallbackEvent, AgentCallbackEvent, Option<&dyn AgentCallbackFirer>, F', paramsLinks: { AgentCallbackEvent: 'type-agent-callback-event' }, returns: 'T', desc: '（async，泛型）before/after 生命周期包裹：进入发 before → 跑 body → finally 恒发 after；保存并恢复 inputs 使内部覆写不影响 after——镜像 Java lifecycle' },
    ],
  },

  {
    id: 'type-tool-message',
    module: '内部数据结构',
    name: 'ToolMessage（工具结果消息）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/foundation/llm/message.rs:232',
    summary: '工具执行结果消息：role（"tool"）+ content + tool_call_id + 可选 name / metadata。',
    highlight: true,
    top: 4,
    detail: '工具执行结果消息（role=\"tool\" 形态的独立结构体，与 BaseMessage 是兄弟类型、不是其元素）：\n'
      + '1. role 缺省 "tool"；tool_call_id 关联对应 ToolCall；\n'
      + '2. content 为任意 JSON（文本 / 结构化结果）；\n'
      + '3. name / metadata 可选（缺省不序列化）。\n\n'
      + '构造：new(tool_call_id, content)（文本结果）；duplex 适配器构建工具消息也用它。\n\n'
      + '与 BaseMessage 的关系（形状对应）：ToolMessage 序列化后等价于一条 role=\"tool\" 的 BaseMessage——tool_to_base（message_handler_utils.rs:310）显式做这个转换：tool_call_id 必填进 Some、tool_calls/reasoning_content 置 None。',
    detailLinks: { BaseMessage: 'type-base-message', ToolCall: 'type-tool-call' },
    request: [],
    response: [],
    fields: [
      { name: 'role', type: 'String', desc: '角色（缺省 "tool"）' },
      { name: 'content', type: 'serde_json::Value', desc: '工具结果内容' },
      { name: 'tool_call_id', type: 'String', desc: '关联的 ToolCall id', descLinks: { ToolCall: 'type-tool-call' } },
      { name: 'name', type: 'Option<String>', desc: '工具名（可选）' },
      { name: 'metadata', type: 'Option<serde_json::Value>', desc: '附加元数据（可选）' },
    ],
    methods: [
      { name: 'new(tool_call_id, content)', params: '&str, &str', returns: 'Self', desc: '文本结果构造' },
    ],
    examplesTitle: '示例',
    examples: [
      {
        text: '全字段示例：tool_call_id 关联模型产出的工具调用（与 AssistantMessage.tool_calls 里的 id 对账）；content 为结构化 JSON（不限于文本）；name 与 metadata 可选。与 tool_to_base 转换对照：序列化后等价于一条 role="tool" 的 BaseMessage。',
        links: { AssistantMessage: 'type-assistant-message', BaseMessage: 'type-base-message' },
        code: 'let tool_message = ToolMessage {\n    role: "tool".to_string(),\n    content: serde_json::json!({\n        "output": "任务已提交后台执行",\n        "result_type": "answer",\n        "_meta": { "mcp_task_id": "task-media-42" }\n    }),\n    tool_call_id: "call_abc123".to_string(),\n    name: Some("uiagent_action".to_string()),\n    metadata: Some(serde_json::json!({ "source": "mcp-async-task" })),\n};\n\n// 序列化（线缆形态）：\n// {"role":"tool","content":{...},"tool_call_id":"call_abc123",\n//  "name":"uiagent_action","metadata":{"source":"mcp-async-task"}}\n\n// 转 BaseMessage（tool_to_base 语义）：tool_call_id 进 Some、\n// tool_calls / reasoning_content 置 None',
      },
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
    summary: '上下文处理器的可序列化安装声明：用类型名选择工厂，用 JSON 配置创建并附加运行时处理器实例。',
    detail: 'ProcessorSpec 是“处理器类型名 + 创建配置”的声明，不是 ContextProcessor 实例，也不会自行处理消息。它把可跨 JSON/JNI 边界传递的配置与 Rust 运行时 trait object 分开：ReActAgentConfig 或 ReactRuntimeConfig 保存 Vec<ProcessorSpec>，ContextEngine 在新建 ModelContext 时才把每个 spec 解析为具体处理器。\n\n'
      + '安装链路：\n'
      + '1. ContextEngine::new 幂等注册内置处理器工厂；也可用 register_processor(type, factory) 注册或覆盖自定义工厂；\n'
      + '2. set_processor_specs(specs) 按 Vec 顺序保存声明，不立即实例化；\n'
      + '3. fresh_context 调用 build_processors，根据 processor_type 从进程级工厂表找到 ProcessorFactory，并把 config 的 clone 交给它；\n'
      + '4. 工厂返回 Box<dyn ContextProcessor>，引擎包装成 Arc<tokio::sync::Mutex<_>> 后调用 ModelContext.set_processors；\n'
      + '5. 不同 fresh ModelContext 得到不同处理器实例；同一 ModelContext 的 clone 共享这些 Arc，因此共享处理器内部状态。\n\n'
      + '运行时影响点：add_message/add_messages 在真正追加前依次执行 trigger_add_messages → on_add_messages；get_context_window 在初始窗口切片后依次执行 trigger_get_context_window → on_get_context_window；compress_context 主动选择压缩类处理器，以空 batch 直接调用 on_add_messages。处理器顺序与 specs 顺序一致，后一个处理器看到前一个处理器返回的消息或窗口。\n\n'
      + 'fresh 限制：set_processor_specs 只影响随后 fresh 创建的上下文。create_context 命中已有 session key 时只返回原上下文 clone，不会重新安装；recover_context 命中内存上下文时也保留原处理器。新 session key、新 ContextEngine，或清除内存上下文后重建，才会按当前 specs 安装；若随后从 checkpoint 恢复消息，仍然是“新处理器实例 + 恢复的旧消息”。\n\n'
      + '容错与覆盖：processor_type 未注册时，该 spec 记录警告并被跳过，其他 spec 继续安装。register_processor 的同名注册覆盖旧工厂；内置注册只补齐尚未注册的类型，不覆盖宿主实现。内置工厂无法反序列化 config 时会静默采用对应 Config::default；若处理器构造校验仍失败，则记录警告并再次用默认配置构造。',
    detailLinks: {
      ReActAgentConfig: 'type-react-agent-config',
      ReactRuntimeConfig: 'type-react-runtime-config',
      ContextEngine: 'type-context-engine',
      ModelContext: 'type-model-context',
      ProcessorFactory: { id: 'type-processor-spec', def: 'ProcessorFactory（处理器工厂）' },
      '内置处理器': { id: 'type-context-engine', def: '内置处理器类型' },
      register_processor: { id: 'type-context-engine', method: 'register_processor(type, factory) / has_processor(type)' },
      set_processor_specs: { id: 'type-context-engine', method: 'set_processor_specs(specs)' },
      create_context: { id: 'type-context-engine', method: 'create_context(session_id)' },
      recover_context: { id: 'type-context-engine', method: 'recover_context(session)' },
      add_messages: { id: 'type-model-context', method: 'add_messages(messages)' },
      get_context_window: 'fn-model-context-get-context-window',
      compress_context: { id: 'type-model-context', method: 'compress_context(processor_types, kwargs)' },
      checkpoint: 'type-shared-checkpointer',
    },
    reviewed: true,
    request: [],
    response: [],
    fields: [
      { name: 'processor_type', type: 'String', desc: '处理器工厂注册键，必须与 register_processor 使用的名称完全一致；反序列化兼容 processor_type 和 processorType，序列化输出 processor_type' },
      { name: 'config', type: 'serde_json::Value', desc: '交给对应 ProcessorFactory 的配置 JSON；字段缺失时默认为 Null，内置工厂再尝试反序列化为各自 Config 类型' },
    ],
    methods: [
      { name: 'new(processor_type, config)', params: 'impl Into<String>, serde_json::Value', returns: 'Self', desc: '按给定类型名和 JSON 原样构造声明，不检查类型是否已注册，也不校验具体配置' },
      { name: 'default()', params: '无', returns: 'Self', desc: '派生默认值：processor_type 为空字符串、config 为 Null；通常不能直接作为有效 spec 使用' },
    ],
    methodsNote: 'ProcessorSpec 的 Clone/PartialEq 只比较声明数据；处理器实例及其运行状态不在 spec 中。修改原 Vec 或原 JSON 不会改变已经由工厂创建并安装到 ModelContext 的实例。',
    methodsNoteLinks: { ModelContext: 'type-model-context' },
    defsTitle: '解析与执行关系',
    defs: [
      {
        name: 'ProcessorFactory（处理器工厂）',
        path: 'crates/openjiuwen-core/src/context_engine/engine.rs:33',
        desc: '进程级工厂表的值类型。工厂接收 spec.config 的所有权副本，返回一个新的 ContextProcessor trait object。',
        descLinks: { ProcessorSpec: 'type-processor-spec' },
        code: 'pub type ProcessorFactory = Arc<\n    dyn Fn(serde_json::Value)\n        -> Box<dyn ContextProcessor + Send>\n        + Send\n        + Sync\n>;',
      },
      {
        name: '从声明到运行时实例',
        path: 'crates/openjiuwen-core/src/context_engine/engine.rs:184',
        desc: '声明保存在 ContextEngine，只有 fresh_context 才解析；安装后的 SharedProcessor 由 ModelContext 的异步处理管线调用。',
        descLinks: { ContextEngine: 'type-context-engine', ModelContext: 'type-model-context' },
        code: 'Vec<ProcessorSpec>\n  → ContextEngine::set_processor_specs\n  → fresh_context / build_processors\n  → PROCESSOR_FACTORY_MAP[processor_type](config)\n  → Arc<Mutex<Box<dyn ContextProcessor>>>\n  → ModelContext.processors',
      },
      {
        name: '三个影响阶段',
        path: 'crates/openjiuwen-core/src/context_engine/context.rs:120',
        desc: '自动加入消息、自动构造窗口和主动压缩三条路径；是否介入及如何修改由具体 ContextProcessor 决定。',
        descLinks: { get_context_window: 'fn-model-context-get-context-window', ModelContext: 'type-model-context' },
        code: 'add_message(s)      → trigger_add_messages → on_add_messages\nget_context_window → trigger_get_context_window → on_get_context_window\ncompress_context    → 选压缩处理器 → on_add_messages(empty batch)',
      },
    ],
    examples: [
      {
        text: '纯 Rust 配置：空对象表示使用 MicroCompactProcessorConfig 的 serde/default 值。spec 必须在对应 session 第一次创建上下文之前设置。',
        links: { ContextEngine: 'type-context-engine', ModelContext: 'type-model-context' },
        code: 'use serde_json::json;\n\nlet specs = vec![ProcessorSpec::new(\n    "MicroCompactProcessor",\n    json!({}),\n)];\n\nlet mut engine = ContextEngine::new(ContextEngineConfig::default());\nengine.set_processor_specs(specs);\n\n// 第一次使用 session-1：创建处理器实例并安装到新 ModelContext。\nlet context = engine.create_context("session-1");\nassert_eq!(context.processors().len(), 1);',
      },
      {
        text: 'JSON/JNI 输入同时兼容 Java 风格 processorType 和 Rust 风格 processor_type；Rust 再序列化时使用 processor_type。',
        code: '// Java/JNI 常见输入\n{\n  "processorType": "ToolResultBudgetProcessor",\n  "config": {}\n}\n\n// Rust serde 输出\n{\n  "processor_type": "ToolResultBudgetProcessor",\n  "config": {}\n}',
      },
      {
        text: '已有上下文不会追溯更新。B 会安装新 specs，A 仍持有第一次创建时的处理器集合。',
        code: 'let a = engine.create_context("A");\nengine.set_processor_specs(new_specs);\n\nlet a_again = engine.create_context("A"); // 原处理器的 clone\nlet b = engine.create_context("B");       // 按 new_specs fresh 创建',
      },
    ],
    java: {
      name: 'ContextEngine.ProcessorSpec（record）',
      location: 'Java ContextEngine.createContext 的 processors 参数；经 JniContextEngine 序列化传给 Rust',
      def: 'crates/openjiuwen-jni/java/com/openjiuwen/core/context/ContextEngine.java:152',
      note: 'Java 字段名为 processorType/config；Rust 用 serde alias 接收 processorType，并以 processor_type 作为本地序列化字段名。两侧都把 config 作为开放结构，由对应处理器工厂解释。',
    },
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
    request: [],
    response: [],
  },

  {
    id: 'type-model-context',
    module: '内部类',
    name: 'ModelContext（模型上下文）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/context_engine/context.rs:43',
    summary: '单个上下文 key 的模型工作记忆：保存消息/工具，运行处理器，并构造受轮次、消息数和压缩策略约束的 ContextWindow。',
    detail: 'ModelContext 是 ContextEngine.contexts 中的单个可变工作上下文。它保存 user / assistant / tool 消息、当前工具、处理器及 offload 数据；它不是模型客户端，也不负责 session 流、Task 调度或 checkpoint 生命周期。\n\n'
      + '加入消息：add_message / add_messages 先按注册顺序执行处理器的 on_add_messages，再追加处理后的 batch；超过 ContextEngineConfig.max_context_message_num 时从最旧消息开始删除。set_messages 则整批替换并绕过该上限，供快照恢复使用。\n\n'
      + '构造窗口：get_context_window 依次校验 window_size/dialogue_round、加入 system 消息和可选 reload 提示、先按最近对话轮次再按消息预算切片、执行 on_get_context_window 处理器、移除没有前置 assistant tool_call 的开头 tool 消息，最后生成 ContextStats。ContextWindow 才是本次实际交给 Model 的内容，不等于 message_buffer 中的全部历史。\n\n'
      + '压缩与卸载：compress_context 只选择压缩类处理器主动执行；offload 处理器可把原消息保存到 offload_buffer，并在上下文中留下 handle 标记。启用 reload 时窗口会附加 reload_original_context_messages 的调用提示；ModelContext 本身只提供按 handle 读取的方法，不负责注册该工具。\n\n'
      + '克隆语义：消息、工具及 offload_buffer 被复制，处理器使用 Arc<tokio::sync::Mutex<_>> 共享状态。ContextEngine 返回 clone 后，ReactLoop 可在不长期持有引擎锁的情况下调用模型/工具，但结束时必须 update_context 写回消息。context_id 缺省为 default_context_id；当前原生 ContextEngine 实际按一个字符串 key 管理上下文，多 context 注册维度主要位于 JNI 桥。',
    detailLinks: {
      ContextEngine: 'type-context-engine',
      ContextEngineConfig: 'type-context-engine-config',
      ContextWindow: { id: 'type-model-context', def: 'ContextWindow（模型调用窗口）' },
      ContextStats: { id: 'type-model-context', def: 'ContextStats（窗口统计）' },
      Model: 'type-model',
      ReactLoop: 'type-react-loop',
    },
    reviewed: true,
    request: [],
    response: [],
    fields: [
      { name: 'session_id', type: 'String', desc: '会话 id' },
      { name: 'context_id', type: 'String', desc: '上下文标识；with_config 缺省为 default_context_id，在 Rust 原生引擎中主要用于身份信息' },
      { name: 'message_buffer', type: 'ContextMessageBuffer', typeLinks: { ContextMessageBuffer: 'type-context-message-buffer' }, desc: '按时间顺序保存 BaseMessage；当前用无内部 cap、无 history prefix 的缓冲，消息上限由 ModelContext 自己执行', descLinks: { BaseMessage: 'type-base-message' } },
      { name: 'tools', type: 'Vec<ToolInfo>', typeLinks: { ToolInfo: 'type-tool-info' }, desc: '上下文当前保存的工具描述；get_context_window 也接收本轮显式 tools 参数' },
      { name: 'processors', type: 'Vec<SharedProcessor>', desc: '异步上下文处理器；每项为 Arc<tokio::sync::Mutex<Box<dyn ContextProcessor>>>，clone 间共享处理器状态' },
      { name: 'workspace_dir', type: 'String', desc: '文件系统 offload 处理器解析输出位置时使用的工作目录' },
      { name: 'config', type: 'ContextEngineConfig', typeLinks: { ContextEngineConfig: 'type-context-engine-config' }, desc: '创建时绑定的消息上限、默认窗口和 reload 配置' },
      { name: 'token_counter', type: 'Option<Arc<dyn TokenCounter>>', desc: '可选 token 计数器；为空时 ContextStats 的 token 数按 0 退化' },
      { name: 'sys_operation', type: 'Option<Arc<SysOperationRuntime>>', typeLinks: { SysOperationRuntime: 'type-sys-operation-runtime' }, desc: '可选系统操作运行时；filesystem offload 优先通过它按工作目录写文件' },
      { name: 'offload_buffer', type: 'HashMap<String, Vec<BaseMessage>>', typeLinks: { BaseMessage: 'type-base-message' }, desc: 'in_memory offload handle → 被卸载消息；filesystem offload 不写入此 map' },
    ],
    methods: [
      { name: 'new(session_id, max_messages)', params: '&str, u32', returns: 'Self', desc: '兼容构造器：以默认 ContextEngineConfig 创建上下文，并覆盖 max_context_message_num', descLinks: { ContextEngineConfig: 'type-context-engine-config' } },
      { name: 'with_config(session_id, config, token_counter)', params: '&str, ContextEngineConfig, Option<Arc<dyn TokenCounter>>', paramsLinks: { ContextEngineConfig: 'type-context-engine-config' }, returns: 'Self', desc: '完整构造器；初始化空消息、工具、处理器和 offload 缓冲' },
      { name: 'with_sys_operation(sys_op)', params: 'Arc<SysOperationRuntime>', paramsLinks: { SysOperationRuntime: 'type-sys-operation-runtime' }, returns: '()', desc: '绑定 filesystem offload 使用的系统操作运行时' },
      { name: 'add_message(message)', params: 'BaseMessage', paramsLinks: { BaseMessage: 'type-base-message' }, returns: '()', desc: '异步加入单条消息：先过 on_add_messages 处理器链，再追加并按 max_context_message_num 删除最旧消息' },
      { name: 'add_messages(messages)', params: 'Vec<BaseMessage>', paramsLinks: { BaseMessage: 'type-base-message' }, returns: 'Vec<BaseMessage>', returnsLinks: { BaseMessage: 'type-base-message' }, desc: '异步加入一批消息，返回处理器转换后实际追加的 batch' },
      { name: 'get_messages() / get_messages_with(size, with_history)', params: '无 / Option<usize>, bool', returns: '&[BaseMessage] / Vec<BaseMessage>', returnsLinks: { BaseMessage: 'type-base-message' }, desc: '读取全部消息借用，或复制最近 N 条；with_history 在当前无 history prefix 的构造方式下没有实际差异' },
      { name: 'set_messages(messages) / clear_messages()', params: 'Vec<BaseMessage> / 无', paramsLinks: { BaseMessage: 'type-base-message' }, returns: '()', desc: '整批替换或清空缓冲；set_messages 不执行处理器，也不按 max_context_message_num 截断' },
      { name: 'pop_messages(size, with_history)', params: 'usize, bool', returns: 'Vec<BaseMessage>', returnsLinks: { BaseMessage: 'type-base-message' }, desc: '从缓冲尾部移除并返回最近 size 条消息；返回值仍保持原时间顺序' },
      { name: 'has_tool_response(call_id)', params: '&str', returns: 'bool', desc: '查找是否存在 role=tool 且 tool_call_id 匹配的响应；空 id 恒为 false' },
      { name: 'set_tools(tools) / get_tools()', params: 'Vec<ToolInfo> / 无', paramsLinks: { ToolInfo: 'type-tool-info' }, returns: '() / &[ToolInfo]', returnsLinks: { ToolInfo: 'type-tool-info' }, desc: '读写上下文保存的工具列表' },
      { name: 'set_processors(processors) / processors()', params: 'Vec<SharedProcessor> / 无', returns: '() / &[SharedProcessor]', desc: '安装或查看处理器；ContextEngine 创建 fresh context 时调用 set_processors', descLinks: { ContextEngine: 'type-context-engine' } },
      { name: 'set_workspace_dir(dir)', params: 'impl Into<String>', returns: '()', desc: '设置处理器可见的工作目录' },
      { name: 'session_id() / context_id() / set_context_id(id)', params: '无 / 无 / impl Into<String>', returns: '&str / &str / ()', desc: '读取会话 id、读取或设置上下文 id' },
      { name: 'get_context_window(system_messages, tools, window_size, dialogue_round, kwargs)', nameLinks: { 'get_context_window(system_messages, tools, window_size, dialogue_round, kwargs)': 'fn-model-context-get-context-window' }, params: 'Vec<BaseMessage>, Vec<ToolInfo>, Option<u32>, Option<u32>, &mut HashMap<String, Value>', paramsLinks: { BaseMessage: 'type-base-message', ToolInfo: 'type-tool-info' }, returns: 'ContextWindow', returnsLinks: { ContextWindow: { id: 'type-model-context', def: 'ContextWindow（模型调用窗口）' } }, desc: '异步构造本次模型输入；None 使用 config 默认值，Some(0) 会 panic，并向 kwargs 写入调用方传入的 window_size' },
      { name: 'compress_context(processor_types, kwargs)', params: 'Option<&[String]>, &mut HashMap<String, Value>', returns: 'String', desc: '主动运行全部或指定类型的压缩处理器；检测到消息修改返回 compressed，否则返回 noop' },
      { name: 'get_offloaded_messages(handle)', params: '&str', returns: 'Option<Vec<BaseMessage>>', returnsLinks: { BaseMessage: 'type-base-message' }, desc: '按 handle 复制读取 in_memory offload 消息；不存在或内容被卸载到文件时返回 None' },
      { name: 'config() / token_counter()', params: '无', returns: '&ContextEngineConfig / Option<&Arc<dyn TokenCounter>>', returnsLinks: { ContextEngineConfig: 'type-context-engine-config' }, desc: '读取创建时绑定的配置与可选 token 计数器' },
    ],
    methodsNote: '窗口的默认筛选顺序是“最近 N 轮”再“总消息预算”；总消息预算同时包含 system_messages，因此系统消息会占用窗口名额。ContextWindow 构造完后还会剔除开头孤立的 tool 消息，避免给模型发送无对应 tool_call 的非法序列。',
    methodsNoteLinks: { ContextWindow: { id: 'type-model-context', def: 'ContextWindow（模型调用窗口）' } },
    defsTitle: '相关返回结构',
    defs: [
      {
        name: 'ContextWindow（模型调用窗口）',
        path: 'crates/openjiuwen-core/src/context_engine/schema.rs:66',
        desc: 'get_context_window 的返回值；get_messages() 按 system_messages + context_messages 合并，作为模型调用的消息列表。',
        descLinks: { get_context_window: 'fn-model-context-get-context-window' },
        code: 'pub struct ContextWindow {\n    pub system_messages: Vec<BaseMessage>,\n    pub context_messages: Vec<BaseMessage>,\n    pub tools: Vec<ToolInfo>,\n    pub statistic: ContextStats,\n}',
        codeLinks: { BaseMessage: 'type-base-message', ToolInfo: 'type-tool-info', ContextStats: { id: 'type-model-context', def: 'ContextStats（窗口统计）' } },
      },
      {
        name: 'ContextStats（窗口统计）',
        path: 'crates/openjiuwen-core/src/context_engine/schema.rs:39',
        desc: '统计窗口内 system/user/assistant/tool 消息数、对话轮数、工具数及各类 token；没有 token_counter 时消息与工具 token 均为 0。',
        code: 'pub struct ContextStats {\n    pub total_messages: i32,\n    pub total_tokens: i32,\n    pub total_dialogues: i32,\n    pub system_messages: i32,\n    pub user_messages: i32,\n    pub assistant_messages: i32,\n    pub tool_messages: i32,\n    pub tools: i32,\n    // 另有各角色 message_tokens 与 tool_tokens\n}',
      },
    ],
    examples: [
      {
        text: '下面展示“完整缓冲”与“本轮窗口”的区别。add_messages 会改变上下文；get_context_window 只派生模型输入，不会把筛选后的窗口反写为完整历史。',
        links: { add_messages: { id: 'type-model-context', method: 'add_messages(messages)' }, get_context_window: 'fn-model-context-get-context-window' },
        code: 'let mut context = ModelContext::with_config(\n    "session-1",\n    ContextEngineConfig::default(),\n    None,\n);\n\nlet appended = context.add_messages(turn_messages).await;\nlet all_messages = context.get_messages();\n\n// 只保留最近 20 条、最近 5 个对话轮；system 消息也占 20 条预算。\nlet window = context\n    .get_context_window(system_messages, tools, Some(20), Some(5), &mut kwargs)\n    .await;\nlet model_messages = window.get_messages();',
      },
    ],
    java: {
      name: 'ModelContext（abstract class）/ JniModelContext / SessionModelContext',
      location: 'Java 调用抽象接口，JniModelContext 将操作经 JniContextEngine 委托给 Rust ModelContext',
      def: 'crates/openjiuwen-jni/java/com/openjiuwen/core/context/ModelContext.java:24',
      note: 'Java API 为同步方法；JNI 实现以 contextHandle 指向 Rust 侧共享上下文。Java 的 statistic/reloaderTool 等表面比当前原生 Rust struct 更宽，其中 reloaderTool 在 JNI 类中当前返回 null，而压缩、消息和窗口操作已下沉到 Rust。',
    },
  },

  {
    id: 'fn-model-context-get-context-window',
    module: '内部类',
    name: 'ModelContext::get_context_window（构造模型上下文窗口）',
    method: '函数',
    path: 'crates/openjiuwen-core/src/context_engine/context.rs:305',
    summary: '从完整消息缓冲派生一次模型调用窗口：加入系统提示、按轮次和消息预算切片、执行处理器、修复消息序列并统计用量。',
    detail: '方法签名：async fn get_context_window(&mut self, system_messages: Vec<BaseMessage>, tools: Vec<ToolInfo>, window_size: Option<u32>, dialogue_round: Option<u32>, kwargs: &mut HashMap<String, Value>) -> ContextWindow。它负责“从完整 ModelContext 派生本次要交给 Model 的窗口”，不负责调用模型，也不会把普通切片结果覆盖回 message_buffer。\n\n'
      + '执行顺序：\n'
      + '1. 校验调用方显式传入的 window_size 和 dialogue_round；Some(0) 会 assert panic，None 不在此步报错；\n'
      + '2. 复制 system_messages。ContextEngineConfig.enable_reload 为 true 时，在尾部追加 reload_original_context_messages 使用说明；\n'
      + '3. 从完整 message_buffer 克隆上下文消息，先保留最近 N 个对话轮，再应用总消息预算；\n'
      + '4. 构造初始 ContextWindow，并把调用方原始 window_size 写入 kwargs["window_size"]：Some(n) 写数字，None 写 null；该值不是配置回退后的有效预算；\n'
      + '5. 按 ProcessorSpec 的注册顺序执行 ContextProcessor。每个处理器先用 trigger_get_context_window 判断是否介入，再可通过 on_get_context_window 返回替换后的窗口；后一个处理器看到前一个处理器的结果；\n'
      + '6. 删除 context_messages 开头连续的 tool 消息；若上下文全是 tool 消息则清空，避免向模型发送没有前置 assistant tool_calls 的非法开头；\n'
      + '7. 对最终 system/context 消息和 tools 计算 ContextStats，然后返回 ContextWindow。\n\n'
      + '两个筛选维度：dialogue_round 的 None 回退到 config.default_window_round_num；对话轮从一组连续 user 消息开始，到不含 tool_calls 的 assistant 消息结束，工具调用中的 assistant/tool 消息属于该轮。window_size 的 None 回退到 config.default_window_message_num；它是 system_messages + context_messages 的总条数预算，因此 system 消息会先占用名额，剩余名额才留给最新上下文消息。若调用值和配置值都为 None，对应维度不切片。\n\n'
      + '重要边界：tools 完全采用本次入参，不会自动读取 ModelContext.tools；返回窗口是拥有数据的快照，之后修改它不会反向修改消息缓冲。ContextProcessor 获得 &mut ProcessorContext，因而处理器自身仍可能改写 ModelContext 或执行摘要/offload。当前 KVCacheManager.release 与 ContextProcessorStateRecorder 遥测尚未实现，不影响返回值。',
    detailLinks: {
      ModelContext: 'type-model-context',
      Model: 'type-model',
      BaseMessage: 'type-base-message',
      ToolInfo: 'type-tool-info',
      ContextWindow: { id: 'type-model-context', def: 'ContextWindow（模型调用窗口）' },
      ContextStats: { id: 'type-model-context', def: 'ContextStats（窗口统计）' },
      ContextEngineConfig: 'type-context-engine-config',
      ProcessorSpec: 'type-processor-spec',
      ToolCall: 'type-tool-call',
    },
    reviewed: true,
    request: [
      { name: 'self', type: '&mut ModelContext', required: true, desc: '当前模型上下文；需要可变引用，因为异步处理器可通过 ProcessorContext 改写消息或 offload 状态', link: 'type-model-context' },
      { name: 'system_messages', type: 'Vec<BaseMessage>', required: true, desc: '本轮要置于窗口最前面的系统消息；enable_reload 开启时函数会再追加 reload 提示', typeLinks: { BaseMessage: 'type-base-message' } },
      { name: 'tools', type: 'Vec<ToolInfo>', required: true, desc: '本轮直接放入 ContextWindow 的工具描述；不会与 self.tools 自动合并', typeLinks: { ToolInfo: 'type-tool-info' } },
      { name: 'window_size', type: 'Option<u32>', required: true, desc: '总消息条数预算，包含 system 与 context；None 回退到 default_window_message_num，Some(0) panic' },
      { name: 'dialogue_round', type: 'Option<u32>', required: true, desc: '保留最近对话轮数；None 回退到 default_window_round_num，Some(0) panic' },
      { name: 'kwargs', type: '&mut HashMap<String, serde_json::Value>', required: true, desc: '扩展参数 map；当前函数写入原始 window_size，调用方可在返回后读取该副作用' },
    ],
    response: [
      {
        name: 'ContextWindow',
        type: 'ContextWindow',
        desc: '最终模型窗口；已经过处理器、开头 tool 消息修复和统计计算',
        link: { id: 'type-model-context', def: 'ContextWindow（模型调用窗口）' },
        children: [
          { name: 'system_messages', type: 'Vec<BaseMessage>', desc: '筛选后保留的系统消息及可选 reload 提示', typeLinks: { BaseMessage: 'type-base-message' } },
          { name: 'context_messages', type: 'Vec<BaseMessage>', desc: '从完整缓冲派生并经处理器修改后的上下文消息', typeLinks: { BaseMessage: 'type-base-message' } },
          { name: 'tools', type: 'Vec<ToolInfo>', desc: '调用方传入并可能被处理器替换的工具列表', typeLinks: { ToolInfo: 'type-tool-info' } },
          { name: 'statistic', type: 'ContextStats', desc: '最终窗口的消息数、对话轮数、工具数和 token 统计', link: { id: 'type-model-context', def: 'ContextStats（窗口统计）' } },
        ],
      },
    ],
    methodsTitle: '返回值访问',
    methods: [
      { name: 'window.get_messages()', params: '无', returns: 'Vec<BaseMessage>', returnsLinks: { BaseMessage: 'type-base-message' }, desc: '按 system_messages 在前、context_messages 在后的顺序复制合并，供 Model 调用' },
      { name: 'window.get_tool_list()', params: '无', returns: '&[ToolInfo]', returnsLinks: { ToolInfo: 'type-tool-info' }, desc: '借用窗口中的工具列表' },
    ],
    methodsNote: '本方法直接返回 ContextWindow，不返回 Result。无效的显式 0 值通过 assert 触发 panic；处理器接口本身返回 ProcessResult，也没有错误返回通道。',
    methodsNoteLinks: { ContextWindow: { id: 'type-model-context', def: 'ContextWindow（模型调用窗口）' } },
    defsTitle: '筛选规则',
    defs: [
      {
        name: '窗口切片顺序',
        path: 'crates/openjiuwen-core/src/context_engine/context.rs:365',
        desc: '轮次筛选先执行，消息预算后执行；预算优先保留最后的 system 消息，再用剩余容量保留最后的 context 消息。',
        code: '完整 message_buffer\n    ↓ 最近 dialogue_round 轮\n轮次筛选后的 context_messages\n    ↓ window_size - 保留的 system 消息数\n最后若干条 context_messages\n    ↓ ContextProcessor → 去除开头孤立 tool → 统计\nContextWindow',
      },
      {
        name: '对话轮边界',
        path: 'crates/openjiuwen-core/src/context_engine/context_utils.rs:96',
        desc: '一轮从 user 消息或连续 user 消息组开始，以第一条不含 tool_calls 的终态 assistant 消息结束；尚无终态 assistant 的尾部 user 输入也可形成未完成轮。',
        descLinks: { BaseMessage: 'type-base-message', ToolCall: 'type-tool-call' },
        code: 'user → assistant                         // 一轮\nuser → assistant(tool_calls) → tool → assistant // 一轮\nuser                                      // 未完成的一轮',
      },
    ],
    examples: [
      {
        text: '使用配置默认值构造窗口。None 并不总是“不限制”：它会先读取 ContextEngineConfig 中对应的默认值。',
        links: { ContextEngineConfig: 'type-context-engine-config' },
        code: 'let mut kwargs = HashMap::new();\nlet window = context\n    .get_context_window(\n        system_messages,\n        visible_tools,\n        None, // 使用 config.default_window_message_num\n        None, // 使用 config.default_window_round_num\n        &mut kwargs,\n    )\n    .await;\n\nlet messages = window.get_messages();\nmodel.invoke_default(&messages, Some(window.get_tool_list())).await?;\n\n// 写入的是调用方原始参数，所以这里仍是 JSON null。\nassert_eq!(kwargs["window_size"], serde_json::Value::Null);',
      },
      {
        text: '显式限制最近 5 轮、最多 20 条消息。20 条包含系统消息；若有 2 条系统消息且没有处理器进一步扩展窗口，最多留下 18 条上下文消息。',
        code: 'let window = context\n    .get_context_window(\n        vec![system_1, system_2],\n        tools,\n        Some(20),\n        Some(5),\n        &mut kwargs,\n    )\n    .await;\n\nassert!(window.system_messages.len() <= 2);\nassert!(window.system_messages.len() + window.context_messages.len() <= 20);',
      },
    ],
    java: {
      name: 'ModelContext#getContextWindow（抽象方法）',
      location: 'JniModelContext.getContextWindow 将参数序列化后调用 JniContextEngine.nativeContextGetContextWindow',
      def: 'crates/openjiuwen-jni/java/com/openjiuwen/core/context/ModelContext.java:133',
      note: 'Java 抽象声明实际位于 com.openjiuwen.core.context.ModelContext；JniModelContext 只负责 JSON 往返和按 role 恢复具体消息子类，窗口选择、处理器和统计行为由 Rust 本方法执行。',
    },
  },

  {
    id: 'type-react-loop',
    module: '内部类',
    name: 'ReactLoop（ReAct 循环）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/duplexagent/react/react_loop.rs:92',
    summary: 'duplex ReAct 的实际执行体：准备上下文，循环调用模型与能力，处理 rail、流输出、UA 提交和后台轮策略。',
    detail: 'ReactLoop 是 ReActTaskExecutor 委托的实际 ReAct 执行体；它不负责调度 Task，而负责把一次已开始的 react Task 跑出结果。\n\n'
      + '一次普通 run 的主流程：\n'
      + '1. 从 inputs 提取 query，按 ReactRuntimeConfig 创建或恢复 ModelContext，并准备历史消息、上下文处理器和流式 emitter；\n'
      + '2. 构造 AgentCallbackContext，触发 BeforeInvoke；rail 可以改写上下文或要求提前结束；\n'
      + '3. execute_loop 在迭代上限内调用 Model，取得 AssistantMessage；模型调用前后会触发对应 rail；\n'
      + '4. 若响应含 ToolCall，则从 AbilityManager 取得可见工具并执行，生成 ToolMessage 后写回上下文，再进入下一轮模型调用；\n'
      + '5. 若无有效工具调用、出现 input_required / force finish、达到迭代上限或被新一轮 barge 取代，则生成终态结果；\n'
      + '6. finally 阶段触发 AfterInvoke，把克隆的 ModelContext 写回 ContextEngine，并保存会话上下文。\n\n'
      + 'run_from_pending 用于复用 matcher 与 LLM 并行规划阶段已经得到的 AssistantMessage，从该响应继续工具阶段，避免重复进行第一次模型调用。invoke_plan_model_only 则只进行这次推测性模型规划，不提交用户消息，也不输出 token。\n\n'
      + '后台完成、远程委派进度和 MCP 异步进度轮会使用独立的 background-{taskId} 上下文，并由 BackgroundCompletionPolicy 决定迭代数、工具是否可用以及历史合并策略。DuplexController.wire_ua_atomicity(...) 会向本类型注入 SessionUaGate 与 UaCommitListener，以保证同一 session 的关键 U/A 提交顺序。',
    detailLinks: {
      ReActTaskExecutor: 'type-react-task-executor',
      ReactRuntimeConfig: 'type-react-runtime-config',
      ModelContext: 'type-model-context',
      AgentCallbackContext: 'type-agent-callback-context',
      AssistantMessage: 'type-assistant-message',
      ToolCall: 'type-tool-call',
      ContextEngine: 'type-context-engine',
      BackgroundCompletionPolicy: 'type-background-completion-policy',
      DuplexController: 'type-duplex-controller',
      SessionUaGate: 'type-session-ua-gate',
      UaCommitListener: 'type-ua-commit-listener',
    },
    reviewed: true,
    request: [],
    response: [],
    fields: [
      { name: 'runtime_config', type: 'ReactRuntimeConfig', typeLinks: { ReactRuntimeConfig: 'type-react-runtime-config' }, desc: '模型、prompt、历史、上下文处理器、流式与后台轮策略' },
      { name: 'model', type: 'Model', desc: '统一 LLM 调用入口，由 runtime_config.react_config.model_client_config 构造', typeLinks: { Model: 'type-model' } },
      { name: 'session_ua_atomicity_enabled', type: 'AtomicBool', desc: '是否启用 session 级 UA 原子性' },
      { name: 'ua_commit_listener', type: 'Mutex<Arc<dyn UaCommitListener>>', desc: 'U/A 对提交后的监听器；缺省为 NoOpUaCommitListener', typeLinks: { UaCommitListener: 'type-ua-commit-listener' } },
      { name: 'session_ua_gate', type: 'Mutex<Option<Arc<SessionUaGate>>>', desc: '并发轮次的 UA 顺序闸门；仅启用原子性时保存', typeLinks: { SessionUaGate: 'type-session-ua-gate' } },
    ],
    methods: [
      { name: 'new(runtime_config)', params: 'ReactRuntimeConfig', paramsLinks: { ReactRuntimeConfig: 'type-react-runtime-config' }, returns: 'Result<Self, String>', desc: '校验 model_client_config 并构造 Model；缺少模型配置时返回错误', descLinks: { Model: 'type-model' } },
      { name: 'runtime_config() / model()', params: '无', returns: '&ReactRuntimeConfig / &Model', returnsLinks: { ReactRuntimeConfig: 'type-react-runtime-config', Model: 'type-model' }, desc: '读取运行配置和模型入口' },
      { name: 'configure_ua_atomicity(enabled, listener, gate)', params: 'bool, Option<Arc<dyn UaCommitListener>>, Option<Arc<SessionUaGate>>', paramsLinks: { UaCommitListener: 'type-ua-commit-listener', SessionUaGate: 'type-session-ua-gate' }, returns: '()', desc: '由 DuplexController 注入或清除 UA 原子性组件', descLinks: { DuplexController: 'type-duplex-controller' } },
      { name: 'invoke_plan_model_only(event, session, context_engine, ability_manager, agent_owner)', params: '&InputEvent, &AgentSessionApi, &mut ContextEngine, &dyn AbilityManager, Option<&dyn AgentRef>', paramsLinks: { InputEvent: 'type-input-event', AgentSessionApi: 'type-agent-session-api', ContextEngine: 'type-context-engine', AgentRef: 'type-agent-ref' }, returns: 'Result<LlmPendingResult, String>', desc: 'matcher 并行协调使用的推测性首次模型调用；不流式输出，也不提交用户消息' },
      { name: 'run(inputs, session, context_engine, ability_manager, agent_owner, agent_tag)', params: '&Value, &AgentSessionApi, Arc<Mutex<ContextEngine>>, &dyn AbilityManager, Option<&dyn AgentRef>, &str', paramsLinks: { AgentSessionApi: 'type-agent-session-api', ContextEngine: 'type-context-engine', AgentRef: 'type-agent-ref' }, returns: 'Result<Value, String>', desc: '从用户输入开始完整执行 ReAct，并在结束时写回、保存模型上下文' },
      { name: 'run_from_pending(response, model_context, query, ...)', params: 'AssistantMessage, ModelContext, String, &AgentSessionApi, Arc<Mutex<ContextEngine>>, &dyn AbilityManager, Option<&dyn AgentRef>, &str', paramsLinks: { AssistantMessage: 'type-assistant-message', ModelContext: 'type-model-context', AgentSessionApi: 'type-agent-session-api', ContextEngine: 'type-context-engine', AgentRef: 'type-agent-ref' }, returns: 'Result<Value, String>', desc: '复用推测性规划结果，从已有的第一次 AssistantMessage 继续循环' },
      { name: 'execute_loop(...)', params: 'AgentCallbackContext, ModelContext, query, AbilityManager, session, config, pending 等', paramsLinks: { AgentCallbackContext: 'type-agent-callback-context', ModelContext: 'type-model-context' }, returns: 'Result<Value, String>', desc: '核心迭代循环：模型阶段、上下文提交、工具阶段、barge/force-finish 与终态判定' },
      { name: 'resolve_iteration_limit(config) / resolve_tools_for_round(all_tools)', params: '&ReActAgentConfig / &[ToolInfo]', paramsLinks: { ReActAgentConfig: 'type-react-agent-config', ToolInfo: 'type-tool-info' }, returns: 'i32 / Vec<ToolInfo>', returnsLinks: { ToolInfo: 'type-tool-info' }, desc: '按前台或后台轮策略选择迭代上限和本轮可见工具' },
    ],
    methodsNote: 'ReactLoop 会调用 AbilityManager，但具体能力注册和分发由 BaseAbilityManager / DuplexAbilityManager 负责；Task 状态更新、终止 chunk 发布与 stream 清理由外层 TaskExecutePipeline 负责。',
    methodsNoteLinks: { BaseAbilityManager: 'type-base-ability-manager', DuplexAbilityManager: 'type-duplex-ability-manager', TaskExecutePipeline: 'type-task-execute-pipeline' },
  },
{
    id: 'type-tool-call-inputs',
    module: '外部数据结构',
    name: 'ToolCallInputs（rail 工具调用输入）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/single_agent/rail/mod.rs:112',
    highlight: true,
    top: 6,
    summary: 'rail 工具调用事件输入（EventInputs 实现）：tool_call / tool_name / tool_args / tool_result / tool_msg。',
    detail: 'rail 工具调用事件输入（afterToolCall / beforeToolCall hook 的 inputs）：\n'
      + '1. tool_call：原始工具调用（可空）；tool_name / tool_args：工具名与参数；\n'
      + '2. tool_result / tool_msg：执行结果与工具消息（可空，before 阶段无）。\n\n'
      + '实现 EventInputs（InvokeInputs / ModelCallInputs / ToolCallInputs 三种事件输入之一）。',
    detailLinks: { EventInputs: { id: 'type-invoke-inputs', def: 'EventInputs' }, InvokeInputs: 'type-invoke-inputs', ModelCallInputs: 'type-model-call-inputs', ToolCallInputs: 'type-tool-call-inputs' },
    request: [],
    response: [],
    fields: [
      { name: 'tool_call', type: 'Option<serde_json::Value>', desc: '原始工具调用' },
      { name: 'tool_name', type: 'String', desc: '工具名' },
      { name: 'tool_args', type: 'serde_json::Value', desc: '工具参数' },
      { name: 'tool_result', type: 'Option<serde_json::Value>', desc: '执行结果（before 阶段无）' },
      { name: 'tool_msg', type: 'Option<serde_json::Value>', desc: '工具消息（before 阶段无）' },
    ],
    examplesTitle: '示例',
    examples: [
      {
        text: '真实调用点：McpInputRespRail.before_tool_call（mcp_input_resp_rail.rs:197-205）——从 ctx.inputs 反序列化出本类型，按 tool_name 路由：拦截 submit_mcp_input_resp 虚拟工具、其余工具直接放过。tool_args 可能以 JSON 字符串形态到达（Java parseToolArgsMap 语义）。',
        links: { McpInputRespRail: 'type-mcp-input-resp-rail' },
        code: '// rail 内（mcp_input_resp_rail.rs:197-205 简化）\nlet Ok(inputs) = serde_json::from_value::<ToolCallInputs>(ctx.inputs.clone()) else {\n    return;\n};\nif inputs.tool_name != McpAsyncTaskContracts::SUBMIT_MCP_INPUT_RESP_TOOL {\n    return;   // 非目标工具，放行\n}\n// tool_args 可能是 JSON 字符串（Java parseToolArgsMap 语义）\nlet tool_args = match &inputs.tool_args {\n    Value::Object(m) => m.clone(),\n    Value::String(raw) if !raw.trim().is_empty() => {\n        serde_json::from_str::<Value>(raw).ok()\n            .and_then(|v| v.as_object().cloned())\n            .unwrap_or_default()\n    }\n    _ => Map::new(),\n};',
      },
      {
        text: '结构体全字段示例（AfterToolCall 阶段形态：tool_call / tool_result / tool_msg 都已填）：tool_call 是模型产出的原始工具调用 JSON（含 id/type/function 嵌套）；tool_args 是参数对象；tool_result 是执行结果文本；tool_msg 是对应的 ToolMessage 序列化。',
        links: { ToolMessage: 'type-tool-message' },
        code: 'let inputs = ToolCallInputs {\n    tool_call: Some(json!({\n        "id": "call_abc123",\n        "type": "function",\n        "function": {\n            "name": "uiagent_action",\n            "arguments": "{\"query\": \"打开 qq 音乐\"}"\n        }\n    })),\n    tool_name: "uiagent_action".to_string(),\n    tool_args: json!({\n        "query": "打开 qq 音乐",\n        "mcp_task_id": "task-media-42"\n    }),\n    tool_result: Some(json!({\n        "output": "任务已提交后台执行",\n        "result_type": "answer"\n    })),\n    tool_msg: Some(json!({\n        "role": "tool",\n        "content": "任务已提交后台执行",\n        "tool_call_id": "call_abc123"\n    })),\n};\n\n// 序列化后经 ctx.inputs 传给 rail（跨 rail/JNI 统一 Value）\nlet value = serde_json::to_value(&inputs).unwrap();',
      },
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
    summary: 'duplex ReAct 宿主 Agent：组装事件路由、task 调度、ReAct 循环、能力执行与 rail 回调。',
    detail: 'DuplexReActAgent 是 duplex 子系统的对外 Agent 与宿主装配根，不是只封装一次模型调用的普通 ReActAgent。\n\n'
      + '它同时承担三种协议角色：BaseAgent 面向 Runner 和通用 Agent 调用方；DuplexHostAgent 向 duplex 内部组件暴露 DuplexController、DuplexAbilityManager、策略和 formatter；AgentRef 为 rail 提供受控下转入口。\n\n'
      + '职责分工：\n'
      + '1. DuplexController 接收 InputEvent，管理事件队列、matcher 路由、task 调度和并行流生命周期；\n'
      + '2. ReActTaskExecutor 把调度器中的 react task 交给 ReactLoop，ReactLoop 执行“调模型 → 执行工具 → 再调模型”循环；\n'
      + '3. DuplexAbilityManager 管理工具 / agent / workflow / MCP 能力及异步结果 sink，Agent 与 DuplexController 持有同一 Arc；\n'
      + '4. AgentCallbackManager 按优先级触发 rail，介入 invoke、model 和 tool 的前后与异常节点；\n'
      + '5. ContextEngine 保存共享模型上下文，TaskScopedAgentSessionApi 按 task_id 路由并发输出。\n\n'
      + '构造采用 build → Arc::new → init 两阶段：init 需要 Arc<Self> 才能把 Weak<dyn DuplexHostAgent> 宿主回引绑给 DuplexController、ReActTaskExecutor 和 RoutingEventHandler；Weak 避免 DuplexReActAgent → DuplexController → ReActTaskExecutor → DuplexReActAgent 形成 Arc 强引用环。\n\n'
      + '正常运行链路：Value 输入先转为 InputEvent；DuplexController 启动 ParallelEventQueue 与 DuplexTaskScheduler 并发布事件；RoutingEventHandler 运行 matcher 或创建 react task；ReActTaskExecutor 最终调用 ReactLoop；模型和工具结果再经 TaskScopedAgentSessionApi 写回对应 task 的输出流。\n\n'
      + '配置分为两层：ReactRuntimeConfig 控制模型、prompt、历史和后台轮策略；DuplexControllerConfig 控制 matcher、session 并行、SessionUaGate 的 UA 原子性及后台完成事件。配置应用时由 DuplexDelegationRails 按 Host / Worker 角色重建内置 rail。\n\n'
      + '执行入口：invoke(inputs, session) 是 BaseAgent trait 的非流式适配入口，内部调用 invoke_controller，并由 DuplexController::invoke 等待底层流结束、收集全部块；本类固有的 stream / stream_via_controller 是实时 duplex 入口，立即返回可逐块消费的 ParallelControllerStream。两类入口共用 DuplexController 的流式任务机制。BaseAgent trait 中的 stream 当前是为满足 trait 而保留的空流实现，不能作为 duplex 运行入口。',
    fresh: true,
    detailLinks: {
      DuplexController: 'type-duplex-controller',
      BaseAgent: 'type-base-agent',
      InputEvent: 'type-input-event',
      ReActTaskExecutor: 'type-react-task-executor',
      ReactLoop: 'type-react-loop',
      DuplexAbilityManager: 'type-duplex-ability-manager',
      AgentCallbackManager: 'type-agent-callback-manager',
      AgentRef: 'type-agent-ref',
      ContextEngine: 'type-context-engine',
      TaskScopedAgentSessionApi: 'type-task-scoped-agent-session-api',
      DuplexHostAgent: 'type-duplex-host-agent',
      ParallelEventQueue: 'type-parallel-event-queue',
      DuplexTaskScheduler: 'type-duplex-task-scheduler',
      RoutingEventHandler: 'type-routing-event-handler',
      ReactRuntimeConfig: 'type-react-runtime-config',
      DuplexControllerConfig: 'type-duplex-controller-config',
      SessionUaGate: 'type-session-ua-gate',
      DuplexDelegationRails: 'type-duplex-delegation-rails',
      'invoke(inputs, session)': { id: 'type-base-agent', method: 'invoke(inputs, session)' },
      invoke_controller: 'fn-duplex-react-agent-invoke-controller',
      'DuplexController::invoke': { id: 'type-duplex-controller', method: 'invoke(inputs, session)' },
      'stream / stream_via_controller': 'fn-duplex-react-agent-stream',
      ParallelControllerStream: 'type-parallel-controller-stream',
      'BaseAgent trait 中的 stream': { id: 'type-base-agent', method: 'stream(inputs, session)' },
    },
    reviewed: true,
    request: [],
    response: [],
    fields: [
      { name: 'card', type: 'AgentCard', desc: '身份卡', typeLinks: { AgentCard: 'type-agent-card' } },
      { name: 'callback_manager', type: 'AgentCallbackManager', typeLinks: { AgentCallbackManager: 'type-agent-callback-manager' }, desc: 'rail 注册表与回调触发' },
      { name: 'duplex_ability_manager', type: 'Arc<DuplexAbilityManager>', desc: '能力注册表（与控制器共享）', typeLinks: { DuplexAbilityManager: 'type-duplex-ability-manager' } },
      { name: 'config', type: 'Arc<RwLock<DuplexControllerConfig>>', typeLinks: { DuplexControllerConfig: 'type-duplex-controller-config' }, desc: '最近应用的 Controller 配置快照；实时配置同步写入 controller' },
      { name: 'controller', type: 'Arc<DuplexController>', typeLinks: { DuplexController: 'type-duplex-controller' }, desc: '事件、matcher、task、UA 闸门与流生命周期的编排器' },
      { name: 'runtime_config', type: 'ReactRuntimeConfig', typeLinks: { ReactRuntimeConfig: 'type-react-runtime-config' }, desc: 'ReAct 运行配置：模型、prompt、轮次、历史、后台完成策略与 LLM 流式开关' },
      { name: 'react_loop', type: 'Arc<ReactLoop>', typeLinks: { ReactLoop: 'type-react-loop' }, desc: '真正执行模型 / 工具循环' },
      { name: 'auto_delegation_rails', type: 'Mutex<Vec<usize>>', desc: '自动安装的 delegation rail 标识；重新配置时先注销，避免重复触发', descLinks: { rail: 'type-agent-rail' } },
    ],
    methods: [
      { name: 'new(card, runtime_config, context_engine_config)', nameLinks: { 'new(card, runtime_config, context_engine_config)': 'fn-chain-build-agent' }, params: 'AgentCard, ReactRuntimeConfig, Option<ContextEngineConfig>', paramsLinks: { AgentCard: 'type-agent-card', ReactRuntimeConfig: 'type-react-runtime-config', ContextEngineConfig: 'type-context-engine-config' }, returns: 'Result<Arc<DuplexReActAgent>, BaseError>', returnsLinks: { DuplexReActAgent: 'type-duplex-react-agent' }, desc: '两阶段构造并完成 DuplexController、ReActTaskExecutor、RoutingEventHandler 和 UA 原子性接线', descLinks: { DuplexController: 'type-duplex-controller', ReActTaskExecutor: 'type-react-task-executor', RoutingEventHandler: 'type-routing-event-handler' } },
      { name: 'invoke(inputs, session)', nameLinks: { 'invoke(inputs, session)': { id: 'type-base-agent', method: 'invoke(inputs, session)' } }, params: 'Value, Option<Session>', paramsLinks: { Session: 'type-session' }, returns: 'Result<Value, BaseError>', desc: 'BaseAgent trait 的非流式实现：要求 session 为 Some；调用 invoke_controller 后把 ControllerOutput 转为 invoke 结果。trait 要求 &mut self，Arc 共享调用方实际应优先用 &self 的 invoke_controller', descLinks: { BaseAgent: 'type-base-agent', invoke_controller: 'fn-duplex-react-agent-invoke-controller' } },
      { name: 'invoke_controller(inputs, session)', nameLinks: { 'invoke_controller(inputs, session)': 'fn-duplex-react-agent-invoke-controller' }, params: 'Value, &Session', paramsLinks: { Session: 'type-session' }, returns: 'Result<ControllerOutput, BaseError>', desc: '批量入口：内部创建 TaskScopedAgentSessionApi，把输入转为 InputEvent 后交给 DuplexController::invoke，并收集全部 chunk', descLinks: { TaskScopedAgentSessionApi: 'type-task-scoped-agent-session-api', InputEvent: 'type-input-event', 'DuplexController::invoke': { id: 'type-duplex-controller', method: 'invoke(inputs, session)' } } },
      { name: 'stream(inputs, session, stream_modes)', nameLinks: { 'stream(inputs, session, stream_modes)': 'fn-duplex-react-agent-stream' }, params: 'Value, Arc<TaskScopedAgentSessionApi>, Option<Vec<StreamMode>>', paramsLinks: { TaskScopedAgentSessionApi: 'type-task-scoped-agent-session-api', StreamMode: 'type-stream-mode' }, returns: 'Result<ParallelControllerStream, BaseError>', returnsLinks: { ParallelControllerStream: 'type-parallel-controller-stream' }, desc: '主要 duplex 实时入口：把输入转为 InputEvent 后交给 DuplexController::stream，并立即返回可逐块消费的流', descLinks: { InputEvent: 'type-input-event', 'DuplexController::stream': { id: 'type-duplex-controller', method: 'stream(inputs, session, stream_modes)' } } },
      { name: 'stream_via_controller(inputs, session, stream_modes)', nameLinks: { 'stream_via_controller(inputs, session, stream_modes)': 'fn-duplex-react-agent-stream' }, params: 'Value, &Session, Option<Vec<StreamMode>>', paramsLinks: { Session: 'type-session', StreamMode: 'type-stream-mode' }, returns: 'Result<ParallelControllerStream, BaseError>', returnsLinks: { ParallelControllerStream: 'type-parallel-controller-stream' }, desc: 'JNI 友好实时入口：内部创建 TaskScopedAgentSessionApi，并按调用场景为底层 AgentSessionApi 准备 StreamWriter', descLinks: { TaskScopedAgentSessionApi: 'type-task-scoped-agent-session-api', AgentSessionApi: 'type-agent-session-api', StreamWriter: 'type-stream-writer' } },
      { name: 'configure_shared(config)', params: 'Value', returns: 'Result<(), BaseError>', desc: 'Arc 共享后的配置入口：JSON Object 按字段合并为 DuplexControllerConfig 并应用；非 Object 直接返回 Ok，不修改配置', descLinks: { DuplexControllerConfig: 'type-duplex-controller-config' } },
      { name: 'configure_with_config(config)', nameLinks: { 'configure_with_config(config)': 'fn-chain-configure-controller' }, params: 'DuplexControllerConfig', paramsLinks: { DuplexControllerConfig: 'type-duplex-controller-config' }, returns: 'Result<(), BaseError>', desc: '使用已构造的类型化配置全量替换当前快照' },
      { name: 'configure_from_json(config)', params: '&Value', returns: 'Result<(), BaseError>', desc: '先把完整 JSON 反序列化为 DuplexControllerConfig，再执行全量替换', descLinks: { DuplexControllerConfig: 'type-duplex-controller-config' } },
      { name: 'register_rail_shared(rail)', nameLinks: { 'register_rail_shared(rail)': 'fn-chain-register-rails' }, params: 'Box<dyn AgentRail>', paramsLinks: { AgentRail: 'type-agent-rail' }, returns: 'Result<(), BaseError>', desc: 'Arc 共享后的 rail 注册入口；调用 AgentRail.init、注册 rail 声明的工具并写入 AgentCallbackManager', descLinks: { AgentRail: 'type-agent-rail', AgentCallbackManager: 'type-agent-callback-manager' } },
      { name: 'add_tool_shared(card)', nameLinks: { 'add_tool_shared(card)': { id: 'type-duplex-react-agent', method: 'add_tool_shared(card)' } }, params: 'ToolCard', paramsLinks: { ToolCard: 'type-tool-card' }, returns: 'Result<(), BaseError>', desc: '宿主已被 Arc 共享后，把工具 schema 追加到 DuplexAbilityManager 的迟注册区', descLinks: { DuplexAbilityManager: 'type-duplex-ability-manager' } },
      { name: 'add_matcher(matcher)', params: 'Arc<dyn TaskMatcher>', paramsLinks: { TaskMatcher: 'type-task-matcher' }, returns: '&Self', desc: '按 matcher 自身优先级注册到 DuplexController 的 MatcherRegistry，支持链式调用', descLinks: { DuplexController: 'type-duplex-controller', MatcherRegistry: 'type-matcher-registry' } },
      { name: 'add_matcher_with_priority(matcher, priority)', params: 'Arc<dyn TaskMatcher>, i32', paramsLinks: { TaskMatcher: 'type-task-matcher' }, returns: '&Self', desc: '以显式优先级注册到 MatcherRegistry，支持链式调用', descLinks: { MatcherRegistry: 'type-matcher-registry' } },
      { name: 'add_task_executor(task_type, executor)', params: '&str, Arc<dyn DuplexTaskExecutor>', paramsLinks: { DuplexTaskExecutor: 'type-duplex-task-executor' }, returns: '()', desc: '把自定义 task_type 执行器注册到 DuplexTaskScheduler（async）', descLinks: { DuplexTaskScheduler: 'type-duplex-task-scheduler' } },
      { name: 'execute_tools(ctx, tool_calls, session, tag)', nameLinks: { 'execute_tools(ctx, tool_calls, session, tag)': { id: 'type-duplex-ability-manager', method: 'execute(ctx, tool_calls, session, tag)' } }, params: '&AgentCallbackContext, &[ToolCall], Option<&Session>, Option<&str>', paramsLinks: { AgentCallbackContext: 'type-agent-callback-context', ToolCall: 'type-tool-call', Session: 'type-session' }, returns: 'Vec<ToolExecutionEntry>', desc: '绕过 DuplexController / ReactLoop，直接经 DuplexAbilityManager 批量执行工具；仍触发工具 rail，主要用于 JNI 兼容、demo 和 benchmark', descLinks: { DuplexController: 'type-duplex-controller', ReactLoop: 'type-react-loop', DuplexAbilityManager: 'type-duplex-ability-manager', rail: 'type-agent-rail' } },
      { name: 'set_mcp_async_task_result_sink_shared(sink)', nameLinks: { 'set_mcp_async_task_result_sink_shared(sink)': { id: 'type-duplex-ability-manager', method: 'set/get_mcp_async_task_result_sink(...)' } }, params: 'Option<Arc<dyn McpAsyncTaskResultSink>>', paramsLinks: { McpAsyncTaskResultSink: 'type-mcp-async-task-result-sink' }, returns: '()', desc: '安装或清除 MCP 异步任务的会话级进度、结果与错误发布通道；不负责启动任务' },
      { name: 'set_parallel_tool_execution_enabled_shared(enabled)', nameLinks: { 'set_parallel_tool_execution_enabled_shared(enabled)': { id: 'type-duplex-ability-manager', method: 'set_parallel_tool_execution_enabled(enabled) / is_parallel_tool_execution_enabled()' } }, params: 'bool', returns: '()', desc: '动态开关工具并行执行；与 session 查询并行是两个独立开关' },
      { name: 'is_parallel_tool_execution_enabled_shared()', nameLinks: { 'is_parallel_tool_execution_enabled_shared()': { id: 'type-duplex-ability-manager', method: 'set_parallel_tool_execution_enabled(enabled) / is_parallel_tool_execution_enabled()' } }, params: '无', returns: 'bool', desc: '查询工具并行执行开关' },
      { name: 'set_delegate_resume_hint_template_shared(template)', params: 'impl Into<String>', returns: 'Result<(), String>', desc: '只更新 McpAsyncTaskPromptConfig 的挂起任务续答提示模板；空白模板返回 Err', descLinks: { McpAsyncTaskPromptConfig: 'type-mcp-async-task-prompt-config' } },
      { name: 'release_session(session_id)', params: '&str', returns: '()', desc: '取消 DuplexController 事件队列订阅，并通过 Runner::release 清理会话持久化资源', descLinks: { DuplexController: 'type-duplex-controller', Runner: 'runner-instantiate' } },
      { name: 'BaseAgent::stream(inputs, session)', nameLinks: { 'BaseAgent::stream(inputs, session)': { id: 'type-base-agent', method: 'stream(inputs, session)' } }, params: 'Value, Option<Session>', paramsLinks: { Session: 'type-session' }, returns: 'Pin<Box<dyn Stream<Item = OutputSchema> + Send>>', returnsLinks: { OutputSchema: 'type-output-schema' }, desc: '当前返回空流，仅用于满足 trait；请使用上述固有 stream 入口' },
    ],
    methodsNote: 'ReactRuntimeConfig 控制“模型如何思考和使用工具”；DuplexControllerConfig 控制“请求和 task 如何路由、并发和提交”。',
    methodsNoteLinks: { ReactRuntimeConfig: 'type-react-runtime-config', DuplexControllerConfig: 'type-duplex-controller-config' },
    examples: [
      {
        text: '假设 card、runtime_config 和 context_engine_config 已准备好。非流式调用使用 invoke_controller：它接受普通 Session，并在返回前等待 DuplexController 的输出流结束。',
        links: { invoke_controller: 'fn-duplex-react-agent-invoke-controller', Session: 'type-session', DuplexController: 'type-duplex-controller' },
        code: 'use openjiuwen_core::duplexagent::DuplexReActAgent;\nuse openjiuwen_core::session::session::Session;\nuse serde_json::json;\n\nlet agent = DuplexReActAgent::new(\n    card,\n    runtime_config,\n    Some(context_engine_config),\n).await?;\n\nlet session = Session::new(Some("conversation-001"));\nlet output = agent\n    .invoke_controller(\n        json!({"query": "总结今天的任务"}),\n        &session,\n    )\n    .await?;\nprintln!("{output:?}");',
      },
      {
        text: '直接调用固有 stream 时，调用方需要先准备 TaskScopedAgentSessionApi 并选择 StreamMode；它返回可逐块消费的 ParallelControllerStream。这才是 DuplexReActAgent 的实时流入口，不是 BaseAgent trait 中当前返回空流的同名方法。',
        links: { stream: 'fn-duplex-react-agent-stream', TaskScopedAgentSessionApi: 'type-task-scoped-agent-session-api', StreamMode: 'type-stream-mode', ParallelControllerStream: 'type-parallel-controller-stream', DuplexReActAgent: 'type-duplex-react-agent', BaseAgent: 'type-base-agent' },
        code: 'use std::sync::Arc;\nuse openjiuwen_core::session::agent_session::AgentCard as SessionAgentCard;\nuse openjiuwen_core::session::{TaskScopedAgentSessionApi, stream::StreamMode};\nuse openjiuwen_core::single_agent::base::BaseAgent;\nuse serde_json::json;\n\n// 假设 agent 已由 DuplexReActAgent::new 构造完成。\nlet session_card = SessionAgentCard::Base(agent.card().base.clone());\nlet task_session = Arc::new(TaskScopedAgentSessionApi::create_with_stream_modes(\n    Some("conversation-stream-001"),\n    None,\n    session_card,\n    vec![StreamMode::Output, StreamMode::Trace],\n));\n\nlet mut output_stream = agent\n    .stream(\n        json!({"query": "实时说明执行进度"}),\n        Arc::clone(&task_session),\n        Some(vec![StreamMode::Output, StreamMode::Trace]),\n    )\n    .await?;\n\nwhile let Some(chunk) = output_stream.next().await? {\n    println!("{chunk:?}");\n}\n\nagent.release_session("conversation-stream-001").await;',
      },
      {
        text: '实时调用可使用 stream_via_controller：它内部创建 TaskScopedAgentSessionApi，返回后由调用方逐块拉取 ParallelControllerStream。',
        links: { stream_via_controller: 'fn-duplex-react-agent-stream', TaskScopedAgentSessionApi: 'type-task-scoped-agent-session-api', ParallelControllerStream: 'type-parallel-controller-stream' },
        code: 'use openjiuwen_core::session::stream::StreamMode;\nuse serde_json::json;\n\nlet mut stream = agent\n    .stream_via_controller(\n        json!({"query": "实时说明执行进度"}),\n        &session,\n        Some(vec![StreamMode::Output]),\n    )\n    .await?;\n\nwhile let Some(chunk) = stream.next().await? {\n    println!("{chunk:?}");\n}',
      },
      {
        text: '假设 agent、session 与应用实现的 sink 已存在。Agent 由 Arc 共享后仍可动态配置工具并行、MCP 异步结果通道和挂起任务续答模板；execute_tools 可绕过完整 ReAct 流程直接测试一批 ToolCall。',
        links: { ToolCall: 'type-tool-call', execute_tools: { id: 'type-duplex-react-agent', method: 'execute_tools(ctx, tool_calls, session, tag)' }, 'MCP 异步结果通道': 'type-mcp-async-task-result-sink' },
        code: 'use openjiuwen_core::foundation::llm::tool_call::ToolCall;\nuse openjiuwen_core::single_agent::rail::AgentCallbackContext;\n\nagent.set_parallel_tool_execution_enabled_shared(true);\nagent.set_mcp_async_task_result_sink_shared(Some(sink));\nagent.set_delegate_resume_hint_template_shared(\n    "任务 {mcp_task_id} 等待输入：{message}\\n参数：{requested_schema_json}",\n)?;\n\nlet ctx = AgentCallbackContext {\n    agent: Some(agent.as_ref()),\n    ..Default::default()\n};\nlet calls = [ToolCall::new(\n    "call-1",\n    "search",\n    r#"{"keyword":"天气"}"#,\n)];\nlet entries = agent\n    .execute_tools(&ctx, &calls, Some(&session), Some("production"))\n    .await;',
      },
    ],
    java: {
      name: 'DuplexReActAgent（extends BaseAgent implements DuplexHostAgent）',
      location: 'crates/openjiuwen-jni/java/com/openjiuwen/core/duplexagent/DuplexReActAgent.java',
      def: 'DuplexReActAgent.java:68',
      note: 'Java 通过继承组合基类能力；Rust 通过持有 DuplexController / ReactLoop / DuplexAbilityManager 并实现 BaseAgent + DuplexHostAgent + AgentRef 表达同样的角色。',
      noteLinks: { DuplexController: 'type-duplex-controller', ReactLoop: 'type-react-loop', DuplexAbilityManager: 'type-duplex-ability-manager', BaseAgent: 'type-base-agent', DuplexHostAgent: 'type-duplex-host-agent', AgentRef: 'type-agent-ref' },
    },
  },

  {
    id: 'fn-duplex-react-agent-stream',
    module: '外部接口',
    name: 'DuplexReActAgent::stream（流式执行）',
    method: '函数',
    path: 'crates/openjiuwen-core/src/duplexagent/duplex_react_agent.rs:280',
    summary: 'DuplexReActAgent 的主要实时入口：提交输入事件，返回可逐块消费的 ParallelControllerStream。',
    detail: '方法签名：stream(self: &Arc<Self>, inputs: Value, session: Arc<TaskScopedAgentSessionApi>, stream_modes: Option<Vec<StreamMode>>) -> Result<ParallelControllerStream, BaseError>。\n\n'
      + '执行步骤：\n'
      + '1. InputEvent::from_user_input 把 JSON 字符串或对象转成输入事件；数组、数字、bool 和 null 会返回 BaseError；\n'
      + '2. 若 inputs 带 deferred A2A task id，将其复制到事件 metadata；\n'
      + '3. 调用 DuplexController::stream；Controller 按 allow_parallel_session_queries 选择并行或非并行路径；\n'
      + '4. 并行路径为本次流生成 stream_task_id，绑定 task writer，注册 session，并把 InputEvent 发布到 ParallelEventQueue；\n'
      + '5. RoutingEventHandler 进行 UA 闸门、matcher / LLM fallback 路由并创建 task，Scheduler 再把 react task 交给 ReActTaskExecutor 和 ReactLoop；\n'
      + '6. 返回的 ParallelControllerStream 可用 next() 读取统一 ControllerOutputChunk，或用 next_frame() 保留原始 OutputSchema / ControllerOutputChunk 身份。读到终止块、END_FRAME、通道关闭或丢弃流时会触发订阅、task writer 和 stream ref 清理。\n\n'
      + '入口选择：已有 Arc<TaskScopedAgentSessionApi> 时使用 stream；JNI 等只有 &Session 的调用方使用 stream_via_controller，后者会内部构造 task-scoped session，并从 inputs 把 deviceId 写入会话 env / state。固有 stream 不做这一步，调用方应传入已准备好的 session。BaseAgent::stream 当前返回空流，不可替代这两个入口。\n\n'
      + 'stream_modes 细节：Some(非空 modes) 会确保 session 存在对应 writer；stream_via_controller 中，Some(非空 modes) 用于远端 DA 输出，None 或空 modes 用于 SA 前端 SSE 并开启 agent-event emitter，两种语义不应合并。',
    detailLinks: {
      DuplexReActAgent: 'type-duplex-react-agent',
      TaskScopedAgentSessionApi: 'type-task-scoped-agent-session-api',
      StreamMode: 'type-stream-mode',
      ParallelControllerStream: 'type-parallel-controller-stream',
      InputEvent: 'type-input-event',
      DuplexController: 'type-duplex-controller',
      ParallelEventQueue: 'type-parallel-event-queue',
      RoutingEventHandler: 'type-routing-event-handler',
      ReActTaskExecutor: 'type-react-task-executor',
      ReactLoop: 'type-react-loop',
      OutputSchema: 'type-output-schema',
      Session: 'type-session',
      'BaseAgent::stream': { id: 'type-base-agent', method: 'stream(inputs, session)' },
    },
    request: [
      { name: 'self', type: '&Arc<DuplexReActAgent>', required: true, desc: '必须在 Arc 共享的 agent 上调用，以便返回流持有 Controller 生命周期', typeLinks: { DuplexReActAgent: 'type-duplex-react-agent' } },
      { name: 'inputs', type: 'serde_json::Value', required: true, desc: '只接受 JSON String 或 Object；ReAct 常见形式是 {"query":"..."}，内部转为 InputEvent', descLinks: { InputEvent: 'type-input-event' } },
      { name: 'session', type: 'Arc<TaskScopedAgentSessionApi>', required: true, desc: '已创建的 task 级会话门面；并行路径使用它按 task_id 路由输出', link: 'type-task-scoped-agent-session-api' },
      { name: 'stream_modes', type: 'Option<Vec<StreamMode>>', required: true, desc: 'Some 显式指定 Output / Trace / Custom；None 保留 session 已有模式', typeLinks: { StreamMode: 'type-stream-mode' } },
    ],
    response: [
      { name: 'Ok(stream)', type: 'ParallelControllerStream', desc: '已打开的异步控制器流；调用 next().await 或 next_frame().await 消费', link: 'type-parallel-controller-stream' },
      { name: 'Err(error)', type: 'BaseError', desc: '输入类型错误、session receiver 已被取走、订阅 / 事件发布失败等' },
    ],
    methodsTitle: '输出消费方式',
    methods: [
      { name: 'stream.next()', params: '无', returns: 'Result<Option<ControllerOutputChunk>, BaseError>', desc: '把原始非 controller frame 也包装成 ControllerOutputChunk，适合只需统一 chunk 形状的消费方' },
      { name: 'stream.next_frame()', params: '无', returns: 'Result<Option<StreamFrame>, BaseError>', desc: '保留 Raw(OutputSchema) 与 Chunk(ControllerOutputChunk) 的区别；前端 / JNI 边界需按原始 frame 类型过滤时使用', descLinks: { OutputSchema: 'type-output-schema' } },
    ],
    examples: [
      {
        text: '基本用法：显式创建包含 Output writer 的 TaskScopedAgentSessionApi，然后持续读取直到 None。',
        links: { TaskScopedAgentSessionApi: 'type-task-scoped-agent-session-api', Output: 'type-stream-mode' },
        code: 'use std::sync::Arc;\n'
          + 'use serde_json::json;\n'
          + 'use openjiuwen_core::duplexagent::DuplexReActAgent;\n'
          + 'use openjiuwen_core::duplexagent::react::ReactRuntimeConfig;\n'
          + 'use openjiuwen_core::session::agent_session::AgentCard as SessionAgentCard;\n'
          + 'use openjiuwen_core::session::{TaskScopedAgentSessionApi, stream::StreamMode};\n'
          + 'use openjiuwen_core::single_agent::{agent_card::AgentCard, react_agent_config::ReActAgentConfig};\n\n'
          + 'let card = AgentCard::new("travel-agent", "Travel Agent", "出行助手");\n'
          + 'let session_card = SessionAgentCard::Base(card.base.clone());\n\n'
          + 'let mut react = ReActAgentConfig::new();\n'
          + 'react.configure_model_client("OpenAI", "${API_KEY}", "https://example.com/v1", "model-name", false);\n'
          + 'let runtime = ReactRuntimeConfig::new(react, "你是一名出行助手。");\n'
          + 'let agent = DuplexReActAgent::new(card, runtime, None).await?;\n\n'
          + 'let session = Arc::new(TaskScopedAgentSessionApi::create_with_stream_modes(\n'
          + '    Some("conversation-001"),\n'
          + '    None,\n'
          + '    session_card,\n'
          + '    vec![StreamMode::Output],\n'
          + '));\n\n'
          + 'let mut stream = agent\n'
          + '    .stream(\n'
          + '        json!({"query": "查询上海明天的天气"}),\n'
          + '        Arc::clone(&session),\n'
          + '        Some(vec![StreamMode::Output]),\n'
          + '    )\n'
          + '    .await?;\n\n'
          + 'while let Some(chunk) = stream.next().await? {\n'
          + '    println!("{chunk:?}");\n'
          + '}\n\n'
          + '// 不再使用会话时显式释放持久化与订阅资源。\n'
          + 'agent.release_session("conversation-001").await;',
      },
      {
        text: '如果边界层必须区分原始 LLM OutputSchema 与 ControllerOutputChunk，使用 next_frame() 而不是 next()。',
        links: { OutputSchema: 'type-output-schema' },
        code: 'use openjiuwen_core::duplexagent::duplex_controller::StreamFrame;\n\n'
          + 'while let Some(frame) = stream.next_frame().await? {\n'
          + '    match frame {\n'
          + '        StreamFrame::Raw(schema) => { /* llm_output / trace / custom */ }\n'
          + '        StreamFrame::Chunk(chunk) => { /* processing / task_completion / task_failed */ }\n'
          + '    }\n'
          + '}',
      },
    ],
  },

  {
    id: 'fn-duplex-react-agent-invoke-controller',
    module: '外部接口',
    name: 'DuplexReActAgent::invoke_controller（批量执行）',
    method: '函数',
    path: 'crates/openjiuwen-core/src/duplexagent/duplex_react_agent.rs:259',
    summary: '把一次输入交给 DuplexController，等待流结束并收集为 ControllerOutput。',
    detail: '方法签名：invoke_controller(&self, inputs: Value, session: &Session) -> Result<ControllerOutput, BaseError>。\n\n'
      + '该方法是 BaseAgent::invoke 的核心实现：先把 inputs 转成 InputEvent，再根据普通 Session 的 session_id 和 Agent 的 BaseCard 创建新的 TaskScopedAgentSessionApi，并从 inputs 把 deviceId 写入新会话的 env / state，最后调用 DuplexController::invoke。Controller::invoke 实际会打开并行流、读完全部 chunk，并构造 task_completion ControllerOutput。\n\n'
      + '与 stream 的区别：invoke_controller 在返回前等待整条流结束，适合 RPC / 批量调用；stream 立即返回 ParallelControllerStream，适合 SSE、UI 逐块展示和长时间异步任务。',
    detailLinks: {
      DuplexReActAgent: 'type-duplex-react-agent',
      'BaseAgent::invoke': { id: 'type-base-agent', method: 'invoke(inputs, session)' },
      InputEvent: 'type-input-event',
      TaskScopedAgentSessionApi: 'type-task-scoped-agent-session-api',
      DuplexController: 'type-duplex-controller',
      stream: 'fn-duplex-react-agent-stream',
      ParallelControllerStream: 'type-parallel-controller-stream',
      Session: 'type-session',
    },
    request: [
      { name: 'inputs', type: 'serde_json::Value', required: true, desc: 'JSON String 或 Object；其他 JSON 类型会在 InputEvent::from_user_input 报错', descLinks: { InputEvent: 'type-input-event' } },
      { name: 'session', type: '&Session', required: true, desc: '普通 session 引用；当前 Rust 路径只传递 session_id，内部总是新建 task-scoped agent session', typeLinks: { Session: 'type-session' } },
    ],
    response: [
      { name: 'Ok(output)', type: 'ControllerOutput', desc: 'type 为 task_completion，data 为本次流收集的 ControllerOutputChunk 列表；每个 chunk 内含 ControllerOutputPayload', descLinks: { ControllerOutputPayload: 'type-controller-output-payload' } },
      { name: 'Err(error)', type: 'BaseError', desc: '非法 inputs、Controller 启动、订阅、事件发布或执行错误' },
    ],
    examples: [
      {
        text: '假设 agent 已按 DuplexReActAgent::new 构造完成，批量调用只需传入普通 Session；该调用会等到所有块收集完成。',
        links: { 'DuplexReActAgent::new': 'fn-chain-build-agent', Session: 'type-session' },
        code: 'use openjiuwen_core::session::session::Session;\n'
          + 'use serde_json::json;\n\n'
          + 'let session = Session::new(Some("conversation-001"));\n'
          + 'let output = agent\n'
          + '    .invoke_controller(\n'
          + '        json!({"query": "总结今天的任务"}),\n'
          + '        &session,\n'
          + '    )\n'
          + '    .await?;\n\n'
          + 'println!("{output:?}");',
      },
    ],
  },

  {
    id: 'type-duplex-ability-manager',
    module: '内部类',
    name: 'DuplexAbilityManager（duplex 能力管理器）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/duplexagent/duplex_ability_manager.rs:88',
    summary: 'duplex 的统一能力目录和执行入口：在基础注册表上增加 rail、并行工具调用、A2A 与 MCP 异步任务分发。',
    detail: 'DuplexAbilityManager 是 DuplexReActAgent 持有的真实 AbilityManager，也是 ReactLoop 执行模型 ToolCall 时使用的统一入口；Controller、执行器和循环共享同一实例。\n\n'
      + '能力管理：\n'
      + '1. base 保存工具卡、工具实例、workflow、子 Agent 卡和 MCP server 配置；add / add_tool / add_agent / add_workflow / add_mcp_server 是薄转发；\n'
      + '2. list_tool_info 合并 base 与 shared_tool_cards，并按名称去重后向模型暴露 ToolInfo；add_tool_shared 只迟注册 schema，工具实例仍需由资源管理器提供；\n'
      + '3. execute 接收一个或多个 ToolCall。缺省依次执行；启用 parallel_tool_execution_enabled 后用 join_all 并发执行，并保持返回结果与调用顺序一致。\n\n'
      + '单次调用流程：为 ToolCall 构造独立 AgentCallbackContext → 注入远程 Agent 缺省参数 → 触发 BeforeToolCall rail → 重新读取可能被 rail 改写的参数 → 按能力类型分发 → 写回 tool_result / ToolMessage / MCP response_meta → 触发 AfterToolCall；异常路径触发 OnToolException。rail 的 extra 最终合并回父 ReAct 上下文。\n\n'
      + '分发规则：本地 Tool 直接调用工具实例；Workflow 回退基础的同名 Tool 解析路径；子 Agent 优先走远程 A2A 流式执行、不可用时回退基础分发；MCP server 名本身不可执行，未直接命中能力时会按工具名解析具体 MCP Tool，再查询全局资源注册表。DuplexMcpToolAdapter 还负责 AsyncMcpTool 缓存、AsyncTaskKwargs、MCP 结果 sink、进度与提示词配置。工具中断会被保留为特殊结果，让 ReactLoop 进入挂起/恢复语义，而不是把整轮直接判为失败。',
    detailLinks: {
      DuplexReActAgent: 'type-duplex-react-agent',
      ReactLoop: 'type-react-loop',
      ToolCall: 'type-tool-call',
      AgentCallbackContext: 'type-agent-callback-context',
      BeforeToolCall: 'type-agent-callback-event',
      AfterToolCall: 'type-agent-callback-event',
      OnToolException: 'type-agent-callback-event',
      DuplexMcpToolAdapter: 'type-duplex-mcp-tool-adapter',
      AsyncMcpTool: 'type-async-mcp-tool',
      AsyncTaskKwargs: { id: 'type-async-mcp-tool', def: 'AsyncTaskKwargs' },
    },
    fresh: true,
    reviewed: true,
    request: [],
    response: [],
    fields: [
      { name: 'base', type: 'BaseAbilityManager', typeLinks: { BaseAbilityManager: 'type-base-ability-manager' }, desc: '基础能力元数据与本地工具实例注册表' },
      { name: 'parallel_tool_execution_enabled', type: 'AtomicBool', desc: '同一模型响应中的多个 ToolCall 是否并行执行；缺省 false' },
      { name: 'mcp_tool_adapter', type: 'DuplexMcpToolAdapter', typeLinks: { DuplexMcpToolAdapter: 'type-duplex-mcp-tool-adapter' }, desc: 'MCP 工具解析、异步 task kwargs、缓存、结果 sink 与提示词配置' },
      { name: 'shared_tool_cards', type: 'Mutex<HashMap<String, ToolCard>>', typeLinks: { ToolCard: 'type-tool-card' }, desc: 'Agent 已被 Arc 共享后仍可迟注册的工具 schema；不保存可执行实例' },
    ],
    methods: [
      { name: 'new()', params: '无', returns: 'Self', desc: '创建空基础注册表、关闭并行工具执行，并初始化 MCP 适配器' },
      { name: 'base() / base_mut()', params: '无', returns: '&BaseAbilityManager / &mut BaseAbilityManager', returnsLinks: { BaseAbilityManager: 'type-base-ability-manager' }, desc: '访问内嵌基础注册表' },
      { name: 'add(card) / add_tool(tool)', params: 'ToolCard / Arc<dyn Tool>', paramsLinks: { ToolCard: 'type-tool-card', Tool: 'type-tool-trait' }, returns: 'AddAbilityResult', desc: '注册工具 schema，或同时注册 schema 与可执行工具实例' },
      { name: 'add_agent(card) / add_workflow(workflow) / add_mcp_server(config)', params: 'AgentCard / Value / McpServerConfig', paramsLinks: { AgentCard: 'type-agent-card', McpServerConfig: 'type-mcp-server-config' }, returns: 'AddAbilityResult', desc: '向基础注册表加入其他能力描述' },
      { name: 'add_tool_shared(card)', params: 'ToolCard', paramsLinks: { ToolCard: 'type-tool-card' }, returns: '()', desc: '使用 &self 迟注册工具卡；只让 LLM 看见 schema，不提供工具实例' },
      { name: 'get_ability(name) / list_all()', params: '&str / 无', returns: 'Option<Ability> / Vec<Ability>', desc: '按名称查询能力或列出全部注册项' },
      { name: 'list_tool_info()', params: '无', returns: 'Vec<ToolInfo>', returnsLinks: { ToolInfo: 'type-tool-info' }, desc: '合并基础工具与迟注册工具卡，按名称去重后提供给模型' },
      { name: 'set_parallel_tool_execution_enabled(enabled) / is_parallel_tool_execution_enabled()', params: 'bool / 无', returns: '() / bool', desc: '切换或读取多 ToolCall 并行执行开关' },
      { name: 'execute(ctx, tool_calls, session, tag)', params: '&AgentCallbackContext, &[ToolCall], Option<&Session>, Option<&str>', paramsLinks: { AgentCallbackContext: 'type-agent-callback-context', ToolCall: 'type-tool-call', Session: 'type-session' }, returns: 'Vec<ToolExecutionEntry>', desc: '带 rail 的多工具执行入口；并行模式使用 join_all，但结果顺序不变' },
      { name: 'execute_single_tool_call(tool_call, session, tag)', params: '&ToolCall, Option<&Session>, Option<&str>', paramsLinks: { ToolCall: 'type-tool-call', Session: 'type-session' }, returns: 'Result<ToolExecutionEntry, AbilityExecutionError>', desc: '无父 callback context 的单工具入口；仍会构造 MCP kwargs 并按名称分发' },
      { name: 'set/get_mcp_async_task_result_sink(...)', params: 'Option<Arc<dyn McpAsyncTaskResultSink>>', paramsLinks: { McpAsyncTaskResultSink: 'type-mcp-async-task-result-sink' }, returns: '() / Option<Arc<dyn McpAsyncTaskResultSink>>', returnsLinks: { McpAsyncTaskResultSink: 'type-mcp-async-task-result-sink' }, desc: '设置或读取 MCP 异步任务结果接收方' },
      { name: 'set/get_mcp_async_task_prompt_config(...)', params: 'McpAsyncTaskPromptConfig', paramsLinks: { McpAsyncTaskPromptConfig: 'type-mcp-async-task-prompt-config' }, returns: '() / McpAsyncTaskPromptConfig', returnsLinks: { McpAsyncTaskPromptConfig: 'type-mcp-async-task-prompt-config' }, desc: '设置或读取 MCP 异步任务提示词配置' },
      { name: 'resolve_task_client_capabilities(tool_name, agent_tag)', params: '&str, Option<&str>', returns: 'Option<Arc<dyn McpTaskClientCapabilities>>', desc: '按 MCP 工具名解析恢复任务所需的 task client 能力' },
    ],
    methodsNote: 'add_tool_shared 只有 ToolCard，没有 Tool 实例；若资源注册表中也不存在同名实例，模型虽然能生成该 ToolCall，执行时仍会得到 not found。',
    methodsNoteLinks: { ToolCard: 'type-tool-card', ToolCall: 'type-tool-call' },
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
    summary: '基础能力注册表及 AbilityManager 默认实现：保存四类能力，向模型暴露工具 schema，并串行执行本地工具。',
    detail: 'BaseAbilityManager 同时承担“能力元数据目录”和 AbilityManager 的基础执行实现，也是 DuplexAbilityManager.base 的内嵌基础。\n\n'
      + '注册表分为五部分：tools 保存 ToolCard；tool_instances 保存当前 Agent 私有的可执行 Tool；workflows 保存 opaque workflow 描述；agents 保存子 AgentCard；mcp_servers 保存 opaque MCP server 配置。Ability 枚举统一表示 Tool / Workflow / Agent / Mcp 四类注册项，键名优先取 name，空时回退 id。\n\n'
      + 'add(card) 只注册 ToolCard，供 list_tool_info 向模型展示；add_tool(tool) 同时注册卡片和实例。execute 收到 ToolCall 后按名称先查 tool_instances，再查 Runner::global() 的全局工具注册表，逐个调用 Tool.invoke；参数 JSON 解析失败时回退空对象，并把 tool_call id 写入 _ojw_host_tool_call_id。成功和失败都会生成对应 ToolMessage。\n\n'
      + '边界说明：当前基础 Rust 实现虽然可以保存 Workflow、Agent 和 MCP 配置，但 execute / execute_single_tool_call 的实际执行主干仍是“按名称解析 Tool 实例”。DuplexAbilityManager 在此之上补充 rail、远程 Agent 与 MCP 分发，但其 Workflow 分支当前也只是回退到基础的同名 Tool 解析路径；因此“已注册能力元数据”不必然表示对应能力已经具有独立执行通路。',
    detailLinks: {
      DuplexAbilityManager: 'type-duplex-ability-manager',
      ToolCard: 'type-tool-card',
      Tool: 'type-tool-trait',
      AgentCard: 'type-agent-card',
      ToolCall: 'type-tool-call',
    },
    fresh: true,
    reviewed: true,
    request: [],
    response: [],
    fields: [
      { name: 'tools', type: 'HashMap<String, ToolCard>', desc: '供模型查看的工具卡；不保证对应实例存在', typeLinks: { ToolCard: 'type-tool-card' } },
      { name: 'tool_instances', type: 'HashMap<String, Arc<dyn Tool>>', desc: '当前 Agent 私有的可执行工具实例', typeLinks: { Tool: 'type-tool-trait' } },
      { name: 'workflows', type: 'HashMap<String, serde_json::Value>', desc: 'workflow 描述；Rust 当前以 opaque JSON 保存' },
      { name: 'agents', type: 'HashMap<String, AgentCard>', desc: '子 Agent 的身份卡和工具 schema', typeLinks: { AgentCard: 'type-agent-card' } },
      { name: 'mcp_servers', type: 'HashMap<String, serde_json::Value>', desc: 'MCP server 配置；Rust 当前以 opaque JSON 保存' },
    ],
    methods: [
      { name: 'new()', params: '无', returns: 'Self', desc: '创建五个空注册表' },
      { name: 'add(card)', params: 'ToolCard', paramsLinks: { ToolCard: 'type-tool-card' }, returns: 'AddAbilityResult', desc: '只注册工具卡；同名卡已存在时不覆盖并返回 added=false' },
      { name: 'add_tool(tool)', params: 'Arc<dyn Tool>', paramsLinks: { Tool: 'type-tool-trait' }, returns: 'AddAbilityResult', desc: '同时写入 ToolCard 和可执行工具实例；同名项会被替换' },
      { name: 'add_ability(ability)', params: 'Ability', returns: 'AddAbilityResult', desc: '按 Tool / Workflow / Agent / Mcp 变体写入对应注册表' },
      { name: 'add_workflow(workflow) / add_agent(card) / add_mcp_server(config)', params: 'Value / AgentCard / Value', paramsLinks: { AgentCard: 'type-agent-card' }, returns: 'AddAbilityResult', desc: '注册 workflow、子 Agent 或 MCP server 元数据' },
      { name: 'remove(name) / remove_ability(name)', params: '&str', returns: 'bool', desc: 'remove 仅删除工具；remove_ability 跨四类能力删除第一个命中项' },
      { name: 'get_ability(name)', params: '&str', returns: 'Option<Ability>', desc: '依次从工具、workflow、Agent、MCP 注册表查询并返回克隆值' },
      { name: 'list() / list_all()', params: '无', returns: 'Vec<&String> / Vec<Ability>', desc: '列出工具名称，或列出四类能力的完整快照' },
      { name: 'list_tool_info()', params: '无', returns: 'Vec<ToolInfo>', returnsLinks: { ToolInfo: 'type-tool-info' }, desc: 'AbilityManager 实现：当前只把 tools 中的 ToolCard 投影为模型可见 ToolInfo' },
      { name: 'execute(ctx, tool_calls, session, tag)', params: '&AgentCallbackContext, &[ToolCall], Option<&Session>, Option<&str>', paramsLinks: { AgentCallbackContext: 'type-agent-callback-context', ToolCall: 'type-tool-call', Session: 'type-session' }, returns: 'Vec<ToolExecutionEntry>', desc: '串行执行工具调用；当前基础实现不使用 ctx、session 和 tag' },
      { name: 'execute_single_tool_call(tool_call, session, tag)', params: '&ToolCall, Option<&Session>, Option<&str>', paramsLinks: { ToolCall: 'type-tool-call', Session: 'type-session' }, returns: 'Result<ToolExecutionEntry, AbilityExecutionError>', desc: '单工具执行：先查私有实例，再查全局 Runner；找不到或调用失败时返回 AbilityExecutionError' },
      { name: 'set_tool_description(...) / set_context_engine(...)', params: '工具名与描述 / Option<ContextEngine>', paramsLinks: { ContextEngine: 'type-context-engine' }, returns: '()', desc: '当前 Rust 基础实现保留的兼容入口，函数体不修改状态' },
    ],
    methodsNote: '只调用 add(card) 时，模型能看到工具 schema，但执行阶段仍需要 tool_instances 或 Runner::global() 中存在同名 Tool。',
    methodsNoteLinks: { Tool: 'type-tool-trait' },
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
    summary: 'rail 回调事件枚举：invoke / model / tool 三族共 10 个事件点（其中 8 个有 AgentRail hook）。',
    detail: 'rail 回调事件枚举（AgentCallbackContext.event 的取值，fire 逐事件触发注册 rails）：\n'
      + '三族 10 个事件点：invoke 族（BeforeInvoke / AfterInvoke）、model 族（BeforeModelCall / AfterModelCall / OnModelException）、tool 族（BeforeToolCall / AfterToolCall / OnToolException）、附加 2 个无 AgentRail hook 的任务迭代事件（BeforeTaskIteration / AfterTaskIteration——只用于内部循环节奏，rail 收不到）。\n\n'
      + '每个事件的 payload（inputs）不同：invoke → InvokeInputs；model → ModelCallInputs；tool → ToolCallInputs（跨 rail/JNI 边界统一序列化为 serde_json::Value）。',
    detailLinks: { AgentCallbackContext: 'type-agent-callback-context', AgentRail: 'type-agent-rail', InvokeInputs: 'type-invoke-inputs', ModelCallInputs: 'type-model-call-inputs', ToolCallInputs: 'type-tool-call-inputs' },
    fresh: true,
    noIo: true,
    request: [],
    response: [],
    fieldsTitle: '事件点（10 个变体）',
    fields: [
      { name: 'BeforeInvoke / AfterInvoke', type: 'invoke 族', desc: 'invoke 前后（payload：InvokeInputs）' },
      { name: 'BeforeModelCall / AfterModelCall', type: 'model 族', desc: '模型调用前后（payload：ModelCallInputs；Before 阶段 response 无）' },
      { name: 'OnModelException', type: 'model 族', desc: '模型异常（rail 可 request_retry）' },
      { name: 'BeforeToolCall / AfterToolCall', type: 'tool 族', desc: '工具调用前后（payload：ToolCallInputs）' },
      { name: 'OnToolException', type: 'tool 族', desc: '工具异常（rail 可 request_retry）' },
      { name: 'BeforeTaskIteration / AfterTaskIteration', type: '附加（无 AgentRail hook）', desc: '任务迭代节奏事件——rail 收不到，仅内部循环使用' },
    ],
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
      + '并行路径产出多会话并行合并的事件流；非并行路径单流直出。调用方按 OutputSchema 消费。\n\n'
      + '并行/非并行的语义差异（parallel 标志）：并行路径抑制 ALL_TASKS_PROCESSED 块，以 task_completion / task_interaction / task_failed（task_id 匹配 stream_task_id）为终结信号；非并行路径以 ALL_TASKS_PROCESSED 为终结信号且不 pin 流引用。\n\n'
      + '消费方式：next()（hasNext+next 合并的异步拉取，非控制器帧包成合成 wrapper chunk）或 next_frame()（保帧拉取，raw llm_output 增量原样透传——demo 边界 SSE 区分依赖帧身份）。',
    detailLinks: { OutputSchema: 'type-output-schema', DuplexController: 'type-duplex-controller', next: { id: 'type-parallel-controller-stream', method: 'next()' }, next_frame: { id: 'type-parallel-controller-stream', method: 'next_frame()' } },
    fresh: true,
    fields: [
      { name: 'rx', type: 'ReceiverStream<OutputSchema>', typeLinks: { OutputSchema: 'type-output-schema' }, desc: '会话流接收器（从 writer manager 取出，单消费者）' },
      { name: 'controller', type: 'Arc<DuplexController>', typeLinks: { DuplexController: 'type-duplex-controller' }, desc: '所属控制器' },
      { name: 'agent_id', type: 'String', desc: '所属 agent' },
      { name: 'session_id', type: 'String', desc: '会话 id' },
      { name: 'stream_task_id', type: 'String', desc: '并行模式的流任务 id（终结信号按此匹配；非并行路径为空串）' },
      { name: 'parallel', type: 'bool', desc: '是否并行模式（决定 ALL_TASKS_PROCESSED 抑制与终结信号语义）' },
      { name: 'next_item', type: 'Option<ControllerOutputChunk>', typeLinks: { ControllerOutputChunk: 'type-controller-output-chunk' }, desc: '缓冲的下一项（None = 尚未拉取）' },
      { name: 'done', type: 'bool', desc: '流是否已结束' },
      { name: 'finish_after_next', type: 'bool', desc: '缓冲项是否为终结块——先产出一次再结束' },
    ],
    methods: [
      { name: 'new(rx, controller, agent_id, session_id, stream_task_id)', params: 'mpsc::Receiver<OutputSchema>, Arc<DuplexController>, String, String, String', paramsLinks: { OutputSchema: 'type-output-schema', DuplexController: 'type-duplex-controller' }, returns: 'Self', desc: '（crate 内）并行模式构造' },
      { name: 'new_non_parallel(rx, controller, agent_id, session_id)', params: 'mpsc::Receiver<OutputSchema>, Arc<DuplexController>, String, String', paramsLinks: { OutputSchema: 'type-output-schema', DuplexController: 'type-duplex-controller' }, returns: 'Self', desc: '（crate 内）非并行模式构造：stream_task_id 为空串，终结信号 ALL_TASKS_PROCESSED，不 pin 流引用' },
      { name: 'with_mode(...)', params: 'rx, controller, agent_id, session_id, stream_task_id, parallel', returns: 'Self', desc: '【私有】统一构造入口：包装 ReceiverStream、初始化 next_item=None / done=false / finish_after_next=false' },
      { name: 'next()', params: '无', returns: 'Result<Option<ControllerOutputChunk>, BaseError>', returnsLinks: { ControllerOutputChunk: 'type-controller-output-chunk' }, desc: '（pub async）合并 hasNext+next 的异步拉取：返回下一块，流结束返回 Ok(None)；suppress 块跳过；终结块产出一次后结束；非控制器帧包成合成 wrapper chunk——需要帧身份契约用 next_frame' },
      { name: 'next_frame()', params: '无', returns: 'Result<Option<StreamFrame>, BaseError>', returnsLinks: { StreamFrame: { id: 'type-parallel-controller-stream', def: 'StreamFrame' } }, desc: '（pub async）保帧拉取：仅 ControllerOutputChunk 重建，其他项原样透传（StreamFrame::Raw）——raw llm_output 增量不变成合成块，demo 边界按帧身份过滤依赖此语义', descLinks: { StreamFrame: { id: 'type-parallel-controller-stream', def: 'StreamFrame' }, ControllerOutputChunk: 'type-controller-output-chunk' } },
      { name: 'finish_stream()', params: '无', returns: '()', desc: '【私有】终结流：done 置位（幂等，重复调用 no-op）→ spawn run_finish_cleanup 后台清理' },
      { name: 'run_finish_cleanup(controller, agent_id, session_id, stream_task_id, parallel)', params: '&Arc<DuplexController>, &str, &str, &str, bool', paramsLinks: { DuplexController: 'type-duplex-controller' }, returns: '()', desc: '【私有】共享清理体（finish_stream 与 Drop 共用）：并行路径从调度器解析 task-scoped session → release_stream_ref（解绑+注销+cleanup_session/cleanup_task），会话已消失时降级为引用释放+退订防计数泄漏；非并行路径无引用可释放，直接 cleanup_session（移除任务+保存 task-manager 状态+退订+丢调度器会话）' },
      { name: 'drop()', params: '无', returns: '无', desc: 'Drop 实现：流未结束（done=false）时 done 置位并 spawn run_finish_cleanup（Drop 不能 await，故清理体 spawn）；已结束则 no-op——消费方提前丢弃流也能触发与 finish_stream 相同的清理' },
    ],
    defsTitle: '相关定义',
    defs: [
      {
        name: 'StreamFrame',
        path: 'crates/openjiuwen-core/src/duplexagent/duplex_controller.rs:1217',
        desc: '流帧的两种形态（next_frame 的返回项）：Chunk = 真实 controller_output 帧解析出的类型化块；Raw = 其他帧（llm_output / agent_stream_event 等）原样保留。into_chunk() 展平：Chunk 原样返回；Raw 包成合成 wrapper chunk（index=0、type_ 取原帧 type_、data=[DataFrame::json(payload)]、metadata=None）——next() 历史上就是这样包装非控制器帧的。需要区分帧身份的调用方（demo 边界 SSE 过滤）用 next_frame 直接 match 枚举。',
        descLinks: { ControllerOutputChunk: 'type-controller-output-chunk', OutputSchema: 'type-output-schema', next_frame: { id: 'type-parallel-controller-stream', method: 'next_frame()' }, next: { id: 'type-parallel-controller-stream', method: 'next()' } },
        code: 'pub enum StreamFrame {\n    /// 真实 controller_output 帧，解析成类型化 chunk\n    Chunk(ControllerOutputChunk),\n    /// 其他帧（llm_output、agent_stream_event…）原样保留\n    Raw(OutputSchema),\n}',
        codeLinks: { ControllerOutputChunk: 'type-controller-output-chunk', OutputSchema: 'type-output-schema' },
      },
    ],
  },
{
    id: 'type-agent-session',
    module: '内部类',
    name: 'AgentSession（agent 会话）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/session/agent_session.rs:123',
    summary: '高级会话体系的内部资源容器：统一持有配置、状态、流、回调、追踪、checkpointer 和 Agent 身份。',
    detail: 'AgentSession 是 AgentSessionApi.inner 持有的内部运行资源容器，不是用户侧生命周期门面，也不负责执行模型、工具或 ReAct 循环。Rust 通过 Arc<AgentSession>，再经 AgentSessionApi / TaskScopedAgentSessionApi 让 DuplexController、ReactLoop、流事件发射器和 ContextEngine 相关保存路径间接共享同一套会话基础设施。\n\n'
      + '层级关系：TaskScopedAgentSessionApi 负责 task 级 writer 路由、attrs 和 hooks；其内嵌 AgentSessionApi 负责 pre_run / post_run / interact 及幂等运行状态；AgentSession 位于最底层，真正拥有 Config、SessionState、StreamWriterManager、CallbackManager、Tracer、SharedCheckpointer、根 TraceAgentSpan 和会话层 AgentCard。\n\n'
      + '构造过程：new 根据 stream_modes 创建 StreamWriterManager；创建空 SessionState 和 CallbackManager；用二者初始化 Tracer；建立无父节点的根 Agent span；采用显式 checkpointer 或进程默认 checkpointer。None 流模式会预注册 Output / Trace / Custom，Some(modes) 只按给定集合建立默认 writer。\n\n'
      + '身份与状态：agent_id 优先读取 Config.agent_config 元数据，缺失时回退到 AgentCard.id；name / description 来自 AgentCard。current_operator_id 用于 tracing 和执行归因。Config 与 SessionState 采用 Arc 加内部锁，可由多个运行组件共享修改。\n\n'
      + '流与观测：AgentSession 自身公开 StreamWriterManager，而标准、trace、custom 的便捷写入位于 AgentSessionApi。Tracer 在构造时绑定 StreamWriterManager 和 CallbackManager，根 TraceAgentSpan 是后续 workflow / component span 的父节点。缺少某种模式 writer 时，对应门面写入通常是无输出的 Ok；Custom 还会回退到 Output writer。\n\n'
      + '持久化边界：AgentSession 实现 CheckpointSession 和 BaseSession，使 checkpointer、workflow、tracer 等内部模块能取得 session id、state、config、writer 和根 span；但模型消息由 ModelContext / ContextEngine 管理，所以 pre_run、post_run 和 snapshot_builder 都属于外层 AgentSessionApi。ContextEngine.save_contexts_for_agent_session 会从门面取出本对象，再读取 session id 与 checkpointer。\n\n'
      + '派生 workflow：create_workflow_session 会复制当前全局状态作为 WorkflowSession 的初始状态，并让新 workflow 以当前 Arc<AgentSession> 为 parent，从父会话继承 session id、Config 和 checkpointer。它不同于 AgentSessionApi.create_workflow_session 返回的轻量 WorkflowSessionApi holder。\n\n'
      + '它也不同于基础 Session：Session 是 Runner / BaseAgent 普通调用链使用的独立具体结构体；AgentSession 是 duplex/高级会话链中由 AgentSessionApi 包装的内部对象，两者是兄弟模型，不是继承关系。',
    detailLinks: {
      AgentSessionApi: 'type-agent-session-api',
      TaskScopedAgentSessionApi: 'type-task-scoped-agent-session-api',
      DuplexController: 'type-duplex-controller',
      ReactLoop: 'type-react-loop',
      '流事件发射器': 'type-stream-emitter',
      Config: 'type-config',
      SessionState: 'type-session-state',
      StreamWriterManager: 'type-stream-writer-manager',
      CallbackManager: 'type-callback-manager',
      Tracer: 'type-tracer',
      SharedCheckpointer: 'type-shared-checkpointer',
      TraceAgentSpan: 'type-trace-agent-span',
      AgentCard: { id: 'type-agent-session-api', def: 'AgentCard（会话层枚举）' },
      ModelContext: 'type-model-context',
      ContextEngine: 'type-context-engine',
      'ContextEngine.save_contexts_for_agent_session': { id: 'type-context-engine', method: 'save_contexts_for_agent_session(session)' },
      Session: 'type-session',
      BaseAgent: 'type-base-agent',
      CheckpointSession: { id: 'type-agent-session', def: 'CheckpointSession（持久化最小会话视图 trait）' },
      BaseSession: { id: 'type-agent-session', def: 'BaseSession（内部基础会话 trait）' },
    },
    fresh: true,
    reviewed: true,
    request: [],
    response: [],
    fields: [
      { name: 'session_id', type: 'String', desc: '会话 id' },
      { name: 'config', type: 'Arc<Config>', typeLinks: { Config: 'type-config' }, desc: '共享会话配置：envs、Agent 元数据、callback/workflow 配置' },
      { name: 'state', type: 'Arc<SessionState>', typeLinks: { SessionState: 'type-session-state' }, desc: '线程安全的会话全局 KV' },
      { name: 'stream_writer_manager', type: 'Arc<StreamWriterManager>', typeLinks: { StreamWriterManager: 'type-stream-writer-manager' }, desc: '共享 emitter、receiver 及按 StreamMode 注册的 writer', descLinks: { StreamMode: 'type-stream-mode' } },
      { name: 'callback_manager', type: 'Arc<CallbackManager>', typeLinks: { CallbackManager: 'type-callback-manager' }, desc: '会话级回调注册与触发' },
      { name: 'tracer', type: 'Arc<Tracer>', typeLinks: { Tracer: 'type-tracer' }, desc: '已接入 writer manager 与 callback manager 的追踪器' },
      { name: 'checkpointer', type: 'SharedCheckpointer', desc: '会话状态/消息快照的共享持久化后端', typeLinks: { SharedCheckpointer: 'type-shared-checkpointer' } },
      { name: 'agent_span', type: 'TraceAgentSpan', typeLinks: { TraceAgentSpan: 'type-trace-agent-span' }, desc: '无父节点的 Agent 根 span' },
      { name: 'current_operator_id', type: 'Mutex<Option<String>>', desc: '当前 operator id；供 tracing 和归因使用' },
      { name: 'card', type: 'AgentCard', desc: '会话层身份卡兼容枚举', typeLinks: { AgentCard: { id: 'type-agent-session-api', def: 'AgentCard（会话层枚举）' } } },
    ],
    methods: [
      { name: 'new(session_id, config, checkpointer, card, stream_modes)', params: 'String, Arc<Config>, Option<SharedCheckpointer>, AgentCard, Option<Vec<StreamMode>>', paramsLinks: { Config: 'type-config', SharedCheckpointer: 'type-shared-checkpointer', AgentCard: { id: 'type-agent-session-api', def: 'AgentCard（会话层枚举）' }, StreamMode: 'type-stream-mode' }, returns: 'Self', desc: '完整构造并接好流、回调、tracer、根 span 和默认 checkpointer' },
      { name: 'with_id(session_id)', params: '&str', returns: 'Self', desc: '兼容构造：空 Config、无 card、默认 checkpointer 和全部默认流模式', descLinks: { Config: 'type-config' } },
      { name: 'session_id() / config() / state()', params: '无', returns: '&str / &Config / &SessionState', returnsLinks: { Config: 'type-config', SessionState: 'type-session-state' }, desc: '读取核心身份、配置和状态' },
      { name: 'stream_writer_manager()', params: '无', returns: '&StreamWriterManager', returnsLinks: { StreamWriterManager: 'type-stream-writer-manager' }, desc: '取得底层流管理器；直接使用 AgentSession 时由调用方选择 writer' },
      { name: 'checkpointer_typed() / checkpointer_handle()', params: '无', returns: 'SharedCheckpointer', returnsLinks: { SharedCheckpointer: 'type-shared-checkpointer' }, desc: '克隆共享 checkpointer 句柄；两个方法当前返回同一类型' },
      { name: 'card() / agent_id() / agent_name() / agent_description()', params: '无', returns: '&AgentCard / Option<String>', returnsLinks: { AgentCard: { id: 'type-agent-session-api', def: 'AgentCard（会话层枚举）' } }, desc: '读取会话卡片与解析后的 Agent 身份；id 优先配置元数据' },
      { name: 'callback_manager() / tracer() / span()', params: '无', returns: '&CallbackManager / &Tracer / &TraceAgentSpan', returnsLinks: { CallbackManager: 'type-callback-manager', Tracer: 'type-tracer', TraceAgentSpan: 'type-trace-agent-span' }, desc: '访问会话回调、追踪器和 Agent 根 span' },
      { name: 'current_operator_id() / set_current_operator_id(id)', params: '无 / Option<&str>', returns: 'Option<String> / ()', desc: '读取、设置或清除当前 operator id' },
      { name: 'create_workflow_session()', params: 'self: Arc<Self>', returns: 'WorkflowSession', desc: '以本会话为 parent，复制当前全局状态并创建内部 workflow 会话' },
    ],
    methodsNote: 'CheckpointSession trait 中需要返回借用形式的 agent_id；由于本类型的真实 agent_id 是从配置/card 动态计算出的 Option<String>，trait 视图沿用缺省 session_id，而固有 agent_id() 才返回解析后的真实 Agent id。',
    methodsNoteLinks: {
      CheckpointSession: { id: 'type-agent-session', def: 'CheckpointSession（持久化最小会话视图 trait）' },
      AgentCard: { id: 'type-agent-session-api', def: 'AgentCard（会话层枚举）' },
    },
    defsTitle: '实现的会话 trait',
    defs: [
      {
        name: 'CheckpointSession（持久化最小会话视图 trait）',
        path: 'crates/openjiuwen-core/src/session/checkpointer/mod.rs:86',
        desc: '向 checkpointer 暴露 session_id、state 和 config；workflow_id 与 agent_id 默认回退为 session_id。AgentSession 的实现只提供三个必需访问器，因此沿用这两个默认回退。',
        descLinks: { checkpointer: 'type-checkpointer', AgentSession: 'type-agent-session' },
        code: 'pub trait CheckpointSession: Send + Sync {\n    fn session_id(&self) -> &str;\n    fn state(&self) -> &dyn State;\n    fn config(&self) -> &Config;\n    fn workflow_id(&self) -> &str { self.session_id() }\n    fn agent_id(&self) -> &str { self.session_id() }\n}',
        codeLinks: { Config: 'type-config' },
      },
      {
        name: 'BaseSession（内部基础会话 trait）',
        path: 'crates/openjiuwen-core/src/session/internal.rs:54',
        desc: '继承 CheckpointSession，并补充 tracer、StreamWriterManager、CallbackManager、checkpointer、共享 state 与当前 span 等运行期能力。AgentSession 实现它后，可被 workflow、节点会话和 tracing 基础设施统一当作内部基础会话使用。',
        descLinks: { CheckpointSession: { id: 'type-agent-session', def: 'CheckpointSession（持久化最小会话视图 trait）' }, StreamWriterManager: 'type-stream-writer-manager', CallbackManager: 'type-callback-manager', AgentSession: 'type-agent-session' },
        code: 'pub trait BaseSession: CheckpointSession {\n    fn tracer(&self) -> Option<&Tracer>;\n    fn stream_writer_manager(&self) -> Option<&StreamWriterManager>;\n    fn callback_manager(&self) -> &CallbackManager;\n    fn checkpointer(&self) -> Option<&SharedCheckpointer>;\n    fn shared_state(&self) -> Arc<dyn State>;\n    // 另有 workflow / node / tracing 默认方法\n}',
        codeLinks: { CheckpointSession: { id: 'type-agent-session', def: 'CheckpointSession（持久化最小会话视图 trait）' }, Tracer: 'type-tracer', StreamWriterManager: 'type-stream-writer-manager', CallbackManager: 'type-callback-manager', SharedCheckpointer: 'type-shared-checkpointer' },
      },
    ],
    java: {
      name: 'AgentSession（extends BaseSession）',
      location: 'crates/openjiuwen-jni/java/com/openjiuwen/core/session/internal/AgentSession.java',
      def: 'crates/openjiuwen-jni/java/com/openjiuwen/core/session/internal/AgentSession.java:32',
      note: 'Java 使用抽象类继承承载 BaseSession 能力；Rust AgentSession 分别实现 BaseSession 与 CheckpointSession trait，并由 Arc 共享。',
      noteLinks: { BaseSession: { id: 'type-agent-session', def: 'BaseSession（内部基础会话 trait）' }, CheckpointSession: { id: 'type-agent-session', def: 'CheckpointSession（持久化最小会话视图 trait）' } },
    },
  },

  {
    id: 'type-data-frame',
    module: '外部数据结构',
    name: 'DataFrame（数据帧）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/controller/schema/data_frame.rs:6',
    summary: '输入数据帧枚举：Text / File（bytes 或 uri）/ Json。',
    highlight: true,
    top: 5,
    detail: '输入数据帧（InputEvent.input_data 的元素）：\n'
      + '1. Text：文本帧；\n'
      + '2. File：文件帧（name + mime_type + bytes 或 uri）；\n'
      + '3. Json：JSON 帧。',
    detailLinks: { InputEvent: 'type-input-event' },
    request: [],
    response: [],
    fields: [
      { name: 'Text', type: '{ text: String }', desc: '文本帧' },
      { name: 'File', type: '{ name, mime_type, bytes?, uri? }', desc: '文件帧' },
      { name: 'Json', type: '{ data: Value }', desc: 'JSON 帧' },
    ],
    methods: [
      { name: 'text(text)', params: '&str', returns: 'Self', desc: '文本帧构造' },
      { name: 'json(data)', params: 'serde_json::Value', returns: 'Self', desc: 'JSON 帧构造' },
      { name: 'file(name, mime)', params: '&str, &str', returns: 'Self', desc: '文件帧构造（bytes/uri 均空——占位形态）' },
      { name: 'file_with_bytes(name, mime, bytes)', params: '&str, &str, Vec<u8>', returns: 'Self', desc: '内存字节文件帧（镜像 java FileDataFrame(name, mimeType, bytes, null)）' },
      { name: 'file_with_uri(name, mime, uri)', params: '&str, &str, &str', returns: 'Self', desc: 'URI 文件帧（镜像 java FileDataFrame(name, mimeType, null, uri)）' },
      { name: 'type_name()', params: '无', returns: '&\'static str', desc: '帧类型名："text" / "file" / "json"（镜像 java getType，与 serde tag 值一致）' },
      { name: 'as_text()', params: '无', returns: 'Option<&str>', desc: 'Text 帧取文本；其他帧 None' },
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
    defsTitle: '相关定义',
    defs: [
      {
        name: 'EventInputs',
        path: 'crates/openjiuwen-core/src/single_agent/rail/mod.rs:85',
        desc: '事件输入载荷的 marker trait（Java EventInputs 空接口镜像）：InvokeInputs / ModelCallInputs / ToolCallInputs 三类事件输入都实现它；跨 rail / JNI 边界统一序列化为 serde_json::Value，三个类型化结构体是 serde (de)serializable 辅助。',
        code: 'pub trait EventInputs: Serialize {}',
      },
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
    highlight: true,
    top: 7,
    detail: 'MCP duplex 适配器（DuplexAbilityManager.mcp_tool_adapter）：\n'
      + '1. duplex_mcp_tool_cache：AsyncMcpTool 包装缓存（按工具卡 id）；\n'
      + '2. mcp_async_task_result_sink / mcp_async_task_prompt_config：异步任务结果 sink 与提示词配置；\n'
      + '3. 整个 MCP 工具分发分支：invoke_registered_tool / resolve_duplex_mcp_tool / resolve_task_client_capabilities 等。\n\n'
      + 'task 视图来源：resolve_duplex_mcp_tool / resolve_task_client_capabilities 优先取 McpTool 注册点携带的 task 视图（sse / streamable_http 门面自身的 McpTaskClientCapabilities impl，带 lock / 超时 / 重连 + 读重放）；携带视图为 None 时（stdio / openapi / playwright / 自定义 provider）才 McpTaskClient::new(client) 现包 fallback。',
    detailLinks: { DuplexAbilityManager: 'type-duplex-ability-manager', McpTaskClient: 'type-mcp-task-client', AsyncMcpTool: 'type-async-mcp-tool', McpTaskClientCapabilities: 'type-mcp-task-client-capabilities', McpTool: 'type-mcp-tool', McpServerConfig: 'type-mcp-server-config' },
    request: [],
    response: [],
    fields: [
      { name: 'duplex_mcp_tool_cache', type: 'Mutex<HashMap<String, Arc<AsyncMcpTool>>>', desc: 'AsyncMcpTool 包装缓存', typeLinks: { AsyncMcpTool: 'type-async-mcp-tool' } },
      { name: 'mcp_async_task_result_sink', type: 'Mutex<Option<Arc<dyn McpAsyncTaskResultSink>>>', desc: '异步任务结果 sink', typeLinks: { McpAsyncTaskResultSink: 'type-mcp-async-task-result-sink' } },
      { name: 'mcp_async_task_prompt_config', type: 'Mutex<McpAsyncTaskPromptConfig>', desc: '提示词配置', typeLinks: { McpAsyncTaskPromptConfig: 'type-mcp-async-task-prompt-config' } },
    ],
    methodsTitle: '主要方法',
    methods: [
      { name: 'new()', params: '无', returns: 'Self', desc: '默认构造（空缓存 + 空 sink + 默认提示词配置）' },
      { name: 'set_mcp_async_task_result_sink(sink) / get_mcp_async_task_result_sink()', params: 'Option<Arc<dyn McpAsyncTaskResultSink>> / 无', paramsLinks: { McpAsyncTaskResultSink: 'type-mcp-async-task-result-sink' }, returns: '() / Option<Arc<dyn McpAsyncTaskResultSink>>', returnsLinks: { McpAsyncTaskResultSink: 'type-mcp-async-task-result-sink' }, desc: '安装/清除或读取异步任务结果 sink' },
      { name: 'set_mcp_async_task_prompt_config(config) / get_mcp_async_task_prompt_config()', params: 'McpAsyncTaskPromptConfig / 无', paramsLinks: { McpAsyncTaskPromptConfig: 'type-mcp-async-task-prompt-config' }, returns: '() / McpAsyncTaskPromptConfig', returnsLinks: { McpAsyncTaskPromptConfig: 'type-mcp-async-task-prompt-config' }, desc: '设置/读取提示词配置' },
      { name: 'assemble_tool_kwargs(session, ctx)', params: 'Option<&Session>, Option<&AgentCallbackContext>', paramsLinks: { Session: 'type-session', AgentCallbackContext: 'type-agent-callback-context' }, returns: 'AsyncTaskKwargs', returnsLinks: { AsyncTaskKwargs: { id: 'type-async-mcp-tool', def: 'AsyncTaskKwargs' } }, desc: '（async）组装 AsyncTaskKwargs：response_meta_sink 新建共享 map、session 非空才填 kwargs.session（mcp.task 直连链要求 session）' },
      { name: 'invoke_resolved_tool(tool_call, tool_args, session, invoke_kwargs, tool)', params: '&ToolCall, &Value, Option<&Session>, &AsyncTaskKwargs, Arc<dyn Tool>', paramsLinks: { ToolCall: 'type-tool-call', Session: 'type-session', AsyncTaskKwargs: { id: 'type-async-mcp-tool', def: 'AsyncTaskKwargs' }, Tool: 'type-tool-trait' }, returns: 'ToolExecutionEntry', returnsLinks: { ToolExecutionEntry: { id: 'type-duplex-mcp-tool-adapter', def: 'ToolExecutionEntry' } }, desc: '（async）对已解析的工具执行：先 resolve_duplex_mcp_tool 升级再 invoke_tool_direct', descLinks: { resolve_duplex_mcp_tool: { id: 'type-duplex-mcp-tool-adapter', method: 'resolve_duplex_mcp_tool(tool)' } } },
      { name: 'invoke_registered_tool(tool_call, tool_args, session, invoke_kwargs, tag)', params: '&ToolCall, &Value, Option<&Session>, &AsyncTaskKwargs, Option<&str>', paramsLinks: { ToolCall: 'type-tool-call', Session: 'type-session', AsyncTaskKwargs: { id: 'type-async-mcp-tool', def: 'AsyncTaskKwargs' } }, returns: 'ToolExecutionEntry', returnsLinks: { ToolExecutionEntry: { id: 'type-duplex-mcp-tool-adapter', def: 'ToolExecutionEntry' } }, desc: '（async）注册表工具执行入口：resolve_mcp_tool_by_name 查找 → invoke_resolved_tool；找不到返回错误条目', descLinks: { resolve_mcp_tool_by_name: { id: 'type-duplex-mcp-tool-adapter', method: 'resolve_mcp_tool_by_name(base, tool_name, tag)' } } },
      { name: 'resolve_duplex_mcp_tool(tool)', params: '&Arc<dyn Tool>', paramsLinks: { Tool: 'type-tool-trait' }, returns: 'Arc<dyn Tool>', returnsLinks: { Tool: 'type-tool-trait' }, desc: '升级 McpTool → AsyncMcpTool（缓存按工具卡 id）：优先 McpTool 注册点携带的 task 视图（门面自身 impl），None 时 McpTaskClient::new 现包 fallback', descLinks: { AsyncMcpTool: 'type-async-mcp-tool', McpTaskClient: 'type-mcp-task-client' } },
      { name: 'resolve_mcp_tool_by_name(base, tool_name, tag)', params: '&BaseAbilityManager, &str, Option<&str>', paramsLinks: { BaseAbilityManager: 'type-base-ability-manager' }, returns: 'Option<Arc<dyn Tool>>', returnsLinks: { Tool: 'type-tool-trait' }, desc: '（async）按工具名解析 MCP 工具：遍历 ability 的 McpServerConfig → 复合 tool_id 查注册表（tag 命中优先），再退 get_mcp_tool', descLinks: { McpServerConfig: 'type-mcp-server-config' } },
      { name: 'resolve_task_client_capabilities(base, tool_name, agent_tag)', params: '&BaseAbilityManager, &str, Option<&str>', paramsLinks: { BaseAbilityManager: 'type-base-ability-manager' }, returns: 'Option<Arc<dyn McpTaskClientCapabilities>>', returnsLinks: { McpTaskClientCapabilities: 'type-mcp-task-client-capabilities' }, desc: '（async）resume 时 getTask 探测的 task 客户端解析：resolve_mcp_tool_by_name → McpTool 携带视图优先、fallback 现包' },
      { name: 'execute_single_tool_call(base, tool_call, tool_args, session, tag, invoke_kwargs, ability)', params: '&BaseAbilityManager, &ToolCall, &Value, Option<&Session>, Option<&str>, &AsyncTaskKwargs, Option<&Ability>', paramsLinks: { BaseAbilityManager: 'type-base-ability-manager', ToolCall: 'type-tool-call', Session: 'type-session', AsyncTaskKwargs: { id: 'type-async-mcp-tool', def: 'AsyncTaskKwargs' }, Ability: { id: 'type-duplex-mcp-tool-adapter', def: 'Ability' } }, returns: 'ToolExecutionEntry', returnsLinks: { ToolExecutionEntry: { id: 'type-duplex-mcp-tool-adapter', def: 'ToolExecutionEntry' } }, desc: '（async）单工具调用分发主入口：能力匹配 + MCP 分支（invoke_registered_tool）', descLinks: { invoke_registered_tool: { id: 'type-duplex-mcp-tool-adapter', method: 'invoke_registered_tool(tool_call, tool_args, session, invoke_kwargs, tag)' } } },
    ],
    privateMethodsTitle: '模块函数（2）',
    privateMethods: [
      { name: 'invoke_tool_direct(executable, tool_call, tool_args, session, invoke_kwargs)', params: '&Arc<dyn Tool>, &ToolCall, &Value, Option<&Session>, &AsyncTaskKwargs', paramsLinks: { Tool: 'type-tool-trait', ToolCall: 'type-tool-call', Session: 'type-session', AsyncTaskKwargs: { id: 'type-async-mcp-tool', def: 'AsyncTaskKwargs' } }, returns: 'ToolExecutionEntry', returnsLinks: { ToolExecutionEntry: { id: 'type-duplex-mcp-tool-adapter', def: 'ToolExecutionEntry' } }, desc: '（async，模块级自由函数）直接执行工具并收集 ToolExecutionEntry', descLinks: { ToolExecutionEntry: { id: 'type-duplex-mcp-tool-adapter', def: 'ToolExecutionEntry' } } },
      { name: 'get_tool_from_resource_mgr(tool_id, tag)', params: '&str, Option<&str>', returns: 'Option<Arc<dyn Tool>>', returnsLinks: { Tool: 'type-tool-trait' }, desc: '（async，模块级）从 Runner::global() ResourceMgr 按 id 查工具', descLinks: { ResourceMgr: 'type-resource-mgr' } },
    ],
    defsTitle: '相关定义',
    defs: [
      {
        name: 'Ability',
        path: 'crates/openjiuwen-core/src/single_agent/ability.rs:28',
        desc: '能力条目枚举（BaseAbilityManager 注册表元素）：Tool(ToolCard) / Workflow(JSON) / Agent(AgentCard) / Mcp(McpServerConfig JSON)。MCP 分支的分发以 Mcp 变体里的 server 配置为解析依据。',
        code: 'pub enum Ability {\n    Tool(ToolCard),\n    Workflow(serde_json::Value),\n    Agent(AgentCard),\n    Mcp(serde_json::Value),\n}',
      },
      {
        name: 'ToolExecutionEntry',
        path: 'crates/openjiuwen-core/src/single_agent/ability.rs:562',
        desc: '单工具执行结果条目（invoke_resolved_tool / invoke_registered_tool / execute_single_tool_call 的返回）：result = 工具结果 JSON；tool_message = 可选的 ToolMessage（供上下文回填）。',
        descLinks: { ToolMessage: 'type-tool-message' },
        code: 'pub struct ToolExecutionEntry {\n    pub result: serde_json::Value,\n    pub tool_message: Option<ToolMessage>,\n}',
        codeLinks: { ToolMessage: 'type-tool-message' },
      },
    ],
  },

  {
    id: 'type-agent-callback-manager',
    module: '内部类',
    name: 'AgentCallbackManager（rail 回调管理器）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/single_agent/agent_callback_manager.rs:91',
    summary: 'Agent 生命周期 hook 的注册和分发中心：统一管理 AgentRail、单事件 callback 与运行后迟注册 rail。',
    detail: 'AgentCallbackManager 是 DuplexReActAgent / BaseAgent 的进程内 rail 回调注册表。ReactLoop 和 DuplexAbilityManager 在 invoke、model、tool 的前后及异常节点触发 AgentCallbackEvent，最终由 execute(event, ctx) 将事件分发给已注册扩展。它只负责存储和分发；rail.init/uninit 以及 rail.tools() 对 BaseAbilityManager / DuplexAbilityManager 的安装或清理由 Agent 层注册/注销入口按各自实现处理。\n\n'
      + '三类存储：\n'
      + '1. rails：构造阶段通过 &mut self 注册的 Box<dyn AgentRail>；一个 rail 可实现多个 hook，未覆盖的方法是 no-op；\n'
      + '2. callbacks：绑定单个 AgentCallbackEvent 的独立 AgentCallback，优先级在注册时指定；\n'
      + '3. shared_rails：DuplexReActAgent 已放入 Arc、无法再取得 &mut self 后，通过 Mutex + &self 迟注册的 Arc<dyn AgentRail>。\n\n'
      + '触发时，Manager 先把 event 写入 AgentCallbackContext，再合并普通 rail、shared rail 和当前事件的 callback 快照，按 priority 从高到低稳定排序并逐个 await；相同优先级保持注册顺序。每个 hook 后都会应用跨 JNI rail_writeback 的 inputs / extra 等变更，使后续低优先级 hook 看见前面的处理结果。执行 shared rail 时只在克隆 Arc 快照期间持锁，不会跨 hook 的 await 持有 Mutex。\n\n'
      + '实现边界：has_hooks 对构造期 rail 只能做保守判断——只要 rails 非空，就认为每个事件可能有 hook；它当前不检查 shared_rails。clear(Some(event)) 只能移除该事件的独立 callback，无法选择性关闭某个 rail 的单一方法；clear(None) 清空 callbacks 和构造期 rails，但 shared_rails 需按注册返回的 identity key 单独注销。',
    detailLinks: {
      DuplexReActAgent: 'type-duplex-react-agent',
      BaseAgent: 'type-base-agent',
      ReactLoop: 'type-react-loop',
      DuplexAbilityManager: 'type-duplex-ability-manager',
      AgentCallbackEvent: 'type-agent-callback-event',
      AgentCallbackContext: 'type-agent-callback-context',
      BaseAbilityManager: 'type-base-ability-manager',
      AgentRail: 'type-agent-rail',
    },
    fresh: true,
    reviewed: true,
    request: [],
    response: [],
    fields: [
      { name: 'agent_id', type: 'String', desc: '所属 Agent id；Rust 进程内分发无命名冲突，当前主要用于诊断和 Java API 对齐' },
      { name: 'rails', type: 'Vec<Box<dyn AgentRail>>', typeLinks: { AgentRail: 'type-agent-rail' }, desc: '需要 &mut self 的构造期 rail，保留注册顺序' },
      { name: 'callbacks', type: 'Vec<RegisteredCallback>', desc: '单事件 callback、事件类型和优先级的注册记录' },
      { name: 'shared_rails', type: 'Mutex<Vec<Arc<dyn AgentRail>>>', typeLinks: { AgentRail: 'type-agent-rail' }, desc: 'Agent 已 Arc 共享后的迟注册 rail；执行时克隆快照后立即释放锁' },
    ],
    methods: [
      { name: 'new(agent_id)', params: 'impl Into<String>', returns: 'Self', desc: '创建空的 rail、callback 和 shared rail 注册表' },
      { name: 'register_rail(rail)', params: 'Box<dyn AgentRail>', paramsLinks: { AgentRail: 'type-agent-rail' }, returns: '&dyn AgentRail', returnsLinks: { AgentRail: 'type-agent-rail' }, desc: '使用 &mut self 保存构造期 rail；不负责 init 或附带工具注册' },
      { name: 'unregister_rail(rail) / unregister_rail_by_key(key)', params: '&dyn AgentRail / usize', paramsLinks: { AgentRail: 'type-agent-rail' }, returns: 'Option<Box<dyn AgentRail>>', returnsLinks: { AgentRail: 'type-agent-rail' }, desc: '按对象数据指针身份移除构造期 rail，返回所有权供 Agent 执行 uninit 和工具清理' },
      { name: 'register_rail_shared(rail)', params: 'Box<dyn AgentRail>', paramsLinks: { AgentRail: 'type-agent-rail' }, returns: 'usize', desc: '通过内部 Mutex 迟注册 rail，返回存储后 Arc 的身份 key' },
      { name: 'unregister_rail_shared(...) / unregister_rail_shared_by_key(key)', params: '&dyn AgentRail / usize', paramsLinks: { AgentRail: 'type-agent-rail' }, returns: 'Option<Arc<dyn AgentRail>>', returnsLinks: { AgentRail: 'type-agent-rail' }, desc: '按身份移除迟注册 rail；自动 delegation rail 重配时用 key 保证先卸载旧实例' },
      { name: 'register_callback(event, callback, priority)', params: 'AgentCallbackEvent, Arc<dyn AgentCallback>, i32', paramsLinks: { AgentCallbackEvent: 'type-agent-callback-event' }, returns: '()', desc: '注册只响应一个事件的独立 callback；数值越大越先执行' },
      { name: 'register_callback_default(event, callback)', params: 'AgentCallbackEvent, Arc<dyn AgentCallback>', paramsLinks: { AgentCallbackEvent: 'type-agent-callback-event' }, returns: '()', desc: '用缺省优先级 100 注册独立 callback' },
      { name: 'unregister_callback(event, callback)', params: 'AgentCallbackEvent, &Arc<dyn AgentCallback>', paramsLinks: { AgentCallbackEvent: 'type-agent-callback-event' }, returns: '()', desc: '通过 Arc::ptr_eq 的对象身份移除指定事件 callback' },
      { name: 'has_hooks(event)', params: 'AgentCallbackEvent', paramsLinks: { AgentCallbackEvent: 'type-agent-callback-event' }, returns: 'bool', desc: '检查是否可能有 hook；任意普通 rail 存在时对所有事件保守返回 true' },
      { name: 'clear(event)', params: 'Option<AgentCallbackEvent>', paramsLinks: { AgentCallbackEvent: 'type-agent-callback-event' }, returns: '()', desc: 'Some 仅清指定事件 callback；None 清 callbacks 与构造期 rails，均不清 shared_rails' },
      { name: 'execute(event, ctx)', params: 'AgentCallbackEvent, &mut AgentCallbackContext', paramsLinks: { AgentCallbackEvent: 'type-agent-callback-event', AgentCallbackContext: 'type-agent-callback-context' }, returns: '()', desc: '合并三类 hook，按优先级降序、同级注册顺序逐个异步触发，并在每项后应用 writeback' },
      { name: 'fire_callback_event(event, ctx)', params: 'AgentCallbackEvent, &mut AgentCallbackContext', paramsLinks: { AgentCallbackEvent: 'type-agent-callback-event', AgentCallbackContext: 'type-agent-callback-context' }, returns: 'Future<Output = ()>', desc: 'AgentCallbackFirer 实现；装箱 future 并转发到 execute' },
    ],
    methodsNote: 'Manager 不等同于 RailExecutor：Manager 决定“哪些 hook 按什么顺序运行”；RailExecutor 用 before / after / on_exception 包围一次模型或工具调用，并处理 retry、force-finish 和错误传播。',
    methodsNoteLinks: { RetryRequest: 'type-retry-request', ForceFinishRequest: 'type-force-finish-request' },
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
    summary: '模型输入与上下文持久化使用的统一消息结构：承载四类角色、JSON 内容、工具调用关联及内部元数据。',
    detail: 'BaseMessage 是 Rust 侧模型调用、ModelContext 消息缓冲和 SessionSnapshot 持久化共同使用的标准消息载体。Model 的 invoke/stream 接收 &[BaseMessage]；ReAct 循环把用户输入、AssistantMessage 响应和 ToolMessage 结果投影为本类型后写入上下文。\n\n'
      + '角色与字段约定：\n'
      + '1. system / user 通常只需要 role + content；\n'
      + '2. assistant 发起工具调用时必须保留 tool_calls；\n'
      + '3. tool 返回结果时用 tool_call_id 指向前一条 assistant 消息中对应 ToolCall.id；\n'
      + '4. name、reasoning_content 和 metadata 是可选扩展，其中 metadata 可携带 task_ref、model_call_ephemeral 等内部控制标记。\n\n'
      + 'role 的 Rust 类型只是 String，并不是枚举，也没有构造时校验；调用方应遵守 system/user/assistant/tool 约定。content 是 serde_json::Value，可保存文本、对象、数组或 null；缺少 content 反序列化为 null，而 role 缺失会反序列化失败。\n\n'
      + '线内与线外字段：通用 OpenAI-compatible 请求转换器始终发送 role/content，仅在有值时发送 tool_calls/tool_call_id，并把内部扁平 ToolCall 转成 OpenAI 的 function 嵌套结构；name、reasoning_content、metadata 不由该通用转换器发送。metadata 仍会保存在 ModelContext 和 SessionSnapshot 中，供 TaskScopedModelFilterRail、其他 rail、并发隔离和恢复逻辑使用。\n\n'
      + 'BaseMessage 只提供 content_str()，没有 new 构造器，也没有从 AssistantMessage/ToolMessage 到 BaseMessage 的统一 From 实现；各执行路径按需要显式复制字段。尤其不能在持久化 assistant 工具调用时只复制 content，否则下一条 tool 消息会失去其前置 tool_calls 关联。',
    detailLinks: {
      ModelContext: 'type-model-context',
      SessionSnapshot: 'type-session-snapshot',
      Model: 'type-model',
      AssistantMessage: 'type-assistant-message',
      ToolMessage: 'type-tool-message',
      ToolCall: 'type-tool-call',
      TaskScopedModelFilterRail: 'type-task-scoped-model-filter-rail',
    },
    fresh: true,
    reviewed: true,
    request: [],
    response: [],
    fields: [
      { name: 'role', type: 'String', desc: '消息角色；惯例为 system/user/assistant/tool。必填但不做枚举校验' },
      { name: 'content', type: 'serde_json::Value', desc: '消息正文；支持字符串、结构化 JSON 和多模态数组，反序列化缺省为 Null' },
      { name: 'name', type: 'Option<String>', desc: '可选发送者或工具名称；保存在上下文中，通用模型请求转换器当前不发送该字段' },
      { name: 'tool_call_id', type: 'Option<String>', desc: 'tool 结果关联的调用 id，应匹配前置 assistant.tool_calls 中某个 ToolCall.id', descLinks: { ToolCall: 'type-tool-call' } },
      { name: 'tool_calls', type: 'Option<Vec<ToolCall>>', typeLinks: { ToolCall: 'type-tool-call' }, desc: 'assistant 请求执行的工具调用；模型请求时转换为 OpenAI function 嵌套格式' },
      { name: 'reasoning_content', type: 'Option<String>', desc: '可选推理内容；可随 assistant 响应写入上下文，但通用模型请求转换器当前不发送' },
      { name: 'metadata', type: 'Option<serde_json::Value>', desc: '内部附加元数据；用于 task_ref、临时模型消息标记和 rail 过滤等，不由通用模型请求转换器发送', descLinks: { rail: 'type-agent-rail' } },
    ],
    methods: [
      { name: 'content_str()', params: '无', returns: 'String', desc: 'content 为 JSON String 时返回内部文本的 clone；对象/数组/数字/bool/null 使用 serde_json::Value::to_string，因而 null 返回字符串 "null"，对象和数组返回紧凑 JSON' },
    ],
    methodsNote: '该方法不会修改消息，也不会做自然语言格式化。若业务需要保留 content 的结构或多模态部分，应直接读取 content，而不是先调用 content_str()。',
    defsTitle: '角色字段组合',
    defs: [
      {
        name: '常用角色与专属字段',
        path: 'crates/openjiuwen-core/src/foundation/llm/message.rs:12',
        desc: '这些是协议语义约定，不是 Rust 类型系统强制的组合；BaseMessage 本身允许任意 role 和任意可选字段组合。',
        code: 'system    → role + content\nuser      → role + content (+ name/metadata)\nassistant → role + content (+ tool_calls/reasoning_content)\ntool      → role + content + tool_call_id (+ name/metadata)',
      },
      {
        name: '工具调用消息序列',
        path: 'crates/openjiuwen-core/src/duplexagent/react/react_loop.rs:1514',
        desc: 'assistant 的 ToolCall.id 与随后 tool 消息的 tool_call_id 必须对应。ReAct 持久化路径会保留 tool_calls，避免模型服务拒绝孤立的 tool 消息。',
        descLinks: { ToolCall: 'type-tool-call', ReAct: 'type-react-loop' },
        code: 'assistant(tool_calls: [{ id: "call-1", name: "search", ... }])\n    ↓ 执行工具\ntool(tool_call_id: "call-1", content: "...")',
      },
    ],
    examples: [
      {
        text: '普通用户文本消息。Rust 目前没有 BaseMessage::new，需要显式填写全部字段。',
        code: 'let user = BaseMessage {\n    role: "user".to_string(),\n    content: serde_json::Value::String("北京天气如何？".to_string()),\n    name: None,\n    tool_call_id: None,\n    tool_calls: None,\n    reasoning_content: None,\n    metadata: None,\n};\n\nassert_eq!(user.content_str(), "北京天气如何？");',
      },
      {
        text: '完整工具调用对。两条消息通过相同的 call-1 关联；保存 assistant 消息时不能丢弃 tool_calls。',
        links: { tool_calls: 'type-tool-call' },
        code: 'let assistant = BaseMessage {\n    role: "assistant".into(),\n    content: serde_json::Value::String(String::new()),\n    name: None,\n    tool_call_id: None,\n    tool_calls: Some(vec![ToolCall::new(\n        "call-1",\n        "search",\n        r#"{"query":"Rust"}"#,\n    )]),\n    reasoning_content: None,\n    metadata: None,\n};\n\nlet tool_result = BaseMessage {\n    role: "tool".into(),\n    content: serde_json::json!({"result": "..."}),\n    name: Some("search".into()),\n    tool_call_id: Some("call-1".into()),\n    tool_calls: None,\n    reasoning_content: None,\n    metadata: None,\n};\n\nlet messages = vec![assistant, tool_result];',
      },
    ],
    java: {
      name: 'BaseMessage（class implements Serializable）',
      location: 'Java LLM schema；JNI 往返时按 role 恢复 User/Assistant/System/Tool 子类',
      def: 'crates/openjiuwen-jni/java/com/openjiuwen/core/foundation/llm/schema/BaseMessage.java:24',
      note: 'Java BaseMessage 基类只有 role/content/name/metadata，tool_calls 与 tool_call_id 位于具体子类；Rust 为统一存储把它们平铺到同一个 BaseMessage。Java 提供构造器与 Builder，Rust 只有 struct literal。两侧非字符串 content 都会字符串化，但 Java null 返回空串，Rust serde_json::Value::Null 返回 "null"。',
    },
  },

  {
    id: 'type-assistant-message',
    module: '外部数据结构',
    name: 'AssistantMessage（助手消息）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/foundation/llm/message.rs:40',
    summary: 'LLM 响应消息：role（"assistant"）+ content + tool_calls + usage + finish_reason。',
    highlight: true,
    top: 2,
    detail: 'LLM 响应消息（Model.invoke 的返回类型）：\n'
      + '1. tool_calls：模型产出的工具调用；\n'
      + '2. usage_metadata / finish_reason：用量与结束原因；\n'
      + '3. reasoning_content / prompt_token_ids / completion_token_ids / logprobs：推理与 token 级信息。',
    request: [],
    response: [],
    fields: [
      { name: 'role', type: 'String', desc: '角色（缺省 "assistant"）' },
      { name: 'content', type: 'serde_json::Value', desc: '内容' },
      { name: 'tool_calls', type: 'Option<Vec<ToolCall>>', desc: '工具调用', typeLinks: { ToolCall: 'type-tool-call' } },
      { name: 'usage_metadata / finish_reason', type: 'Option<UsageMetadata> / Option<String>', typeLinks: { UsageMetadata: 'type-usage-metadata' }, desc: '用量 / 结束原因' },
      { name: 'reasoning_content', type: 'Option<String>', desc: '推理内容' },
      { name: 'prompt_token_ids / completion_token_ids / logprobs', type: 'Option<...>', desc: 'token 级信息' },
      { name: 'name', type: 'Option<String>', desc: '可选名字（serde default + skip_serializing_if None）' },
      { name: 'metadata', type: 'Option<serde_json::Value>', desc: '附加元数据（透传）' },
      { name: 'parser_content', type: 'Option<serde_json::Value>', desc: '输出解析器回填槽（镜像 java AssistantMessage.parserContent）——rust 仅 JSON 透传、java 输出解析层填充；没有它解析结果会在 serde 边界被静默丢弃' },
    ],
    methodsTitle: '主要方法',
    methods: [
      { name: 'new(content)', params: '&str', returns: 'Self', desc: '构造：role=assistant、content 为字符串、finish_reason=Some("stop")' },
      { name: 'with_tool_calls(content, tool_calls)', params: '&str, Vec<ToolCall>', paramsLinks: { ToolCall: 'type-tool-call' }, returns: 'Self', desc: '带工具调用的构造：tool_calls 填上、finish_reason=None' },
      { name: 'content_str()', params: '无', returns: 'String', desc: 'content 取字符串（非 String 形态 to_string）' },
      { name: 'has_tool_calls()', params: '无', returns: 'bool', desc: 'tool_calls 非空判定' },
      { name: 'to_api_dict()', params: '无', returns: 'Value', desc: '转 OpenAI API 形态 dict：role/content + name（有则带）+ tool_calls（转 id/type/function 嵌套）+ usage_metadata（to_json）' },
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
    summary: 'Agent 执行轨道的可插拔拦截器协议：在 invoke、model、tool 的前后与异常节点运行成套 hook。',
    detail: 'AgentRail 定义一组可选的 Agent 生命周期 hook。它不替代 ReactLoop、模型或工具，也不会自行运行；注册到 BaseAgent / DuplexReActAgent 后，由 AgentCallbackManager 在对应 AgentCallbackEvent 到达时调用。Rust 通过 trait 默认空方法表达 Java 反射扫描“只注册被子类覆盖的方法”的语义。\n\n'
      + '八个有效 hook 分为三族：\n'
      + '1. invoke：before_invoke / after_invoke，inputs 通常为 InvokeInputs；\n'
      + '2. model：before_model_call / after_model_call / on_model_exception，inputs 通常为 ModelCallInputs；\n'
      + '3. tool：before_tool_call / after_tool_call / on_tool_exception，inputs 通常为 ToolCallInputs 或 ToolCallInputsWithMeta。\n'
      + 'AgentCallbackEvent 另有 BeforeTaskIteration / AfterTaskIteration，但 AgentRail 没有对应方法，fire_rail_event 对它们为 no-op。\n\n'
      + 'priority 缺省 50，数值越大越先运行；相同优先级保持注册顺序。tools() 可声明随 rail 一起安装的 ToolCard；init(agent) / uninit(agent) 分别处理注册与注销生命周期。注册顺序由 Agent 入口负责：init → 注册 tools → 存入 AgentCallbackManager。标准 ReActAgent 注销路径会从 Manager 移除 → uninit → 清理 tools；Duplex 的 shared rail 自动重配当前只按 key 移除回调记录，不调用 uninit，也不删除已迟注册的工具卡。Manager 自身只做存储和事件分发。\n\n'
      + '每个 hook 收到 AgentCallbackContext，可观察当前 Agent、事件、序列化 inputs、session、ModelContext、extra、异常、重试、force-finish 与 steering 状态。原生 trait 方法收到共享上下文；跨 JNI rail 对 inputs / extra / force-finish 的改动通过 rail_writeback 回到活动上下文。RailExecutor 在模型或工具正文外组织 before / after / on_exception，并消费 RetryRequest 或 ForceFinishRequest 来决定重试、跳过或结束。',
    detailLinks: {
      ReactLoop: 'type-react-loop',
      BaseAgent: 'type-base-agent',
      DuplexReActAgent: 'type-duplex-react-agent',
      AgentCallbackManager: 'type-agent-callback-manager',
      AgentCallbackEvent: 'type-agent-callback-event',
      InvokeInputs: 'type-invoke-inputs',
      ModelCallInputs: 'type-model-call-inputs',
      ToolCallInputs: 'type-tool-call-inputs',
      ToolCallInputsWithMeta: 'type-tool-call-inputs-with-meta',
      ToolCard: 'type-tool-card',
      AgentCallbackContext: 'type-agent-callback-context',
      ModelContext: 'type-model-context',
      RetryRequest: 'type-retry-request',
      ForceFinishRequest: 'type-force-finish-request',
    },
    fresh: true,
    reviewed: true,
    request: [],
    response: [],
    methods: [
      { name: 'priority()', params: '无', returns: 'i32', desc: '执行优先级；缺省 50，数值越大越先触发' },
      { name: 'tools()', params: '无', returns: 'Vec<ToolCard>', desc: '声明随 rail 注册到 Agent 能力管理器的工具卡；缺省空列表', returnsLinks: { ToolCard: 'type-tool-card' } },
      { name: 'init(agent) / uninit(agent)', params: '&dyn AgentRef', paramsLinks: { AgentRef: 'type-agent-ref' }, returns: '()', desc: 'rail 注册和注销生命周期；缺省不执行操作' },
      { name: 'before_invoke(ctx) / after_invoke(ctx)', params: '&AgentCallbackContext', paramsLinks: { AgentCallbackContext: 'type-agent-callback-context' }, returns: '()', desc: 'Agent 调用开始前与最终结果产生后的异步 hook；缺省空实现', descLinks: { InvokeInputs: 'type-invoke-inputs' } },
      { name: 'before_model_call(ctx) / after_model_call(ctx)', params: '&AgentCallbackContext', paramsLinks: { AgentCallbackContext: 'type-agent-callback-context' }, returns: '()', desc: '每次模型调用前后的异步 hook；缺省空实现', descLinks: { ModelCallInputs: 'type-model-call-inputs' } },
      { name: 'on_model_exception(ctx)', params: '&AgentCallbackContext', paramsLinks: { AgentCallbackContext: 'type-agent-callback-context' }, returns: '()', desc: '模型调用失败后的异步 hook；RailExecutor 随后检查是否存在 RetryRequest', descLinks: { RetryRequest: 'type-retry-request' } },
      { name: 'before_tool_call(ctx) / after_tool_call(ctx)', params: '&AgentCallbackContext', paramsLinks: { AgentCallbackContext: 'type-agent-callback-context' }, returns: '()', desc: '单个工具调用前后的异步 hook；缺省空实现', descLinks: { ToolCallInputs: 'type-tool-call-inputs', ToolCallInputsWithMeta: 'type-tool-call-inputs-with-meta' } },
      { name: 'on_tool_exception(ctx)', params: '&AgentCallbackContext', paramsLinks: { AgentCallbackContext: 'type-agent-callback-context' }, returns: '()', desc: '工具调用失败后的异步 hook；可通过回写请求重试或终止', descLinks: { RetryRequest: 'type-retry-request', ForceFinishRequest: 'type-force-finish-request' } },
    ],
    methodsNote: 'AgentRail 与独立 AgentCallback 不同：rail 把多个语义化 hook、priority、tools 和 init/uninit 封装为一个整体；callback 注册时只绑定一个 AgentCallbackEvent。',
    methodsNoteLinks: { AgentCallbackEvent: 'type-agent-callback-event' },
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
    highlight: true,
    top: true,
    detail: '助手消息流式增量块（Model.stream 的流元素）：\n'
      + '流式输出按 chunk 增量产出，调用方经 add()/merge_chunks 汇总为 AssistantMessage。每个 SSE 增量一个 chunk，字段全为 Option——消费方按「字段非空」判断这一增量是什么（content 正文 / reasoning_content 推理 / tool_calls 工具调用 / usage_metadata 用量 / finish_reason 结束原因）。\n\n'
      + '合并契约（add，镜像 java merge）：content / reasoning_content 拼接；tool_calls 按 index 合并 delta（LLM 流把一次工具调用的 name/id/arguments 拆成多片带 index 的 delta，必须按槽合并而不是追加）；usage_metadata / finish_reason / parser_content / role / name / metadata 后者胜（finish_reason 与 usage 通常只在最后一个 chunk 上）。',
    detailLinks: { AssistantMessage: 'type-assistant-message', ToolCall: 'type-tool-call', UsageMetadata: 'type-usage-metadata', add: { id: 'type-assistant-message-chunk', method: 'add(other)' } },
    request: [],
    response: [],
    fields: [
      { name: 'content', type: 'Option<String>', desc: '正文增量（→ llm_output 帧）' },
      { name: 'reasoning_content', type: 'Option<String>', desc: '推理增量（→ llm_reasoning 帧；仅带推理能力的模型吐）' },
      { name: 'tool_calls', type: 'Option<Vec<ToolCall>>', typeLinks: { ToolCall: 'type-tool-call' }, desc: '工具调用增量（带 index 的 delta 片，按槽合并）' },
      { name: 'usage_metadata', type: 'Option<UsageMetadata>', typeLinks: { UsageMetadata: 'type-usage-metadata' }, desc: '用量（通常只在最后一个 chunk——add 聚合时后者覆盖前者、不累加；对照 content 的拼接与 tool_calls 的按 index 并槽）' },
      { name: 'finish_reason', type: 'Option<String>', desc: '结束原因（"stop" / "tool_calls" / "length" / "content_filter"，最后一个 SSE chunk 携带——没有它宿主无法判断流如何结束）——点跳下方四个值的下游含义', descLinks: { '下方四个值的下游含义': { id: 'type-assistant-message-chunk', ex: 'finish-reason-detail' } } },
      { name: 'prompt_token_ids / completion_token_ids', type: 'Option<Vec<u32>>', desc: '提示/补全 token id（透传字段）——点跳下方详解', descLinks: { '下方详解': { id: 'type-assistant-message-chunk', ex: 'token-ids-detail' } } },
      { name: 'logprobs', type: 'Option<Value>', desc: '对数概率（透传）' },
      { name: 'role / name / metadata', type: 'Option<String> / Option<String> / Option<Value>', desc: '继承自 AssistantMessage 的透传字段（流式 chunk 通常缺省；serde skip_serializing_if None）', descLinks: { AssistantMessage: 'type-assistant-message' } },
      { name: 'parser_content', type: 'Option<Value>', desc: '输出解析器回填槽（java 输出解析层填充；add 后者胜）' },
    ],
    methodsTitle: '主要方法',
    methods: [
      { name: 'empty()', params: '无', returns: 'Self', desc: '全 None 空块（聚合起点）' },
      { name: 'add(other)', params: '&AssistantMessageChunk', returns: '()', desc: '聚合另一个 chunk 进自身：content/reasoning 拼接；tool_calls 按 index 合并 delta（不足的槽位补空 ToolCall 再按字段填）；usage/finish_reason/parser_content/role/name/metadata 后者胜' },
      { name: 'merge_chunks(chunks)', params: '&[AssistantMessageChunk]', returns: 'Self', desc: '（自由函数，:176）批量聚合——支持 chunk + chunk 语法，内部循环 add' },
    ],
    examplesTitle: '详解',
    examples: [
      {
        exId: 'finish-reason-detail',
        text: 'finish_reason 四个值的下游含义（OpenAI 兼容流式 API 的标准枚举——描述「模型为什么停止生成」）：\n**stop**：自然说完（命中 stop token）→ 回合正常收尾、结果完整；\n**tool_calls**：模型决定调用工具、文本生成到此为止 → react 循环进入工具执行阶段（关键分叉）；\n**length**：达到 max_tokens 上限被截断 → 内容不完整，需截断提示/继续策略，不能当完整回答；\n**content_filter**：被安全过滤器拦截 → 走拦截处理，不能正常呈现。\n\n没有这个字段，消费方只能看到文本流结束、不知道为什么结束。rust 兜底：inference_affinity_client.resolve_finish_reason——供应商没吐 finish_reason 但带了 tool_calls 时推断为 "tool_calls"，保证工具分叉永远可识别。',
        code: '// 四个值 → 下游处理\n// stop           → 自然收尾（结果完整）\n// tool_calls     → 进入工具执行阶段\n// length         → max_tokens 截断（内容不完整）\n// content_filter → 安全拦截（中止呈现）\n\n// rust 兜底（inference_affinity_client.rs:129-132）\nfn resolve_finish_reason(finish_reason: Option<&str>, tool_calls: &[ToolCall]) -> String {\n    if let Some(fr) = finish_reason { return fr.to_string(); }\n    if !tool_calls.is_empty() { return "tool_calls".to_string(); }  // 推断\n    String::new()\n}',
      },
      {
        exId: 'token-ids-detail',
        text: 'prompt_token_ids / completion_token_ids（及 logprobs）——纯透传字段：\n**用途**：① 与 logprobs 对齐——每个对数概率条目对应一个 token，token id 是条目的对齐键；② 精确计费/审计——token id 能精确还原分词，比事后按文本重新切词准；③ 调试/研究——直接观察模型吐出的 token 序列。\n**本仓处理**：serde #[serde(default)] 透传——供应商吐了就过境（JNI/JSON）不丢、不吐就是 None；add() 聚合时不碰这三个字段（不合并、不覆盖），它们只活在原始 chunk 上，供下游（Java 宿主 / 监控层）精确对账使用。',
        code: '// 透传约定：原始 chunk 上存在、聚合结果不保留\n#[serde(default)]\npub prompt_token_ids: Option<Vec<u32>>,\n#[serde(default)]\npub completion_token_ids: Option<Vec<u32>>,\n#[serde(default)]\npub logprobs: Option<serde_json::Value>,\n\n// add() 合并清单：content/reasoning 拼接、tool_calls 按 index 并槽、\n//   usage/finish_reason/parser_content/role/name/metadata 后者覆盖——\n//   唯独不碰 prompt_token_ids / completion_token_ids / logprobs',
      },
    ],
  },
{
    id: 'type-event',
    module: '外部数据结构',
    name: 'Event（事件基座）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/controller/schema/event.rs:16',
    summary: '控制器事件基座：event_type + event_id + metadata（InputEvent 等 flatten 内嵌）。',
    highlight: true,
    top: 4,
    detail: '控制器事件基座（jiuwen-va 22 文件引用）：\n'
      + '1. event_type：事件类型；event_id：事件 id（Uuid 生成）；\n'
      + '2. metadata：附加元数据（可选）。\n\n'
      + 'InputEvent 等具体事件 flatten 内嵌本基座。',
    detailLinks: { InputEvent: 'type-input-event', EventType: 'type-event-type' },
    request: [],
    response: [],
    fields: [
      { name: 'event_type', type: 'EventType', typeLinks: { EventType: 'type-event-type' }, desc: '事件类型' },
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
    summary: 'task_type="react" 的 DuplexTaskExecutor：把调度器 Task 转换成带 task scope 的 ReactLoop 执行，并消费 MCP 异步进度与完成回流。',
    detail: 'ReActTaskExecutor 是 DuplexTaskScheduler 为 task_type="react" 选择的执行器。它不实现模型—工具算法，也不直接管理 Task 生命周期；它负责在 TaskExecutePipeline 与 ReactLoop 之间适配 Task、session 和运行上下文。\n\n'
      + 'execute_ability(task_id, session) 的流程：\n'
      + '1. 从 AsyncTaskManager 查询 Task，提取 inputs 中包含 query 的用户输入；Task 不存在或输入结构非法时返回错误；\n'
      + '2. 从 llm_pending_task_registry 取出 matcher/LLM 并行协调阶段保存的 pending 结果；\n'
      + '3. 绑定 task-local 的 task_id、TaskScopedAgentSessionApi、ua_turn_seq、后台完成轮标记、远程 delegation/MCP 进度和 deferred A2A 信息；\n'
      + '4. 将 owner_agent 的 Weak 回引升级为 DuplexHostAgent，从宿主取得共享 AbilityManager、AgentRef 和 agent tag；宿主已释放时任务失败；\n'
      + '5. 无 pending 时调用 ReactLoop.run；有 pending 时调用 ReactLoop.run_from_pending，复用已经完成的第一次模型规划；\n'
      + '6. 对后台 delegation、远程进度和 MCP 异步进度执行各自的完成/失败 settle 与生命周期处理，并在 finally 清除 deferred A2A task id；\n'
      + '7. 把最终 Value 包装为 last_chunk=true 的 task_completion ControllerOutputChunk。若正文已经通过 llm_output 流式发送，完成块通常省略重复 output；input_required、错误、force finish 或未流式发送时仍保留正文。\n\n'
      + '外层 TaskExecutePipeline 才负责把 Task 标记为 Working / Completed / Failed、给 chunk 盖上 task_id、写入 task 级 stream、发布生命周期事件以及执行后台 checkpoint。\n\n'
      + 'MCP 异步进度专项链路：合成进度 InputEvent 入队后，由本执行器执行身份判定（is_mcp_async_task_progress_task）、阶段绑定（read_progress_stage → rrc）、载荷读取（read_progress_payload；缺失时按 mcp_task_id 从 McpAsyncTaskProgressHolder::peek 兜底回捞）、MCP handoff 后台轮判定、终态标记，以及按 a2a_task_id 把 react 结果 settle 回 deferred 槽。完整步骤见下方详解。',
    detailLinks: {
      DuplexTaskScheduler: 'type-duplex-task-scheduler',
      TaskExecutePipeline: 'type-task-execute-pipeline',
      ReactLoop: 'type-react-loop',
      AsyncTaskManager: 'type-async-task-manager',
      Task: 'type-task',
      TaskScopedAgentSessionApi: 'type-task-scoped-agent-session-api',
      DuplexHostAgent: 'type-duplex-host-agent',
      AgentRef: 'type-agent-ref',
      DuplexTaskExecutor: 'type-duplex-task-executor',
      InputEvent: 'type-input-event',
      McpAsyncTaskProgressPayload: 'type-mcp-async-task-progress-payload',
      McpAsyncTaskProgressHolder: 'type-mcp-async-task-progress-holder',
    },
    fresh: true,
    reviewed: true,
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
    highlight: true,
    top: 6,
    detail: '事件类型枚举（Event.event_type 的取值）：\n'
      + 'Input / TaskInteraction / TaskCompletion / TaskFailed / FollowUp（对应 ControllerEvent 五个变体）。注意 java EventType 只有 4 个变体（无 FollowUp）——follow_up 是 rust 独有扩展，用于控制器的追问循环，java 侧不会产出。',
    detailLinks: { Event: 'type-event' },
    noIo: true,
    request: [],
    response: [],
    fieldsTitle: '变体（5 个）',
    fields: [
      { name: 'Input', type: '"input"', desc: '输入事件（用户/合成输入进控制器）' },
      { name: 'TaskInteraction', type: '"task_interaction"', desc: '任务交互事件' },
      { name: 'TaskCompletion', type: '"task_completion"', desc: '任务完成事件' },
      { name: 'TaskFailed', type: '"task_failed"', desc: '任务失败事件' },
      { name: 'FollowUp', type: '"follow_up"', desc: '追问事件（rust 独有扩展，java 无此变体）' },
    ],
    methods: [
      { name: 'as_str()', params: '无', returns: '&\'static str', desc: '变体 → 线缆字符串（"input" / "task_interaction" / "task_completion" / "task_failed" / "follow_up"）' },
      { name: 'from_str(value)', params: '&str', returns: 'Option<Self>', desc: '线缆字符串 → 变体；未知值返回 None（rust 惯例，调用方自决处理；镜像 java fromValue——java 是 IllegalArgumentException）' },
    ],
    examplesTitle: '示例',
    examples: [
      {
        text: '五个变体分两类：Input 是「钥匙」（驱动 react），其余四个是「任务结算流帧」（不跑模型）。\n\n**Input**：一切进入控制器的输入——用户输入（InputEvent::from_user_input / from_text / from_json，event.rs:44/51）与合成进度事件（McpAsyncTaskProgressEventPublisher 造的合成 InputEvent）；事件队列路由到 handle_input——唯一会发起一轮 react 的入口。\n\n**TaskCompletion**：任务跑完的终态——Controller.invoke 收尾把整批 chunk 包装成 TaskCompletion 输出（base.rs:358）；调度器按 chunk payload type="task_completion" 转 TaskCompletionEvent（task_scheduler.rs:762）→ handle_task_completion → 往会话流写 {"result": 结果} 帧。\n\n**TaskInteraction**：任务执行中的中间态——调度器按 chunk payload type="task_interaction" 转 TaskInteractionEvent（task_scheduler.rs:768，interaction = 数据帧列表）→ handle_task_interaction → write_interaction 往会话流写 {"interaction": 数据帧} 帧（如 {"stage": "正在规划路线", "progress": 40}，供前端/观察者读中间态）；不跑模型。\n\n**TaskFailed**：任务失败——调度器按 chunk payload type="task_failed" 转 TaskFailedEvent（task_scheduler.rs:780，error_message 取第一个文本帧）→ handle_task_failed → 往会话流写 {"error_message": ...} 帧。\n\n**FollowUp**：rust 独有的追问事件（预留钩子）——事件队列（event_queue.rs:140）路由到 handle_follow_up，参考 handler 默认 no-op（java 无对应、未接线）。',
        links: { InputEvent: 'type-input-event', McpAsyncTaskProgressEventPublisher: 'type-mcp-progress-event-publisher' },
        code: '// 调度器按 chunk 的 payload type 转事件（task_scheduler.rs:755-790 简化）\nlet event: ControllerEvent = match payload_type {\n    "task_completion" => TaskCompletionEvent::new(payload_data).with_task(task),\n    "task_interaction" => TaskInteractionEvent::new(payload_data).with_task(task),\n    "task_failed" => {\n        let error_msg = payload_data.first().and_then(|df| df.as_text())\n            .unwrap_or("Unknown error").to_string();\n        TaskFailedEvent::new(&error_msg).with_task(task)\n    }\n    other => { log::error!("unsupported payload type: {}", other); return; }\n};\n\n// handler 侧：只写流、不跑模型（event_handler_with_intent_recognition.rs:412）\nasync fn write_interaction(scheduler, session_id, event) {\n    let value = serde_json::to_value(&event.interaction).unwrap_or(Value::Null);\n    let schema = stream_schema_from_kv("interaction", value);\n    scheduler.write_stream(session_id, schema).await;   // 写 {"interaction": 数据帧} 流帧\n}\n// write_completion → {"result": ...}；write_failed → {"error_message": ...}',
      },
    ],
  },

  {
    id: 'type-usage-metadata',
    module: '内部数据结构',
    name: 'UsageMetadata（用量元数据）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/foundation/llm/usage.rs:17',
    summary: 'LLM 用量元数据（AssistantMessage.usage_metadata）。',
    highlight: true,
    top: true,
    detail: 'LLM 用量元数据（AssistantMessage.usage_metadata）：\n'
      + '前 5 个字段（input_tokens / output_tokens / total_tokens / cache_tokens / model_name）是 OpenAI 用量计数器，由 rust client 解析响应时填充；其余 7 个（code / err_msg / prompt / task_id / total_latency / first_token_time / request_start_time）是遥测/监控字段，由 java 业务层填充（延迟、首 token 时间、任务关联、错误状态）——rust 仅为 JSON 透传携带、不自行填充。skip_serializing_if = Option::is_none 镜像 java @JsonInclude(NON_NULL)。',
    detailLinks: { AssistantMessage: 'type-assistant-message' },
    request: [],
    response: [],
    fields: [
      { name: 'input_tokens / output_tokens / total_tokens / cache_tokens', type: 'u64', desc: 'OpenAI 用量计数器（total = input + output）' },
      { name: 'model_name', type: 'String', desc: '模型名' },
      { name: 'code / err_msg', type: 'Option<i32> / Option<String>', desc: '遥测：错误码与错误消息（java 业务层填充）' },
      { name: 'prompt / task_id', type: 'Option<String>', desc: '遥测：提示词与任务关联（java 业务层填充）' },
      { name: 'total_latency / first_token_time / request_start_time', type: 'Option<f64> / Option<String> / Option<String>', desc: '遥测：总延迟 / 首 token 时间 / 请求开始时间（java 业务层填充）' },
    ],
    methodsTitle: '主要方法',
    methods: [
      { name: 'new(input, output)', params: 'u64, u64', returns: 'Self', desc: '构造：total_tokens = input + output，cache 置 0，其余 None/空串' },
      { name: 'to_json()', params: '无', returns: 'Value', desc: '序列化为 JSON map（Option 字段有值才插入，镜像 NON_NULL）——llm_usage 帧的 payload 用' },
    ],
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
    highlight: true,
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
    highlight: true,
    top: 3,
    detail: '流输出 schema（Runner.run_agent_streaming 的流元素、StreamWriter 的输出帧类型）：\n'
      + 'LLM token / 工具调用与结果 / 推理 / 用量 / 最终答案等输出块的统一 schema。\n\n'
      + '线上键约定：type 字段 serde rename 为 "type"（wire key 是 type 而非 type_）——否则 JNI StreamFrame::Raw 路径会发出 {"type_":...}，java Jackson hydrateControllerChunk 会按未知字段拒绝该帧。块类型值：llm_output / llm_reasoning / tool_call / tool_result / answer / error / llm_usage / trace（TraceSchema 在通道边界折叠成 type_="trace" 的 OutputSchema 帧）。\n\n'
      + '实现 StreamSchema 与 WorkflowChunk 两个 marker trait（无方法），使流通道与 workflow 路径能统一消费。',
    fields: [
      { name: 'type_', type: 'String', desc: '块类型（wire key 为 "type"）：llm_output / llm_reasoning / tool_call / tool_result / answer / error / llm_usage / trace' },
      { name: 'index', type: 'u32', desc: '块序号' },
      { name: 'payload', type: 'serde_json::Value', desc: '块载荷（各类型字段各异：answer/error 带 output+result_type，tool_call/tool_result 带 tool_name+tool_args+tool_call_id 等）' },
    ],
    methods: [
      { name: 'new(type_, index, payload)', params: '&str, u32, serde_json::Value', returns: 'Self', desc: '基础构造' },
      { name: 'llm_output(content)', params: '&str', returns: 'Self', desc: '构造 llm_output 块（payload: content + result_type=answer）' },
      { name: 'llm_reasoning(content)', params: '&str', returns: 'Self', desc: '构造 llm_reasoning 块（payload 同 llm_output 形态）' },
      { name: 'tool_call(tool_name, tool_args, tool_call_id)', params: '&str, serde_json::Value, Option<&str>', returns: 'Self', desc: '构造 tool_call 块（payload: tool_name / tool_args / tool_call_id）' },
      { name: 'tool_result(tool_name, tool_result, tool_args, tool_call_id)', params: '&str, &str, serde_json::Value, Option<&str>', returns: 'Self', desc: '构造 tool_result 块（payload 比 tool_call 多 tool_result 文本）' },
      { name: 'answer(output)', params: '&str', returns: 'Self', desc: '构造 answer 块（payload: output + result_type=answer）' },
      { name: 'error(message)', params: '&str', returns: 'Self', desc: '构造 error 块（payload: output + result_type=error）' },
      { name: 'llm_usage(usage)', params: '&UsageMetadata', paramsLinks: { UsageMetadata: 'type-usage-metadata' }, returns: 'Self', desc: '构造 llm_usage 块（payload = UsageMetadata.to_json()）', descLinks: { UsageMetadata: 'type-usage-metadata', 'to_json()': { id: 'type-usage-metadata', method: 'to_json()' } } },
      { name: 'from_map(data)', params: '&Map<String, Value>', returns: 'Self', desc: '从 map 反序列化（镜像 Java fromMap）：type/index/payload 缺失或不可转时分别默认空串/0/null——宽松容错（Rust 惯用法，替代 Java ClassCastException）' },
      { name: 'to_map()', params: '无', returns: 'Map<String, Value>', desc: 'from_map 的逆：转回 {type, index, payload} map' },
    ],
    detailLinks: { TraceSchema: { id: 'type-output-schema', def: 'TraceSchema' }, StreamSchema: { id: 'type-output-schema', def: 'StreamSchema' }, WorkflowChunk: { id: 'type-output-schema', def: 'WorkflowChunk' }, hydrateControllerChunk: { id: 'type-output-schema', def: 'hydrateControllerChunk' }, StreamWriter: 'type-stream-writer', StreamMode: 'type-stream-mode', OutputSchema: { id: 'type-output-schema', def: 'OutputSchema' } },
    defsTitle: '相关定义',
    examplesTitle: '调用点示例',
    examples: [
      {
        text: '分类依据：模型流式响应的每个 chunk 自带字段——content（正文增量）/ reasoning_content（推理增量，带推理能力的模型 API 单独吐这个字段）/ usage / 错误。chunk 的类型是 AssistantMessageChunk（llm.stream 的流元素，foundation/llm/chunk.rs:8）：content / reasoning_content / tool_calls / usage_metadata / finish_reason（最后一个 SSE chunk 携带，stop / tool_calls / length / content_filter）等 Option 字段。消费循环按「字段非空」决定发哪类 OutputSchema，不是本地猜测。llm_usage 每轮 LLM 调用只在流关闭后统一发一次（逐 chunk 发会重复计数 MODEL_CALL_END）。',
        links: { AssistantMessageChunk: 'type-assistant-message-chunk' },
        code: '// single_agent/react_agent.rs:440-500（模型流消费循环节选）\nwhile let Some(chunk_result) = stream.next().await {\n    match chunk_result {\n        Ok(chunk) => {\n            if let Some(content) = &chunk.content {\n                session.write_stream(OutputSchema::llm_output(content)).await;\n            }\n            if let Some(rc) = &chunk.reasoning_content {\n                session.write_stream(OutputSchema::llm_reasoning(rc)).await;\n            }\n            accumulated.add(&chunk);\n        }\n        Err(e) => {\n            session.write_stream(OutputSchema::error(e.message())).await;\n            break;\n        }\n    }\n}\n// 流关闭后：usage 聚合统一发一次\nif let Some(usage) = &accumulated.usage_metadata {\n    session.write_stream(OutputSchema::llm_usage(usage)).await;\n}',
      },
      {
        text: '其余构造器的调用点：\n**tool_call / tool_result**：react 循环执行工具时（react_agent.rs:750/771 与 :1020/1041）——模型决定调工具 → 发 tool_call；工具返回 → 发 tool_result；\n**answer**：轮次最终回答（react_agent.rs:960）；echo 演示（runner.rs:498）、测试（agent_session.rs:1125）；\n**new**：基础构造（各构造器内部）；\n**from_map**：跨语言/持久化帧还原（JNI StreamFrame 路径）。',
        code: '// tool 阶段（react_agent.rs:750/771 节选）\nlet schema = OutputSchema::tool_call(name, args.clone(), tc_id);\nsession.write_stream(schema).await;\n// …工具执行…\nlet schema = OutputSchema::tool_result(tool_name, &result_str, args.clone(), tc_id);\n\n// 轮次终答（react_agent.rs:960）\nsession.write_stream(OutputSchema::answer(&output)).await;\n\n// 循环上限兜底（react_agent.rs:1134）\n.write_stream(OutputSchema::error("Max iterations reached"))',
      },
    ],
    defs: [
      {
        name: 'StreamSchema',
        path: 'crates/openjiuwen-core/src/session/stream.rs:13',
        desc: '流通道 marker trait（无方法）：pub trait StreamSchema: Send + Sync {}。OutputSchema 实现它，使流通道可以统一消费各类输出帧。',
        code: 'pub trait StreamSchema: Send + Sync {}',
      },
      {
        name: 'WorkflowChunk',
        path: 'crates/openjiuwen-core/src/workflow/mod.rs:28',
        desc: 'workflow 路径 marker trait：pub trait WorkflowChunk: StreamSchema {}。OutputSchema 同时实现它，让流通道与 workflow 路径能统一消费同一份输出帧。',
        code: 'pub trait WorkflowChunk: StreamSchema {}',
      },
      {
        name: 'TraceSchema',
        path: 'crates/openjiuwen-core/src/session/stream.rs:212',
        desc: 'trace 流 schema（通道内形态，Java TraceSchema implements WorkflowChunk 镜像）：type_ + payload 可变；在通道边界折叠成 type_=\"trace\" 的 OutputSchema 帧（折叠注记见 stream_emitter.rs）。另有 agent_session.rs:772 的序列化版 TraceSchema（serde rename type），在通道边界归一成 OutputSchema 并把 (type, payload) 装进 payload。',
        code: 'pub struct TraceSchema {\n    type_: String,\n    payload: Value,\n}',
      },
      {
        name: 'hydrateControllerChunk',
        path: 'Java 侧概念（rust 注释引用；当前 Jiuwen-BBP 树未 grep 到该方法）',
        desc: 'Java 侧的 Jackson 严格字段模式水合：OutputSchema 的线上键必须是 \"type\"（serde rename），否则 JNI StreamFrame::Raw 会发出 {\"type_\":...}，Java hydrateControllerChunk 会按未知字段拒绝该帧——这正是 type_ 字段 rename 的约束来源。',
      },
    ],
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
    summary: '所有 Agent 的对象安全统一协议：身份、能力、rail、配置以及批量/流式执行入口。',
    detail: 'BaseAgent 是 Runner 与具体 Agent 实现之间的多态边界。AgentFactory 每次产出 Box<dyn BaseAgent>，Runner 因而只依赖本 trait，不需要知道实际拿到的是 ReActAgent、ControllerAgent 还是其他实现。虽然模块路径位于 single_agent，DuplexReActAgent 同样实现了该协议。\n\n'
      + '必需实现分为三组：\n'
      + '1. 组件访问：card、ability_manager / ability_manager_mut、prompt_builder / prompt_builder_mut；\n'
      + '2. 扩展安装：register_rail；实现方应初始化 AgentRail、把 rail 声明的工具加入 BaseAbilityManager，再交给 AgentCallbackManager 保存；\n'
      + '3. 运行入口：invoke(inputs, session) 是等待最终 JSON 的批量入口；stream(inputs, session) 返回 OutputSchema 流，并消费 Box<Self>，使具体实现可以把拥有所有权的 Agent 移入异步 worker。\n\n'
      + '默认实现用于保持 trait object 与测试桩兼容：configure 是 no-op，get_config 返回 null，skill / callback / unregister_rail / fire_callback_event 默认不产生行为；但 agent_callback_manager 两个默认访问器会 panic。具体 Agent 若要支持配置、skill 或 rail 回调，必须覆盖相应方法。\n\n'
      + '调用链：Runner::run_agent 从 ResourceMgr 解析 AgentFactory，创建或复用 Session 后调用 invoke；Runner::run_agent_streaming 则取得 Box<dyn BaseAgent> 后调用会消费该 Box 的 stream。Runner 不额外调用 AgentSessionApi.pre_run / post_run，ReAct 实现由自己的 ContextEngine 负责恢复与保存，避免重复 checkpoint。\n\n'
      + '实现差异很重要：ReActAgent 提供完整的 prompt、rail、invoke 与 stream；DuplexReActAgent 的 trait invoke 适配到 DuplexController，但 trait stream 当前返回空流，实时 duplex 调用必须使用其固有 stream；ControllerAgent 也要求通过 Controller 的固有流式面。调用抽象方法前仍应确认具体实现是否支持该能力。',
    detailLinks: {
      Runner: 'runner-instantiate',
      AgentFactory: 'type-agent-factory',
      ReActAgent: 'type-react-agent',
      DuplexReActAgent: 'type-duplex-react-agent',
      AgentRail: 'type-agent-rail',
      BaseAbilityManager: 'type-base-ability-manager',
      AgentCallbackManager: 'type-agent-callback-manager',
      'invoke(inputs, session)': { id: 'type-base-agent', method: 'invoke(inputs, session)' },
      'stream(inputs, session)': { id: 'type-base-agent', method: 'stream(inputs, session)' },
      OutputSchema: 'type-output-schema',
      ResourceMgr: 'type-resource-mgr',
      AgentSessionApi: 'type-agent-session-api',
      ContextEngine: 'type-context-engine',
      checkpoint: 'type-shared-checkpointer',
      Session: 'type-session',
    },
    reviewed: true,
    fresh: true,
    request: [],
    response: [],
    methodsTitle: '必需方法与默认方法',
    methods: [
      { name: 'card()', params: '无', returns: '&AgentCard', desc: '【必需】返回稳定的 Agent 身份卡', returnsLinks: { AgentCard: 'type-agent-card' } },
      { name: 'ability_manager() / ability_manager_mut()', params: '无', returns: '&BaseAbilityManager / &mut BaseAbilityManager', returnsLinks: { BaseAbilityManager: 'type-base-ability-manager' }, desc: '【必需】读取或修改能力注册表；部分 Controller 型实现会 panic 并要求走其固有访问器' },
      { name: 'prompt_builder() / prompt_builder_mut()', params: '无', returns: '&SystemPromptBuilder / &mut SystemPromptBuilder', desc: '【必需】prompt 构建器访问器；不使用该组件的 Controller/Duplex 实现会 panic' },
      { name: 'register_rail(rail)', params: 'Box<dyn AgentRail>', paramsLinks: { AgentRail: 'type-agent-rail' }, returns: 'Result<(), BaseError>', desc: '【必需】初始化并注册 rail，同时安装 rail 提供的工具；具体副作用由实现负责', descLinks: { BaseAbilityManager: 'type-base-ability-manager', AgentCallbackManager: 'type-agent-callback-manager' } },
      { name: 'invoke(inputs, session)', params: 'serde_json::Value, Option<Session>', paramsLinks: { Session: 'type-session' }, returns: 'Result<Value, BaseError>', desc: '【必需】非流式批量执行；&mut self 允许具体 Agent 更新自身运行状态' },
      { name: 'stream(inputs, session)', params: 'serde_json::Value, Option<Session>', paramsLinks: { Session: 'type-session' }, returns: 'Pin<Box<dyn Stream<Item = OutputSchema> + Send>>', desc: '【必需】流式执行；消费 Box<Self> 以便把 Agent 移入异步任务', returnsLinks: { OutputSchema: 'type-output-schema' } },
      { name: 'agent_callback_manager() / agent_callback_manager_mut()', params: '无', returns: '&AgentCallbackManager / &mut AgentCallbackManager', returnsLinks: { AgentCallbackManager: 'type-agent-callback-manager' }, desc: '【默认 panic】只有实际持有回调管理器的 Agent 才应覆盖并调用' },
      { name: 'configure(config) / get_config()', params: 'serde_json::Value / 无', returns: 'Result<(), BaseError> / serde_json::Value', desc: '【默认 no-op / null】对象安全的配置写入与读取；具体实现负责反序列化和重建依赖' },
      { name: 'register_skill(skill_path)', params: '&serde_json::Value', returns: '()', desc: '【默认 no-op】注册本地 skill；当前由 ReActAgent 覆盖', descLinks: { ReActAgent: 'type-react-agent' } },
      { name: 'register_remote_skills(skills_dir, github_tree, token)', params: '&str, &GitHubTree, Option<&str>', returns: 'Result<(), BaseError>', desc: '【默认 no-op】注册远端 GitHub skills；当前由 ReActAgent 覆盖', descLinks: { ReActAgent: 'type-react-agent' } },
      { name: 'register_callback(event, callback, priority)', params: 'AgentCallbackEvent, Arc<dyn AgentCallback>, i32', paramsLinks: { AgentCallbackEvent: 'type-agent-callback-event' }, returns: '()', desc: '【默认 no-op】注册独立回调；支持者转发给 AgentCallbackManager', descLinks: { AgentCallbackManager: 'type-agent-callback-manager' } },
      { name: 'unregister_rail(rail)', params: '&dyn AgentRail', paramsLinks: { AgentRail: 'type-agent-rail' }, returns: 'Result<(), BaseError>', desc: '【默认 no-op】支持者应注销 rail、调用 uninit，并移除 rail 带入的工具' },
      { name: 'fire_callback_event(event, ctx)', params: 'AgentCallbackEvent, &mut AgentCallbackContext', paramsLinks: { AgentCallbackEvent: 'type-agent-callback-event', AgentCallbackContext: 'type-agent-callback-context' }, returns: 'Future<Output = ()>', desc: '【默认 no-op】向已注册 rail / callback 分发事件；dyn BaseAgent 的 AgentCallbackFirer 实现转发到这里' },
    ],
    methodsNote: '“trait 中存在方法”不等于“每个实现都完整支持该特性”。尤其是 prompt_builder、ability_manager 和 trait stream，Controller 型 Agent 可能以 panic 或空流占位，并提供不同返回类型的固有入口。',
    examples: [
      {
        text: '调用方只依赖 BaseAgent，并传入基础 Session，就可以对任意具体 Agent 发起非流式调用；动态分发会进入该具体类型的 invoke 实现。',
        links: { BaseAgent: 'type-base-agent', Session: 'type-session' },
        code: 'use openjiuwen_core::common::exception::BaseError;\nuse openjiuwen_core::session::session::Session;\nuse openjiuwen_core::single_agent::base::BaseAgent;\nuse serde_json::{json, Value};\n\nasync fn invoke_any(\n    agent: &mut dyn BaseAgent,\n    session: Session,\n) -> Result<Value, BaseError> {\n    agent\n        .invoke(json!({"query": "总结当前任务"}), Some(session))\n        .await\n}',
      },
      {
        text: 'trait stream 会连同 Session 一起消费 Box<dyn BaseAgent>；调用方持续拉取 OutputSchema，直到实现方关闭流。DuplexReActAgent 的 trait stream 是空流，不能套用此示例。',
        links: { BaseAgent: 'type-base-agent', Session: 'type-session', OutputSchema: 'type-output-schema', DuplexReActAgent: 'type-duplex-react-agent' },
        code: 'use futures::StreamExt;\nuse openjiuwen_core::session::session::Session;\nuse openjiuwen_core::single_agent::base::BaseAgent;\nuse serde_json::json;\n\nasync fn drain_agent(\n    agent: Box<dyn BaseAgent>,\n    session: Session,\n) {\n    let mut output = agent.stream(\n        json!({"query": "逐步回答"}),\n        Some(session),\n    );\n\n    while let Some(chunk) = output.next().await {\n        println!("{chunk:?}");\n    }\n}',
      },
    ],
    java: {
      name: 'BaseAgent（abstract class）',
      location: 'Java singleagent 公共 Agent 基类',
      def: 'crates/openjiuwen-jni/java/com/openjiuwen/core/singleagent/BaseAgent.java:32',
      note: 'Java 用抽象类同时承载字段和默认行为；Rust 用 object-safe trait + 各实现自有字段表达同一多态边界。',
    },
  },

  {
    id: 'fn-chain-build-agent-card',
    module: '外部接口',
    name: '构造 AgentCard（AgentCard::new + set_input_params）',
    method: '函数',
    path: 'crates/openjiuwen-core/src/single_agent/agent_card.rs:48',
    summary: '先建立 agent 的稳定身份卡，再附加输入参数 JSON Schema，供宿主构造、能力暴露和 A2A 注册复用。',
    detail: '这一步构造的是 AgentCard 元数据，不是会执行模型的 Agent 实例。卡片把“它是谁、能接收什么输入”与后续的运行时对象分开。\n\n'
      + 'AgentCard::new(id, name, description) 内部调用 BaseCard::with_id：原样保存调用方指定的 id、name、description，并把 input_params / output_params 初始化为 None。id 应在同一资源域内保持稳定，因为 Runner 查找、Controller 身份和 A2A 暴露都以它标识 agent。\n\n'
      + 'set_input_params(Some(value)) 随后替换 input_params；传 None 则清除它。该 setter 只保存 serde_json::Value，不检查它是不是合法 JSON Schema，也不会据此自动校验一次 invoke 的业务输入。通常应传 JSON object 形式的 schema。若保存的是字符串、数组等非 object 值，get_input_params_as_map() 与 tool_info() 会把它解析为空 object，LLM / A2A 侧也就看不到有效参数定义。\n\n'
      + '卡片会被移入 DuplexReActAgent::new；构造期间又 clone 给 DuplexController，因此两者使用同一份身份和 schema 快照。AgentCard::tool_info() 还会用 name、description 和 input_params 生成 ToolInfo，使 agent 能以“可调用能力”的形式对外描述。',
    detailLinks: {
      AgentCard: 'type-agent-card',
      'AgentCard::new': { id: 'type-agent-card', method: 'new(id, name, description)' },
      'BaseCard::with_id': { id: 'type-base-card', method: 'with_id(id, name, description)' },
      Runner: 'runner-instantiate',
      Controller: 'type-duplex-controller',
      A2A: 'type-a2a-capable-remote-agent',
      set_input_params: { id: 'type-agent-card', method: 'set_input_params(params) / set_output_params(params)' },
      'get_input_params_as_map()': { id: 'type-agent-card', method: 'get_input_params_as_map() / get_output_params_as_map()' },
      'tool_info()': { id: 'type-agent-card', method: 'tool_info()' },
      'DuplexReActAgent::new': 'fn-chain-build-agent',
      DuplexController: 'type-duplex-controller',
      ToolInfo: 'type-tool-info',
    },
    fresh: true,
    reviewed: true,
    request: [
      { name: 'id', type: '&str', required: true, desc: 'agent 的稳定唯一标识；由 AgentCard::new 原样写入 BaseCard', descLinks: { 'AgentCard::new': { id: 'type-agent-card', method: 'new(id, name, description)' }, BaseCard: 'type-base-card' } },
      { name: 'name', type: '&str', required: true, desc: '面向调用方和模型展示的 agent 名称' },
      { name: 'description', type: '&str', required: true, desc: '能力说明；也会进入 tool_info() 生成的工具描述', descLinks: { 'tool_info()': { id: 'type-agent-card', method: 'tool_info()' } } },
      { name: 'params', type: 'Option<serde_json::Value>', required: false, desc: '传给 set_input_params；Some(object) 写入输入 schema，None 清除。setter 不执行 schema 校验', descLinks: { set_input_params: { id: 'type-agent-card', method: 'set_input_params(params) / set_output_params(params)' } } },
    ],
    response: [
      { name: 'card', type: 'AgentCard', link: 'type-agent-card', desc: '带稳定身份及可选输入 schema 的可序列化 agent 身份卡' },
    ],
    examples: [
      {
        text: '先用 AgentCard::new 建立身份，再以可变借用设置输入 schema。这里的 schema 会被 tool_info() 原样用于 parameters；它只是能力描述，不替代业务代码中的输入校验。',
        links: {
          'AgentCard::new': { id: 'type-agent-card', method: 'new(id, name, description)' },
          'tool_info()': { id: 'type-agent-card', method: 'tool_info()' },
        },
        code: 'use openjiuwen_core::single_agent::agent_card::AgentCard;\nuse serde_json::json;\n\nlet mut card = AgentCard::new(\n    "travel-agent",\n    "Travel Agent",\n    "查询目的地信息并生成行程建议",\n);\n\ncard.set_input_params(Some(json!({\n    "type": "object",\n    "properties": {\n        "destination": {\n            "type": "string",\n            "description": "目的地城市"\n        },\n        "days": {\n            "type": "integer",\n            "minimum": 1\n        }\n    },\n    "required": ["destination"],\n    "additionalProperties": false\n})));\n\nassert_eq!(card.id(), "travel-agent");\nlet tool_info = card.tool_info();',
      },
    ],
  },

  {
    id: 'fn-chain-build-agent',
    module: '外部接口',
    name: '构造 Agent（DuplexReActAgent::new）',
    method: '函数',
    path: 'crates/openjiuwen-core/src/duplexagent/duplex_react_agent.rs:205',
    summary: '以身份卡、ReAct 运行配置和上下文配置装配完整的 duplex Agent，并完成 Controller / Executor / Handler 的宿主回引接线。',
    detail: 'DuplexReActAgent::new(card, runtime_config, context_engine_config).await 是异步关联函数，直接返回已完成内部接线的 Arc<DuplexReActAgent>；没有额外公开的 build 步骤。它只完成运行时装配，不会在构造时开始某个会话、调用模型或执行 ReAct 循环。\n\n'
      + '第一阶段 build：\n'
      + '1. 先采用 DuplexControllerConfig::default()；自定义 controller 配置要在构造成功后通过 configure_with_config 应用；\n'
      + '2. Some(ContextEngineConfig) 用指定配置创建 ContextEngine，None 则使用 ContextEngineConfig::default()，并不是禁用上下文引擎；\n'
      + '3. 创建唯一的 Arc<DuplexAbilityManager>，由 Agent 与 DuplexController 共享同一个能力注册表；\n'
      + '4. 创建 DuplexController、ReactLoop 和 AgentCallbackManager。ReactLoop::new 若不能按 ReactRuntimeConfig 初始化模型运行面，new 返回 BaseError。\n\n'
      + '第二阶段 init：先把 Self 放入 Arc，再把 Weak<dyn DuplexHostAgent> 宿主回引交给 DuplexController，避免形成 Arc 强引用环；然后注册默认 react task 的 ReActTaskExecutor，安装 RoutingEventHandler，并把 ReactLoop 接到 SessionUaGate 的 UA 提交监听链。\n\n'
      + '返回的 Arc 允许 Controller、Executor、Handler 和外部调用方安全共享同一 Agent。此时组件已经“接好线”，但真正的输入处理仍从 invoke_controller / stream 等运行入口开始。',
    detailLinks: {
      'DuplexReActAgent::new': { id: 'type-duplex-react-agent', method: 'new(card, runtime_config, context_engine_config)' },
      DuplexReActAgent: 'type-duplex-react-agent',
      'Arc<DuplexReActAgent>': 'type-duplex-react-agent',
      DuplexControllerConfig: 'type-duplex-controller-config',
      'configure_with_config': 'fn-chain-configure-controller',
      ContextEngineConfig: 'type-context-engine-config',
      ContextEngine: 'type-context-engine',
      DuplexAbilityManager: 'type-duplex-ability-manager',
      DuplexController: 'type-duplex-controller',
      ReactLoop: 'type-react-loop',
      AgentCallbackManager: 'type-agent-callback-manager',
      ReactRuntimeConfig: 'type-react-runtime-config',
      DuplexHostAgent: 'type-duplex-host-agent',
      ReActTaskExecutor: 'type-react-task-executor',
      RoutingEventHandler: 'type-routing-event-handler',
      SessionUaGate: 'type-session-ua-gate',
      BaseError: 'type-base-error',
      invoke_controller: 'fn-duplex-react-agent-invoke-controller',
      stream: 'fn-duplex-react-agent-stream',
    },
    fresh: true,
    reviewed: true,
    request: [
      { name: 'card', type: 'AgentCard', required: true, link: 'type-agent-card', desc: 'agent 身份、说明和输入/输出 schema；所有权移入新 Agent' },
      { name: 'runtime_config', type: 'ReactRuntimeConfig', required: true, link: 'type-react-runtime-config', desc: 'ReAct 模型、system prompt、轮次、处理器、历史、工具暴露和流式策略' },
      { name: 'context_engine_config', type: 'Option<ContextEngineConfig>', required: true, typeLinks: { ContextEngineConfig: 'type-context-engine-config' }, desc: 'Some 使用指定上下文配置；None 使用 ContextEngineConfig::default()，上下文引擎仍会创建', descLinks: { ContextEngine: 'type-context-engine' } },
    ],
    response: [
      { name: 'agent', type: 'Result<Arc<DuplexReActAgent>, BaseError>', desc: '成功时为已经完成 Controller / Executor / Handler 接线的共享 Agent；初始化失败时返回 BaseError', typeLinks: { DuplexReActAgent: 'type-duplex-react-agent', BaseError: 'type-base-error' }, descLinks: { Controller: 'type-duplex-controller', Executor: 'type-react-task-executor', Handler: 'type-routing-event-handler' } },
    ],
    examples: [
      {
        text: '下面展示最小装配顺序。ReactRuntimeConfig 决定 ReactLoop 如何调用模型；ContextEngineConfig 决定每个模型上下文的默认窗口。new 返回 Arc，因此不需要也不能再调用一个公开 build。',
        links: {
          ReactRuntimeConfig: 'type-react-runtime-config',
          ReactLoop: 'type-react-loop',
          ContextEngineConfig: 'type-context-engine-config',
        },
        code: 'use openjiuwen_core::context_engine::context_engine_config::ContextEngineConfig;\nuse openjiuwen_core::duplexagent::duplex_react_agent::DuplexReActAgent;\nuse openjiuwen_core::duplexagent::react::ReactRuntimeConfig;\nuse openjiuwen_core::single_agent::react_agent_config::ReActAgentConfig;\n\n// card 已由前一步 AgentCard::new + set_input_params 构造。\nlet mut react_config = ReActAgentConfig::new();\nreact_config.configure_model_client(\n    "openai",\n    "${API_KEY}",\n    "https://api.example.com/v1",\n    "your-model",\n    true,\n);\n\nlet runtime_config = ReactRuntimeConfig::new(\n    react_config,\n    "你是一个严谨的出行助手。",\n);\n\nlet mut context_config = ContextEngineConfig::default();\ncontext_config.default_window_round_num = Some(10);\n\nlet agent = DuplexReActAgent::new(\n    card,\n    runtime_config,\n    Some(context_config),\n).await?;\n\n// agent: Arc<DuplexReActAgent>；构造完成，但尚未处理任何会话输入。',
      },
    ],
  },

  {
    id: 'fn-chain-configure-controller',
    module: '外部接口',
    name: '配置 DuplexController（configure_with_config）',
    method: '函数',
    path: 'crates/openjiuwen-core/src/duplexagent/duplex_react_agent.rs:653',
    summary: '用完整的 DuplexControllerConfig 替换 Agent / Controller 当前配置，重接 UA 原子性，并按配置重建内置 delegation rails。',
    detail: 'configure_with_config(config) 是 Arc<DuplexReActAgent> 构造完成后的类型化配置入口。方法接收 &self，因此 Agent 已被 Arc 共享后仍可调用。它配置的是 Agent 持有的 DuplexController 及其配套 rails，不是创建一个新 Controller。\n\n'
      + '这是“整份替换”而不是增量更新：传入的 DuplexControllerConfig 会覆盖 Agent 的上一份快照，并写入 DuplexController 与 RoutingEventHandler 共享的实时配置。若希望保留其他默认值，常见做法是从 DuplexControllerConfig::default() 开始，只修改关心的字段；再次调用时也不会自动保留上次对象里未复制过来的值。JSON object 的字段级合并是 configure_shared 的另一套语义。\n\n'
      + '应用顺序：\n'
      + '1. 先注销上一次配置自动安装的 rails，防止重复配置后同一回调触发多次；手工注册的业务 rail 不在这个自动清理列表中；\n'
      + '2. 替换 Agent 配置快照并调用 DuplexController::set_config，使 RoutingEventHandler 看到新的 matcher / 并行协调等实时开关；\n'
      + '3. 重新执行 wire_ua_atomicity：enable_session_ua_atomicity=true 时接入真实 UaCommitListener，否则接入 no-op listener；\n'
      + '4. DuplexDelegationRails::apply_to 按 RailRole 和开关安装标准 rail：Host 安装宿主委派 rail；Worker + UA 原子性安装 worker 中断与后台历史 rail；enable_mcp_input_resp 安装 MCP 输入恢复 rail；allow_parallel_session_queries 安装 task-scope 模型过滤 rail。\n\n'
      + '边界：DuplexController、ParallelEventQueue、DuplexTaskScheduler 和 matcher 注册表已经在 DuplexReActAgent::new 中创建，本方法不会重建这些对象。当前实现中 Controller / RoutingEventHandler 读取共享的实时配置，而 event queue / scheduler 内部仍保留构造时建立的部分配置快照；因此不要把 configure_with_config 理解为重新初始化整个调度子系统。',
    detailLinks: {
      'configure_with_config(config)': { id: 'type-duplex-react-agent', method: 'configure_with_config(config)' },
      DuplexReActAgent: 'type-duplex-react-agent',
      DuplexControllerConfig: 'type-duplex-controller-config',
      DuplexController: 'type-duplex-controller',
      RoutingEventHandler: 'type-routing-event-handler',
      'configure_shared': { id: 'type-duplex-react-agent', method: 'configure_shared(config)' },
      rails: 'type-agent-rail',
      'DuplexController::set_config': { id: 'type-duplex-controller', method: 'config() / set_config(config)' },
      'wire_ua_atomicity': { id: 'type-duplex-controller', method: 'wire_ua_atomicity(react_loop)' },
      UaCommitListener: 'type-ua-commit-listener',
      'DuplexDelegationRails::apply_to': 'type-duplex-delegation-rails',
      RailRole: 'type-rail-role',
      ParallelEventQueue: 'type-parallel-event-queue',
      DuplexTaskScheduler: 'type-duplex-task-scheduler',
      'DuplexReActAgent::new': 'fn-chain-build-agent',
    },
    fresh: true,
    reviewed: true,
    request: [
      { name: 'config', type: 'DuplexControllerConfig', required: true, desc: '完整的 duplex 控制器配置；按值移入并整体替换当前快照', link: 'type-duplex-controller-config' },
    ],
    response: [
      { name: '—', type: 'Result<(), BaseError>', desc: '配置、UA 接线和内置 rail 安装全部成功时返回 Ok(())；任一步失败时返回 BaseError', typeLinks: { BaseError: 'type-base-error' }, descLinks: { rail: 'type-agent-rail' } },
    ],
    examples: [
      {
        text: '这是 Host 角色的一份完整配置。因为 configure_with_config 是整份替换，先从 default() 建立完整基线，再修改需要的字段。allow_parallel_session_queries 默认就是 true，此处显式设置是为了说明它会安装 task-scope 模型过滤 rail。',
        links: {
          'configure_with_config': { id: 'type-duplex-react-agent', method: 'configure_with_config(config)' },
          DuplexControllerConfig: 'type-duplex-controller-config',
          rail: 'type-agent-rail',
        },
        code: 'use openjiuwen_core::duplexagent::base::{\n    DuplexControllerConfig,\n    RailRole,\n};\n\nlet mut controller_config = DuplexControllerConfig::default();\ncontroller_config.set_rail_role(RailRole::Host);\ncontroller_config.set_allow_parallel_session_queries(true);\ncontroller_config.set_enable_session_ua_atomicity(true);\ncontroller_config.set_enable_background_completion_event(true);\ncontroller_config.set_enable_mcp_input_resp(true);\n\nagent\n    .configure_with_config(controller_config)\n    .await?;\n\n// 同一个 Arc<DuplexReActAgent> 现在使用新配置；Controller 本身没有被重建。',
      },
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
    summary: 'MCP input response / resume 处理 rail（System 开启，Media 关闭；Path C）。',
    highlight: true,
    top: 2,
    detail: 'MCP input response / resume 处理 rail（单元结构体，DuplexDelegationRails 按配置注册）——route submit_mcp_input_resp（Java 保留的唯一 MCP input_resp 路径）回到等待中的 MCP 任务。三个钩子：\n'
      + '1. before_model_call：resume 链每轮首次（llm_iteration==1 且未注入）注入 resume hint system 消息——含 schema 示例 JSON（build_example_content_json）与任务 message，教 LLM 怎么填 submit_mcp_input_resp；\n'
      + '2. before_tool_call：拦截 submit_mcp_input_resp——无挂起条目则拒绝（"本 session 没有等待续答的 MCP 任务"）；单条目时 parse_content_object 规整 content、missing_required_keys 对照 schema 查缺必填键（缺则拒绝让 LLM 重试），通过后组装 {mcp_task_id, correlation_id, content} → try_complete_pending 完成 registry；\n'
      + '3. after_tool_call：续答成功后注册 deferred A2A settle、重指 MCP↔A2A bridge 与活任务上下文到当前 A2A task id、force-finish 宿主回合——插话/多窗口路由继续跟随续答流。\n\n'
      + 'rail 内无 LLM：只做纯代码校验与路由，LLM 在 rail 上游按 hint 生成答复。',
    detailLinks: { McpPendingInputRegistry: 'type-mcp-pending-input-registry', McpTaskClientCapabilities: 'type-mcp-task-client-capabilities', McpInputRespJsonUtil: 'type-mcp-input-resp-json-util', DuplexDelegationRails: 'type-duplex-delegation-rails' },
    request: [],
    response: [],
    methods: [
      { name: 'before_model_call(ctx)', params: '&AgentCallbackContext', paramsLinks: { AgentCallbackContext: 'type-agent-callback-context' }, returns: '无', desc: '注入 resume hint（每轮一次，MCP_RESUME_HINT_INJECTED flag + llm_iteration==1 双守卫）' },
      { name: 'before_tool_call(ctx)', params: '&AgentCallbackContext', paramsLinks: { AgentCallbackContext: 'type-agent-callback-context' }, returns: '无', desc: '拦截 submit_mcp_input_resp：校验 pending / content 必填键，组装 input_resp 并 try_complete_pending；失败拒绝（skip 虚拟工具）' },
      { name: 'after_tool_call(ctx)', params: '&AgentCallbackContext', paramsLinks: { AgentCallbackContext: 'type-agent-callback-context' }, returns: '无', desc: '续答成功后：注册 deferred A2A settle、重指 bridge 与活任务上下文、force-finish 宿主回合' },
      { name: 'priority()', params: '无', returns: 'i32', desc: 'AgentRail trait 实现：12（匹配 Java setPriority(12)）', descLinks: { AgentRail: 'type-agent-rail' } },
      { name: 'default()', params: '无', returns: 'Self', desc: 'Default 实现：单元结构体（无字段）默认构造' },
    ],
    privateMethodsTitle: '内部辅助（4）',
    privateMethods: [
      { name: 'is_delegate_session(session_id)', params: '&str', returns: 'bool', desc: 'session id 是否含 delegate 中缀（DELEGATE_SESSION_INFIX）' },
      { name: 'as_agent_session(ctx)', params: '&AgentCallbackContext', paramsLinks: { AgentCallbackContext: 'type-agent-callback-context' }, returns: 'Option<&AgentSessionApi>', returnsLinks: { AgentSessionApi: 'type-agent-session-api' }, desc: '取 ctx.session 的 AgentSessionApi 视图', descLinks: { AgentSessionApi: 'type-agent-session-api' } },
      { name: 'resolve_task_client(ctx, tool_name)', params: '&AgentCallbackContext, &str', paramsLinks: { AgentCallbackContext: 'type-agent-callback-context' }, returns: 'Option<Arc<dyn McpTaskClientCapabilities>>', returnsLinks: { McpTaskClientCapabilities: 'type-mcp-task-client-capabilities' }, desc: '（async）镜像 Java resolveTaskClient：宿主 agent → DuplexAbilityManager → resolve_task_client_capabilities；工具名空/空白回退 "uiagent_action"', descLinks: { DuplexAbilityManager: 'type-duplex-ability-manager' } },
      { name: 'submit_mcp_input_resp_tool_card()', params: '无', returns: 'ToolCard', returnsLinks: { ToolCard: 'type-tool-card' }, desc: '虚拟工具卡：submit_mcp_input_resp——properties.content（object + additionalProperties，描述注明 content 须匹配 resume hint 的 requestedSchema），required=["content"]' },
    ],
    java: {
      name: 'McpInputRespRail（final class extends AgentRail）',
      location: 'Rails 管道（duplex 会话）',
      def: 'openjiuwen_extension/.../core/duplexagent/async/rails/McpInputRespRail.java:58',
      note: 'rust AgentRail 钩子不可变：效果经 rail_writeback（stash_inputs / stash_extra）暂存，AgentCallbackManager 在每个 rail 后应用。',
    },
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
    detailLinks: { ControllerOutputPayload: 'type-controller-output-payload', McpAsyncTaskContext: 'type-mcp-async-task-context', drain_stream_for_answer: { id: 'type-mcp-async-task-context', method: 'drain_stream_for_answer(stream)' } },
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
