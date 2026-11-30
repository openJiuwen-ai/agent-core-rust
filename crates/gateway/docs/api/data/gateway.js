// Gateway 接口文档。使用 index.html 的条目格式；独立页由 tools/build-gateway.mjs 生成。
// 只描述现有公开契约。源码中的私有实现与未来接口建议不列为可用 API。
const DOC_GATEWAY = (() => {
  const groups = ['Gateway · 从这里开始', 'Gateway · Host 装配', 'Gateway · 任务管理',
    'Gateway · 生命周期', 'Gateway · 平台接入', 'Gateway · 数据与状态', 'Gateway · 高级扩展'];
  const links = {
    CoreDeps: 'gateway-core-deps', GatewayPolicy: 'gateway-policy', RunKind: 'gateway-policy',
    RegisteredTool: 'gateway-tools', ChannelService: 'gateway-channel', ChannelHandle: 'gateway-channel-handle',
    CronService: 'gateway-cron', CronHandle: 'gateway-cron-handle', CronConfig: 'gateway-cron',
    FileGatewayStore: 'gateway-store', Binding: 'gateway-binding', Target: 'gateway-binding',
    JobService: 'gateway-jobs', JobSpec: 'gateway-job', Job: 'gateway-job',
    Schedule: 'gateway-schedule', ScheduleRule: 'gateway-schedule',
    ChannelAdapter: 'gateway-adapter', InboundSink: 'gateway-inbound', VerifiedMessage: 'gateway-inbound',
    Accepted: 'gateway-inbound', ChannelOutbox: 'gateway-outbox', ChannelRegistry: 'gateway-registry',
    ChannelCapabilities: 'gateway-capabilities', ScheduledDelivery: 'gateway-capabilities',
    SendFailure: 'gateway-send-result', DeliveryOutcome: 'gateway-send-result',
    FeishuAdapter: 'gateway-feishu', FeishuConfig: 'gateway-feishu', FeishuReceiveMode: 'gateway-feishu',
    FeishuPairing: 'gateway-feishu-pair', FeishuPairingRecord: 'gateway-feishu-pair',
    WechatAdapter: 'gateway-wechat', WechatConfig: 'gateway-wechat', WechatStatus: 'gateway-wechat',
    WechatPairing: 'gateway-wechat-login', WechatLoginQr: 'gateway-wechat-login',
    WechatAccountInfo: 'gateway-wechat-login', Clock: 'gateway-clock', SystemClock: 'gateway-clock',
    State: 'gateway-state', WorkItem: 'gateway-work', WorkSource: 'gateway-work', WorkStatus: 'gateway-work',
    Delivery: 'gateway-delivery', DeliveryStatus: 'gateway-delivery',
    schedule_tools: 'gateway-schedule-tools', ScheduleCreateTool: 'gateway-schedule-tools',
  };
  const refs = text => Object.fromEntries(Object.entries(links).filter(([key]) =>
    new RegExp('(^|[^A-Za-z0-9_])' + key + '($|[^A-Za-z0-9_])').test(text || '')));
  const field = (name, type, desc) => ({name, type, desc, typeLinks: refs(type), descLinks: refs(desc)});
  const input = (name, type, desc) => ({...field(name, type, desc), required: true});
  const method = (name, params, returns, desc) => ({name, params, returns, desc,
    paramsLinks: refs(params), returnsLinks: refs(returns), descLinks: refs(desc)});
  const sample = (text, code) => ({text, code, links: refs(text)});
  const entry = (slug, group, name, path, summary, detail, extra = {}) => ({
    id: 'gateway-' + slug, module: groups[group], name, path, summary, detail,
    method: 'Rust', request: [], response: [], noIo: true, detailLinks: refs(detail), ...extra,
  });
  return [
    entry('overview', 0, 'Gateway：先理解四个角色', 'crates/gateway/src/lib.rs',
      'Host 决定配置与授权，Channel 收发消息，Cron 触发任务，Core 执行 Agent。',
      'Gateway 是嵌入 Host 进程的 Rust 库，crate 名为 openjiuwen-gateway，导入路径为 openjiuwen_gateway。它不另起网关或独立执行引擎。\n\n'
      + '举例：用户在飞书里说“每天 9 点给我一条提醒”。Channel 接收并保存消息，真实 Core Agent 调用计划工具保存 Job；每天到点，Cron 创建一次新的 Run，Core 生成结果，Channel 负责发回原会话。\n\n'
      + 'Host 提供模型、工具、业务身份与工作目录，并持有运行句柄。Gateway 负责去重、计划触发、工作记录和投递重试。\n\n'
      + '建议阅读顺序：最小 Host → CoreDeps / GatewayPolicy → ChannelService → JobService / Schedule → 生命周期。只有新增平台时才需要实现 ChannelAdapter。', {
        method: '入门', top: 10,
        fieldsTitle: '先分清这四件事',
        fields: [field('Host', '应用进程', '决定给谁服务、使用哪个模型、允许哪些工具、何时停止。'),
          field('Channel', '消息接入与投递', '平台事件被可靠保存后才确认；模型执行和出站发送在后台进行。'),
          field('Cron', '计划触发与执行', '每次触发有独立 session/run，不继承创建计划时的聊天历史。'),
          field('Core', '真实 Agent Runtime', '运行模型和业务工具，保存实际对话与执行快照。')],
        examples: [sample('三个对象不要混淆：计划保存成功，不代表已经执行；执行成功，也不代表消息已经送达。',
          'Job（每天 9 点的计划）\n  └─ WorkItem（今天 9 点这一次执行）\n       └─ Delivery（把这一次结果发回原会话）'),
          {text: '下一步：阅读最小 Host，了解从依赖装配到正常退出的完整代码。', links: {'最小 Host': 'gateway-quickstart'}}],
      }),
    entry('quickstart', 0, '最小 Host：从装配到退出', 'crates/gateway/docs/api/examples/gateway-host/src/lib.rs',
      '已有 CoreDeps 和已授权 adapter 时，用一个函数启动 Channel + Cron。',
      '先准备三个条件：① 当前进程已有 Tokio runtime；② Host 已提供 CoreDeps；③ 平台 adapter 已配置并完成授权。\n\n'
      + '示例中的 serve 是本页配套样例定义的 Host 函数，不是 Gateway SDK 新增接口。它先打开 FileGatewayStore，再装配 ChannelService、JobService 和 CronService。\n\n'
      + 'schedule_tools 只注册聊天计划工具，是否可用仍由 GatewayPolicy 决定。两域恢复后开始接收事件；Host 同时等待退出信号和两个服务的失败通知。\n\n'
      + '没有现成 CoreDeps？请继续看“完整入口”，那里包含真实模型工厂、SQLite、飞书配对记录及精确会话授权。', {
        method: '示例', top: 9,
        request: [input('core', 'CoreDeps', '真实 Core 执行依赖；不是模拟 Runtime。'),
          input('state_file', '&Path', '当前 Host 专用状态路径；与其他正在运行的 Host 分开。'),
          input('instance_id', '&str', '稳定实例 ID，必须与 adapter 内配置一致。'),
          input('adapter', 'Arc<dyn ChannelAdapter>', '已经配置、登录/配对的适配器。'),
          input('stop', 'Future<Output = Result<()>>', 'Host 退出信号，如 Ctrl+C；不是页面关闭事件。')],
        response: [field('serve().await', 'Result<()>', '正常退出返回 Ok；启动、后台或排空错误返回 Err。')], noIo: false,
        examples: [sample('完整装配代码。复用 Host 的 Tokio runtime；所有清理都 await 后才组合错误。', GATEWAY_HOST_LIB)],
        analysisTitle: '启动成功意味着什么',
        analysis: 'Gateway ready 表示服务和 adapter 达到启动契约，不代表模型调用或真实消息链路已经验收。共享 deadline 的 drain 等待当前任务，并不保证在平台不可用时发完所有积压。',
      }),
    entry('complete-host', 0, '完整入口：真实模型与飞书 Host', 'crates/gateway/docs/api/examples/gateway-host/src/main.rs',
      '不依赖 VA/Tauri，展示模型、SQLite、授权和 Ctrl+C 的完整接线。',
      '这个可运行例子读取已完成的飞书私聊配对记录，启动飞书 WebSocket 和 Cron。Host 只允许该 owner、该机器人和该私聊组合。\n\n'
      + 'Chat 可管理计划；Cron 没有业务工具，只能执行模型文本任务。若要查询天气或操作设备，需要 Host 显式注册对应工具并授予 Cron。\n\n'
      + '目录：crates/gateway/docs/api/examples/gateway-host。Cargo.toml 直接依赖本仓库 Gateway 与 Core；可离线阅读此页，但编译需要已有 Rust 工具链和依赖缓存。', {
        method: '示例', top: 8,
        examples: [sample('在 jiuwen-core 仓库根目录运行。--help 不读取凭据、不建业务状态、不联网。',
          'cargo check --manifest-path crates/gateway/docs/api/examples/gateway-host/Cargo.toml --locked --offline --all-targets --target-dir target\n'
          + 'cargo run --manifest-path crates/gateway/docs/api/examples/gateway-host/Cargo.toml --locked --offline --target-dir target -- --help'),
          sample('在运行 Host 的 Windows 机器上设置；尖括号必须替换。新环境尚未缓存依赖时，移除 --offline。使用专用测试机器人，或先正常停止消费同一机器人事件的旧 Host。',
            "$env:GATEWAY_DEMO_ROOT = 'D:\\jiuwen-gateway-demo-state'\n$env:GATEWAY_DEMO_OWNER = 'demo-local'\n$env:GATEWAY_DEMO_INSTANCE = 'feishu-demo'\n"
            + "$env:FEISHU_BINDING_FILE = '<已完成私聊配对的记录绝对路径>'\n$env:FEISHU_APP_ID = '<应用 ID>'\n$env:FEISHU_APP_SECRET = '<应用密钥>'\n"
            + "$env:MODEL_API_BASE = '<OpenAI 兼容 API base URL>'\n$env:MODEL_API_KEY = '<模型密钥>'\n$env:MODEL_NAME = '<模型名称>'\n"
            + 'cargo run --manifest-path crates/gateway/docs/api/examples/gateway-host/Cargo.toml --locked --offline --target-dir target'),
          sample('完整入口源码。私聊配对文件可由现有 feishu_setup 示例生成；具体步骤见 crates/gateway/LIVE_VALIDATION.md。', GATEWAY_HOST_MAIN),
          sample('样例依赖。gateway 本身不是 VA 的一部分。', GATEWAY_HOST_CARGO)],
        analysisTitle: '预期结果与失败处理',
        analysis: '启动后看到 Gateway ready；手工向配对私聊发送消息后才验证模型和回复。Ctrl+C 后看到 ingress/chat/cron/outbound 四项排空结果。\n'
          + '缺环境变量：补齐指定变量。状态被占用：检查另一个 Host，不删除锁文件绕过。配对身份不匹配：使用属于当前应用的记录。\n'
          + '本例的编译与帮助入口已本地验证；真实平台、模型和设备验收需在实际环境另做。',
      }),
    entry('features', 0, '依赖与 feature：按平台启用', 'crates/gateway/Cargo.toml',
      '选择飞书、个人微信及模型/会话存储扩展，避免误开不需要的平台。',
      '如果 Host 自己装配模型和 SessionStore，只需要启用实际使用的功能。Gateway 依赖真实 Core react_agent；禁用默认 feature 不会移除 Core。\n\n'
      + '根路径 feishu、schedule、tools 是兼容重导出，规范路径分别是 channel::adapters::feishu、cron::schedule、cron::tools。lifecycle 模块虽然公开，但内部 Tasks/pause 不是 Host API。', {
        fields: [field('default', 'feishu', '默认启用飞书。只使用微信时建议 default-features = false。'),
          field('feishu', '可选平台', '飞书 WebSocket/Webhook、配对与文本发送。'),
          field('wechat', '可选平台', '个人微信 iLink 登录、长轮询、配对和条件投递；不会自动启用飞书。'),
          field('openai', 'Core provider', '转开 Core models-openai，供 OpenAI 兼容模型入口使用。'),
          field('sqlite', 'Core SessionStore', '转开 Core store-sqlite；Gateway 计划状态仍是 JSON。')],
        examples: [sample('从同级业务仓库的 Cargo.toml 引用时，按实际目录调整 path。',
          '[dependencies]\nopenjiuwen-gateway = { path = "../jiuwen-core/crates/gateway", default-features = false, features = ["wechat"] }')],
      }),
    entry('core-deps', 1, 'CoreDeps：把真实 Core 交给 Gateway', 'crates/gateway/src/core_run.rs',
      '一次装配模型工厂、会话存储、工具、授权与并发限额。',
      '导入：openjiuwen_gateway::core_run::CoreDeps。\n\n'
      + 'CoreDeps 是一组依赖，不是另一个 Runtime。Channel 和 Cron 收到工作后，使用这些依赖建立每次运行的真实 ReactRuntime。Host 负责模型和业务工具，Gateway 负责什么时候执行、如何记录与回发。\n\n'
      + 'store 保存 Core session/run 快照；FileGatewayStore 保存计划、接纳工作和投递状态。两个 store 的用途不同。', {
        fields: [field('store', 'Arc<dyn SessionStore>', 'Core 会话存储。生产重启恢复应使用持久化后端；内存后端不保存跨重启快照。'),
          field('factory', 'Arc<dyn ReactAgentFactory>', '按 ToolExecutionContext 创建 ReActAgent，选择模型、系统提示词和模型参数。'),
          field('gate', 'Arc<dyn ToolGate>', 'Host 工具执行决策。和工具名称白名单共同工作。'),
          field('workspace', 'WorkspaceBinding', 'Host 的执行目录和工作区身份；声明路径不等于建立操作系统沙箱。'),
          field('tools', 'Vec<RegisteredTool>', '业务工具及其 schema。注册不等于授权。'),
          field('policy', 'Arc<dyn GatewayPolicy>', '决定谁可以执行和接收，以及 Chat/Cron 各自允许哪些工具。'),
          field('config', 'ReactRuntimeConfig', '真实 Core Runtime 的运行参数，例如 max_iterations。'),
          field('capacity', 'Option<Arc<Semaphore>>', '可选的共享并发限制。只有使用同一 semaphore 的运行路径才会共同受限。')],
        methods: [method('validate_scheduled_policy(&self, binding)', 'binding: &Binding', 'Result<()>', '验证 Cron 不被授予 schedule_* 或未注册工具；JobService 自动调用相关验证。'),
          method('build_runtime(&self, work, extra)', 'work: &WorkItem, extra: &[RegisteredTool]', 'Result<ReactRuntime>', '高级入口：按 work 创建 Runtime。普通 Host 交给 worker 驱动，不需自己读取 WorkItem 再运行。')],
        examples: [{text: '完整构造可以直接查看完整入口；其中 factory 返回真实 ReActAgent，没有模拟执行器。', links: {'完整入口': 'gateway-complete-host'}}],
      }),
    entry('policy', 1, 'GatewayPolicy：身份与工具授权', 'crates/gateway/src/core_run.rs',
      'Host 实现两个方法，分别回答“能否服务此会话”和“本轮能用哪些工具”。',
      '导入：openjiuwen_gateway::core_run::{GatewayPolicy, RunKind}。trait 要求 Send + Sync。\n\n'
      + 'check_binding 在接纳、执行、发送等关键位置检查业务授权。allowed_tools 按 RunKind::Chat / Cron 返回名称集合。不要直接相信模型传入的 owner 或目标；Binding 来自可信 Host/adapter。\n\n'
      + '例如 Chat 可用 schedule_create 来保存提醒；Cron 执行提醒时不能再创建另一条计划。自动运行需要的业务工具，必须由 Host 单独授权给 Cron。', {
        methods: [method('check_binding(&self, binding)', 'binding: &Binding', 'Result<()>', '允许返回 Ok；不允许返回 Error::Denied。可比较精确的 owner/instance/tenant/conversation/thread。'),
          method('allowed_tools(&self, binding, kind)', 'binding: &Binding, kind: RunKind', 'Result<BTreeSet<String>>', '返回本轮授权名称。名称必须已有对应工具；Cron 禁止 schedule_*。')],
        fieldsTitle: '运行类型', fields: [field('RunKind::Chat', '聊天', '来自当前可信聊天的运行，可以按策略授予计划管理工具。'),
          field('RunKind::Cron', '定时任务', '独立 session/run，不可授予计划管理工具。')],
        examples: [sample('典型授权结果，不是所有应用必须采用的默认配置。',
          'Chat -> { schedule_create, schedule_list, schedule_get,\n          schedule_update, schedule_set_enabled, schedule_delete }\nCron -> { read_authorized_sensor }  // 需另外注册真实业务工具')],
        analysisTitle: '常见误用', analysis: '不要把桌面全部工具自动视为外部聊天和无人值守任务的允许集合。工具注册清单表示“实现存在”，allowed_tools 表示“本轮允许调用”。',
      }),
    entry('tools', 1, 'RegisteredTool：工具实现与 schema', 'crates/gateway/src/core_run.rs',
      '把一个真实业务工具及参数描述注册到 Core 运行依赖。',
      '导入：openjiuwen_gateway::core_run::RegisteredTool。\n\n'
      + 'tool 是可带执行上下文的 ContextualTool，schema 是模型可见的 ToolInfo。schema.name 必须等于 tool.name()。\n\n'
      + '通常把业务工具放入 CoreDeps.tools，再由 Policy 分别授予 Chat 和 Cron。聊天专有工具可经 ChannelService::register_run_tool 注册，例如 schedule_tools 返回的计划工具。', {
        fields: [field('tool', 'Arc<dyn ContextualTool>', '真实业务调用，接收 ToolExecutionContext；业务幂等、权限及取消契约仍需工具实现保证。'),
          field('schema', 'ToolInfo', '模型可见的名称、说明与参数 schema。不要用 prompt 替代参数/业务检查。')],
        examples: [sample('接线片段：business_tool 和 schema 由 Host 提供。还需在 GatewayPolicy 中授予对应名字。',
          'let registered = RegisteredTool {\n    tool: business_tool,\n    schema,\n};\ncore.tools.push(registered);')],
      }),
    entry('binding', 1, 'Binding / Target：谁的任务，发到哪里', 'crates/gateway/src/model.rs',
      '将本地业务身份与一个稳定的平台会话绑定；计划创建后不能随便换目标。',
      '导入：openjiuwen_gateway::model::{Binding, Target}。\n\n'
      + 'owner 是 Host 的业务身份；Target 是平台定位信息。例如飞书 tenant_id 是租户标识、conversation_id 是聊天 ID；微信 tenant_id 使用 bot_id、conversation_id 使用私聊用户标识。\n\n'
      + '任务、工作与投递都携带可信 Binding。session 按完整 Binding 隔离，不把另一用户、实例或线程的聊天历史混用。', {
        fields: [field('Binding.owner', 'String', '本地业务身份；不能让模型自由指定。'),
          field('Binding.target', 'Target', '该身份获准使用的平台会话。'),
          field('Target.instance_id', 'String', 'Host 注册的稳定机器人实例 ID；必须与 adapter 配置匹配，不能复用于另一个机器人。'),
          field('Target.tenant_id', 'String', '平台租户或账号隔离标识。'),
          field('Target.conversation_id', 'String', '回发的聊天/用户标识。'),
          field('Target.thread_id', 'Option<String>', '线程维度；具体 adapter 是否支持线程回复另看平台能力。')],
        methods: [method('validate(&self)', '无', 'Result<()>', '检查 owner/instance/tenant/conversation 非空且不超过 512 字节；不验证平台身份真实性。'),
          method('session_key(&self)', '无', 'String', '当前实现为 Binding 的 JSON 编码，供会话映射使用；Host 不应解析或固定其格式。')],
        examples: [sample('结构示意。实际字段来自配对记录/可信身份映射，不从用户输入照抄。',
          'Binding {\n    owner: "local-user".into(),\n    target: Target {\n        instance_id: "feishu-reminder".into(),\n        tenant_id: verified_tenant,\n        conversation_id: verified_chat,\n        thread_id: None,\n    },\n}')],
      }),
    entry('store', 1, 'FileGatewayStore：打开并持有状态', 'crates/gateway/src/store.rs',
      '可靠保存计划、工作和投递；同一文件只允许一个 Host 持有。',
      '导入：openjiuwen_gateway::store::FileGatewayStore。\n\n'
      + 'open_exclusive 会创建目录与锁文件，打开或初始化 JSON。Host 用 Arc 让 Channel、Cron、JobService 共享它；最后一个引用释放后才释放独占锁。\n\n'
      + '当前后端是单文件存储，不支持多个 Host 分布式共同调度。状态上限 16 MiB；损坏或不认识的 schema 会报错并保留原文件。', {
        methods: [method('open_exclusive(path)', 'path: impl AsRef<Path>', 'Result<Self>', '打开/初始化状态并拿独占锁。锁冲突返回 Conflict；损坏 JSON 返回 Json；不支持的 schema 返回 Invalid。'),
          method('default_path()', '无', 'Result<PathBuf>', '用户目录下 .jiuwen-core/cron_jobs.json。产品 Host 通常传自己的路径。'),
          method('path(&self)', '无', '&Path', '读取该 store 的绝对路径。'),
          method('snapshot(&self)', '无', 'Result<State>', '全量只读副本；不按 owner 自动过滤，适合可信诊断，不能原样暴露给 UI/远程调用者。')],
        examples: [sample('已有 Host 选定的独立路径；所有服务共用同一个 Arc。',
          'let store = Arc::new(FileGatewayStore::open_exclusive(state_file)?);')],
        analysisTitle: '恢复边界', analysis: 'Gateway JSON 不保存完整 Core 对话。若 Core 使用 InMemorySessionStore，重启会丢失 Core 快照；只保留 JSON 不能保证断点续跑。不要手改正在运行的 JSON，也不要把未知执行状态改回 Pending 来强制重跑。',
      }),
    entry('channel', 1, 'ChannelService：接入消息并启动后台工作', 'crates/gateway/src/channel/service.rs',
      '注册平台实例，启动接收、聊天 worker 与 outbox。',
      '导入：openjiuwen_gateway::channel::ChannelService。\n\n'
      + 'new 只装配，不监听网络。先 register 平台实例及 register_run_tool，再 start().await。start 消费 Service，返回 ChannelHandle 供 Host 监督和关闭。\n\n'
      + '接收路径先保存消息，再 ACK；模型执行不阻塞协议确认。发送失败仅由 outbox 处理，不重新执行已经完成的业务。', {
        methods: [method('new(store, core, clock)', 'Arc<FileGatewayStore>, CoreDeps, Arc<dyn Clock>', 'Self', '装配共享状态、Core 依赖及时间源。'),
          method('register(&mut self, id, adapter)', 'id: impl Into<String>, adapter: Arc<dyn ChannelAdapter>', 'Result<()>', '启动前注册实例。空 ID 为 Invalid；重复 ID 为 Conflict。'),
          method('register_run_tool(&mut self, tool)', 'tool: RegisteredTool', 'Result<()>', '只加入聊天的额外工具；校验名称一致且无重复；Policy 仍需授权。'),
          method('capabilities(&self)', '无', 'ChannelRegistry', '传给 JobService 验证目标计划发送能力。'),
          method('outbox(&self)', '无', 'ChannelOutbox', '传给 CronService 保存和发送运行结果。'),
          method('inbound(&self, instance_id)', 'instance_id: &str', 'Result<InboundSink>', '高级接入入口，要求实例已注册；一般由框架传给 adapter。'),
          method('reconcile(&self)', '无', 'Result<usize>', '启动前恢复分类和补结果关联；start 自动调用。不是全部重做未完成任务。'),
          method('start(self).await', '无', 'Result<ChannelHandle>', '获取本域 lease，恢复状态，等待 adapter ready 并启动后台任务。'),
          method('run_one(&self).await', '无', 'Result<bool>', '高级确定性驱动：执行一条已接受工作；没有可领取工作返回 false。普通 Host 不另开循环。')],
        examples: [sample('这段只启动 Channel。需要定时任务时按最小 Host 示例同时装配 JobService/CronService。',
          'let mut channel = ChannelService::new(store, core, clock);\nchannel.register(instance_id, authorized_adapter)?;\nlet mut handle = channel.start().await?;\n// 持有 handle，监督后台失败；退出时显式 await shutdown。')],
        analysisTitle: '常见误用', analysis: '不要丢弃返回的 handle。Channel 启动等待的是 adapter 的 ready 契约，并不保证模型密钥正确或每条消息都能发送成功。',
      }),
    entry('jobs', 2, 'JobService：管理计划的入口', 'crates/gateway/src/cron/jobs.rs',
      '创建、查询、编辑、启停与删除任务；不负责运行后台循环。',
      '导入：openjiuwen_gateway::cron::JobService。\n\n'
      + 'Host 管理 UI 通常调用这里。create 时提供可信 Binding；后续方法由 Host 提供 owner，不能直接透传模型提交的身份。\n\n'
      + 'Job 是计划，修改计划不会撤销已产生的运行和投递。需要自然语言管理时，注册 schedule_tools，它会自动使用当前聊天的可信 binding。', {
        methods: [method('new(store, registry, core, clock)', 'Arc<FileGatewayStore>, ChannelRegistry, CoreDeps, Arc<dyn Clock>', 'Self', '装配管理服务；registry 来自 channel.capabilities()。'),
          method('create(&self, spec, binding, key)', 'JobSpec, Binding, String', 'Result<Job>', '幂等创建，详见 create 页面。'),
          method('list(&self, owner)', 'owner: &str', 'Result<Vec<Job>>', '按 owner 选取后逐项检查 Policy；任何一条被拒绝时整个查询返回错误。'),
          method('get(&self, id, owner)', 'id: &str, owner: &str', 'Result<Job>', '任务不存在为 NotFound；owner 不匹配或 Policy 拒绝为 Denied。'),
          method('update(&self, id, owner, expected, spec)', '&str, &str, u64, JobSpec', 'Result<Job>', '替换完整 schedule/prompt，保留身份与目标；详见编辑页面。'),
          method('set_enabled(&self, id, owner, expected, enabled)', '&str, &str, u64, bool', 'Result<Job>', '暂停/恢复未来触发；不取消已产生工作。'),
          method('remove(&self, id, owner, expected)', '&str, &str, u64', 'Result<()>', '删除未来计划，保留历史和幂等关联。'),
          method('binding_for_run(&self, run)', 'run: &RunIdentity', 'Result<Binding>', '给计划工具使用：只接受 identity 完全匹配、仍 Running 的聊天 Inbox Run。')],
        examples: [sample('装配后可保留 Arc<JobService> 供 Host 管理操作和 schedule 工具共用。',
          'let jobs = Arc::new(JobService::new(\n    store.clone(), channel.capabilities(), core.clone(), clock.clone(),\n));')],
      }),
    entry('job-create', 2, 'JobService::create：保存一条提醒', 'crates/gateway/src/cron/jobs.rs',
      '同一个请求重试不会重复创建；身份与回发目标由 Host 固定。',
      '签名：create(&self, spec: JobSpec, binding: Binding, key: String) -> Result<Job>。同步调用，不 await。\n\n'
      + '保存前检查 Binding、业务授权、Cron 工具白名单与目标发送能力；保存时计算 next_fire。延迟规则在第一次成功保存时转成绝对时间。\n\n'
      + 'key 是应用请求幂等键，需对同一次重试保持不变。同 key 同 spec/binding 返回原任务；同 key 改参数返回 Conflict。已删除的 key 也不会悄悄复建。', {
        noIo: false, method: '同步',
        request: [input('spec', 'JobSpec', 'schedule + prompt；不包含 owner、平台目标。'),
          input('binding', 'Binding', '可信 Host 授权后的回发目标。'),
          input('key', 'String', '1..65536 字节，整个 store 内区分请求；Host 应加自己的业务命名空间。')],
        response: [field('Ok(job)', 'Job', '新任务通常 revision=1、enabled=true、finished=false；幂等重试返回已存在任务的当前值。'),
          field('Err', 'Error', '规则/文本非法为 Invalid，授权/能力不允许为 Denied，幂等键冲突为 Conflict，另可能有存储错误。')],
        examples: [sample('调用片段：jobs 与 binding 已由可信 Host 装配。相同请求重试继续使用这个 key。',
          'let job = jobs.create(\n    JobSpec {\n        schedule: Schedule::after(600)?,\n        prompt: "给我一句休息提醒".into(),\n    },\n    binding,\n    "my-host:request-42".into(),\n)?;\n// job.next_fire：实际保存的 UTC Unix 秒。')],
      }),
    entry('job-edit', 2, '编辑、暂停、恢复、删除：带上 revision', 'crates/gateway/src/cron/jobs.rs',
      '先读取任务，再用当前 revision 更新，避免覆盖另一处刚修改的内容。',
      '读取 get/list 得到 Job.revision。update、set_enabled、remove 的 expected 参数必须等于该值；每次成功更新会推进 revision，旧值再提交返回 Conflict。\n\n'
      + 'update 全量替换 schedule 和 prompt，不是部分字段 patch；不改变 Binding。暂停/删除只影响未来触发，已经产生的工作继续保留。恢复会重新计算下一次时间。\n\n'
      + '一次性计划 finished 后不能靠编辑或 enabled=true 再次执行，应创建新计划。', {
        methods: [method('update(id, owner, expected, spec)', '任务 ID、可信 owner、已读取 revision、完整 JobSpec', 'Result<Job>', '成功后返回新 revision 与新 next_fire；finished 不能编辑重启。'),
          method('set_enabled(id, owner, expected, enabled)', '任务 ID、可信 owner、revision、bool', 'Result<Job>', 'false 暂停；true 恢复。已产生的运行/投递不撤销。'),
          method('remove(id, owner, expected)', '任务 ID、可信 owner、revision', 'Result<()>', '删除未来触发，历史工作、投递和创建幂等关联继续保存。')],
        examples: [sample('暂停以后要使用返回的新 revision；发生 Conflict 时重新读取并让调用方确认变更。',
          'let current = jobs.get(&job_id, &owner)?;\nlet paused = jobs.set_enabled(&job_id, &owner, current.revision, false)?;\n// 删除这条已暂停的计划：\njobs.remove(&job_id, &owner, paused.revision)?;')],
      }),
    entry('schedule', 2, 'Schedule / ScheduleRule：三种时间规则', 'crates/gateway/src/cron/schedule.rs',
      '一次性用 at；固定间隔用 every；每天或每周的日历时间用 cron。',
      '导入 Schedule：openjiuwen_gateway::model::Schedule；ScheduleRule：openjiuwen_gateway::cron::schedule::ScheduleRule。\n\n'
      + '“10 分钟后”是一次性 at + delay_seconds；“每 10 分钟”是 every；“每天上海时间 9 点”是 cron。这三种意图不要混用。\n\n'
      + 'Rust 兼容结构仍有 expression/timezone 两个字段；序列化 JSON 使用显式 kind。不要自己拼 @at/@after/@every 内部字符串，用类型化构造函数。', {
        fieldsTitle: 'JSON 规则字段', fields: [field('At.at / At.delay_seconds', 'Option<String> / Option<u64>', '必须二选一。at 为带时区偏移的 RFC3339 整秒；delay_seconds 为相对秒数，保存时固定成绝对时间。'),
          field('Every.every_seconds', 'u64', '固定间隔秒数，至少 1 秒。'),
          field('Cron.expression', 'String', '五字段 分/时/日/月/周 或六字段 秒/分/时/日/月/周。'),
          field('timezone', 'String', 'cron 要求显式 IANA 时区；at/every 默认 UTC，用于展示，不改变绝对偏移或真实秒间隔。')],
        methods: [method('Schedule::at(unix_seconds)', 'i64', 'Result<Schedule>', '由 UTC Unix 秒构造一次性规则；是否在未来由 next_after/JobSpec 验证。'),
          method('Schedule::after(delay_seconds)', 'u64', 'Result<Schedule>', '从首次成功保存起延迟指定秒数执行一次。'),
          method('Schedule::every(every_seconds)', 'u64', 'Result<Schedule>', '固定间隔循环。'),
          method('Schedule::next_after(&self, now)', 'now: i64', 'Result<i64>', '计算下次时间；可预览规则，不创建任务。'),
          method('Schedule::rule(&self)', '无', 'Result<ScheduleRule>', '读出类型化规则。'),
          method('Schedule::is_once(&self)', '无', 'bool', '是否是一次性规则。'),
          method('schedule_schema()', '无', 'serde_json::Value', '位于 cron::schedule；返回供工具使用的 schedule JSON schema。')],
        examples: [sample('一次性：10 分钟后。', '{"kind":"at","delay_seconds":600}'),
          sample('循环：每隔 10 分钟。', '{"kind":"every","every_seconds":600}'),
          sample('每天上海时间 9 点。五字段也兼容，秒默认 0。', '{"kind":"cron","expression":"0 0 9 * * *","timezone":"Asia/Shanghai"}'),
          sample('Rust 中的日历规则与相对规则。', 'let daily = Schedule {\n    expression: "0 0 9 * * *".into(),\n    timezone: "Asia/Shanghai".into(),\n};\nlet once = Schedule::after(600)?;\nlet repeated = Schedule::every(600)?;')],
        analysisTitle: '时间语义', analysis: '星期采用 Unix 0=周日，只支持 *、0..6 数字、列表与升序范围；不支持星期名、星期步进或 7。暂不允许同时指定日和周，避免 OR/AND 歧义。\n'
          + '同一任务已有未决工作时跳过重叠触发；超出默认 60 秒容忍窗口记 Skipped，不集中补跑。默认每秒检查，但不是实时系统保证。',
      }),
    entry('schedule-tools', 2, 'schedule_tools：让聊天管理计划', 'crates/gateway/src/cron/tools.rs',
      '一次取得六个工具；模型只传任务内容和 revision，不能选择 owner/回发目标。',
      '导入：openjiuwen_gateway::cron::{schedule_tools, ScheduleCreateTool}。\n\n'
      + 'schedule_tools(Arc<JobService>) 返回 Vec<RegisteredTool>，交给 ChannelService::register_run_tool。Host 的 Chat Policy 还需授予对应名称。\n\n'
      + '工具根据当前 Running 聊天 Run 找到可信 Binding，将列表和修改限制到当前聊天。Cron 不允许调用这些工具，避免计划运行递归创建计划。', {
        methodsTitle: '模型可调用的六个工具',
        methods: [method('schedule_create', 'schedule, prompt', '任务视图 JSON', '保存计划；创建成功不表示已经执行。'),
          method('schedule_list', '{}', '{ jobs: [...] }', '当前聊天 Binding 下的任务。'),
          method('schedule_get', 'job_id', '任务视图 JSON', '读取规则、prompt、revision、enabled、finished 等。'),
          method('schedule_update', 'job_id, expected_revision, schedule, prompt', '更新后任务视图', '完整替换未来计划，目标不变。'),
          method('schedule_set_enabled', 'job_id, expected_revision, enabled', '任务视图', '暂停或恢复未来触发。'),
          method('schedule_delete', 'job_id, expected_revision', '删除状态 JSON', '移除未来计划；已有工作保留。')],
        examples: [sample('注册所有计划工具。注册后再由 Policy 选择实际允许的子集。',
          'for tool in schedule_tools(jobs.clone()) {\n    channel.register_run_tool(tool)?;\n}')],
        analysisTitle: '兼容入口与幂等', analysis: 'ScheduleCreateTool::new(jobs) 构造单个创建工具，::registered(jobs) 返回 RegisteredTool；新接入一般用 schedule_tools。工具创建 key 由当前 run_id 和完整 spec 生成，不是每次重试都生成随机 key。',
      }),
    entry('cron', 3, 'CronService / CronConfig：启动定时执行', 'crates/gateway/src/cron/service.rs',
      '后台到点产生工作，再通过真实 Core 执行；结果交给 Channel outbox。',
      '导入：openjiuwen_gateway::cron::{CronService, CronConfig}。\n\n'
      + 'new 只装配；start 启动 scheduler 和 worker，并返回 CronHandle。每次 occurrence 创建新的 session/run，不继承创建计划的聊天对话。\n\n'
      + '执行完成后只生成投递记录；平台暂时失败时重试发送，不重新运行模型或业务工具。', {
        fields: [field('CronConfig.tick_interval', 'Duration', '默认 1 秒，不能为零。'),
          field('CronConfig.misfire_grace_secs', 'i64', '默认 60 秒，不能为负；过期触发记 Skipped。')],
        methods: [method('new(store, core, outbox, clock, config)', 'Arc<FileGatewayStore>, CoreDeps, ChannelOutbox, Arc<dyn Clock>, CronConfig', 'Result<Self>', '校验调度配置，不启动后台任务。'),
          method('reconcile(&self)', '无', 'Result<usize>', '同步恢复本域；start 自动调用。'),
          method('start(self).await', '无', 'Result<CronHandle>', '获取本域 lease、恢复状态，启动 scheduler 与 worker。'),
          method('tick(&self, now)', 'now: i64', 'Result<Vec<String>>', '高级确定性驱动：创建到期 occurrence/推进计划，返回新工作 ID（可能含 Skipped），不调用模型。'),
          method('run_one(&self).await', '无', 'Result<bool>', '高级确定性驱动：执行一条已接受工作，没有可领取项返回 false。')],
        examples: [sample('调用片段，Channel 和 Cron 共用状态与 outbox。完整启动回滚见最小 Host。',
          'let cron = CronService::new(\n    store.clone(), core, channel.outbox(), clock, CronConfig::default(),\n)?;\nlet mut cron_handle = cron.start().await?;')],
      }),
    entry('channel-handle', 3, 'ChannelHandle：监督并关闭消息服务', 'crates/gateway/src/channel/handle.rs',
      '停止接收、停止领取新 Run、排空当前工作，最后停止发送。',
      '由 ChannelService::start().await 返回，没有公开构造函数。Host 应保留它直到退出。\n\n'
      + 'stop_* 只发停止信号；drain_* 会发信号并等待对应任务。deadline 是 tokio::time::Instant 的绝对截止时间。\n\n'
      + 'wait_terminated 用于发现后台错误/崩溃，不是“保持平台在线”的探针。正常运行将它与 Host 退出信号一起 select。', {
        methods: [method('wait_terminated(&mut self).await', '无', 'Result<()>', '报告后台任务终止/失败，Host 决定退出或恢复动作。'),
          method('stop_ingress(&self)', '无', '()', '停止新的平台接收。'),
          method('stop_runs(&self)', '无', '()', '停止领取新的聊天工作；不撤销已经发生的副作用。'),
          method('stop_outbound(&self)', '无', '()', '停止新的发送领取。'),
          method('drain_ingress(&mut self, deadline).await', 'Instant', 'Result<()>', '停止并等接收任务退出。'),
          method('drain_runs(&mut self, deadline).await', 'Instant', 'Result<()>', '停止新领取并等当前聊天任务退出。'),
          method('drain_outbound(&mut self, deadline).await', 'Instant', 'Result<()>', '停止新发送并等当前发送退出，不保证清空待发送队列。'),
          method('shutdown(&mut self, grace).await', 'Duration', 'Result<()>', '便捷关闭本 Channel：所有阶段都执行后再返回错误。')],
        analysisTitle: '超时与 Drop', analysis: '到 deadline 会中止未结束 future，保留未决记录。Drop 是中止兜底，不能代替正常 shutdown().await。多个服务一起关闭应共享 deadline，并先停两边的新流量/触发，见联合关闭。',
        examples: [{text: '同时启动 Cron 时，使用联合关闭所示顺序。', links: {'联合关闭': 'gateway-shutdown'}}],
      }),
    entry('cron-handle', 3, 'CronHandle：停止新触发并排空运行', 'crates/gateway/src/cron/handle.rs',
      'Host 控制 scheduler 与 worker 的退出，不用自行管理后台 task。',
      '由 CronService::start().await 返回。stop_triggers 让 scheduler 停止产生新工作，stop_runs 停止 worker 领取新工作。\n\n'
      + 'drain_runs 会同时停止并等待 scheduler 和 worker；使用与 Channel 相同的 deadline，避免多个独立 grace 累加延迟退出。', {
        methods: [method('wait_terminated(&mut self).await', '无', 'Result<()>', '报告 scheduler/worker 的后台失败。'),
          method('stop_triggers(&self)', '无', '()', '停止未来调度触发。'),
          method('stop_runs(&self)', '无', '()', '停止领取新工作。'),
          method('drain_runs(&mut self, deadline).await', 'Instant', 'Result<()>', '停止并等待 trigger 与 worker。'),
          method('shutdown(&mut self, grace).await', 'Duration', 'Result<()>', '以 now + grace 为 deadline 排空本域。')],
        analysisTitle: '不等同于取消业务', analysis: '停止调度不是回滚已经执行的工具。如果中止时外部效果不确定，后续恢复将保留 NeedsReview，Host 需要核查后再决定处理。',
      }),
    entry('shutdown', 3, '联合关闭与重启恢复', 'crates/gateway/src/work.rs',
      '先停止新接收/触发，再等待两域当前 Run，最后停止出站。',
      'Host 同时拥有 Channel 与 Cron，应把它们作为一次运行生命周期管理。先阻止新工作，然后排空已运行任务；两个阶段之间保持 outbox 可用，让运行结果正常入队。\n\n'
      + '下面的片段假设已经获得 ch/cr。先 await 所有清理，再组合 Result；不能在第一处错误后用 ? 跳过其他服务清理。完整样例还处理 Cron 启动失败时关闭已启动的 Channel。', {
        method: '流程',
        examples: [sample('同一个截止时间，而不是四次各等 15 秒。',
          'ch.stop_ingress();\ncr.stop_triggers();\nch.stop_runs();\ncr.stop_runs();\nlet deadline = tokio::time::Instant::now() + Duration::from_secs(15);\nlet a = ch.drain_ingress(deadline).await;\nlet b = ch.drain_runs(deadline).await;\nlet c = cr.drain_runs(deadline).await;\nlet d = ch.drain_outbound(deadline).await;\na.and(b).and(c).and(d)')],
        fieldsTitle: '重启后会怎样', fields: [field('Pending', '尚未领取', '下次启动继续处理。'),
          field('Running + Core 已完成', '可确认结果', '从 Core 快照补结果及 outbox，不重新执行。'),
          field('Running + Core 未决或缺失', 'NeedsReview', '保留未知结果，不换 run_id 盲目重跑。'),
          field('Sending 时中断', 'NeedsReview', '需核对平台回执，不盲目补发。'),
          field('结果已存、缺投递记录', '补 outbox', '按已有结果补入投递，不再调用模型/工具。')],
      }),
    entry('feishu', 4, 'FeishuAdapter / FeishuConfig：飞书接入', 'crates/gateway/src/channel/adapters/feishu.rs',
      '默认长连接；Host 配置应用与可信身份，adapter 管理接收和发送。',
      'feature：feishu。导入：openjiuwen_gateway::channel::adapters::feishu。\n\n'
      + 'FeishuConfig::new(app_id, app_secret) 默认 WebSocket；不需要回调 URL 或 HTTP 监听。Host 配对后填 tenant_id、owners，并使用稳定 instance_id 注册到 Channel。\n\n'
      + '显式选 Webhook 才使用 listen、verification_token、encrypt_key；新建 adapter 不启动接收。启动和发送通过 ChannelAdapter 契约交给 ChannelService。', {
        fields: [field('receive_mode', 'FeishuReceiveMode', 'WebSocket（默认）或 Webhook。'),
          field('instance_id', 'String', '默认 feishu；与 Channel 注册 ID 一致。'),
          field('tenant_id', 'String', '配对确认的可信租户。new 默认空，普通接收前由 Host 填入。'),
          field('app_id / app_secret', 'String', '同一个自建应用凭据。不要写入 UI 返回值或日志。'),
          field('owners', 'BTreeMap<String, String>', '平台 open_id → Host owner 的授权表；未知用户拒绝。'),
          field('verification_token', 'String', '仅 Webhook 必填。'),
          field('encrypt_key', 'Option<String>', 'Webhook 可选加密/签名配置。'),
          field('listen', 'SocketAddr', '仅 Webhook 使用，默认 127.0.0.1:8088。'),
          field('api_base', 'String', '默认 https://open.feishu.cn；普通应用无需改写。')],
        methods: [method('FeishuConfig::new(app_id, app_secret)', 'impl Into<String>, impl Into<String>', 'FeishuConfig', '只填应用连接配置；tenant/owners 需授权后补齐。'),
          method('FeishuAdapter::new(config, clock)', 'FeishuConfig, Arc<dyn Clock>', 'Result<Self>', '校验配置、创建 HTTP client，不登录/配对、不开始接收。'),
          method('check_credentials(&self).await', '无', 'std::result::Result<(), SendFailure>', '验证应用凭据，不发送聊天消息。'),
          method('decode_webhook(&self, headers, body)', '&HeaderMap, &[u8]', 'Result<Value>', '高级验证/解码入口，不等于事件已被 InboundSink 接纳。'),
          method('run_pairing(&self, pairing, stop, ready).await', 'Arc<FeishuPairing>, Cancellation, oneshot::Sender<()>', 'Result<()>', '设置阶段专用接收器，详见配对页面。')],
        examples: [sample('paired 为已经验证的 FeishuPairingRecord，owner 由 Host 决定。',
          'let mut config = FeishuConfig::new(app_id, app_secret);\nconfig.instance_id = "feishu-reminder".into();\nconfig.tenant_id = paired.tenant_key.clone();\nconfig.owners.insert(paired.open_id.clone(), owner);\nlet adapter = Arc::new(FeishuAdapter::new(config, clock)?);')],
      }),
    entry('feishu-pair', 4, 'FeishuPairing：首次私聊授权', 'crates/gateway/src/channel/adapters/feishu/pairing.rs',
      '用一次性私聊配对码取得真实身份，不要求用户手填租户和聊天 ID。',
      '导入路径同 FeishuAdapter。设置阶段先生成足够随机的配对码，再创建 FeishuPairing；用 FeishuAdapter::run_pairing 接收用户私聊。\n\n'
      + '接收器验证应用事件与配对码，把身份写入一个全新的记录文件，不执行 Core 或发聊天回复。Host 观察 is_paired()，取消并等待设置接收器退出，再加载记录并启动普通 Channel。不要让两个接收器同时消费同一实例。', {
        methods: [method('FeishuPairing::new(code, path)', 'code: String, path: PathBuf', 'Result<Self>', 'code 长 24..512 字节；path 必须是尚不存在的绝对路径。Host 负责生成难猜的配对码。'),
          method('is_paired(&self)', '无', 'bool', '查看是否已保存配对结果；不是 await 通知。'),
          method('FeishuPairingRecord::load(path, expected_app)', 'impl AsRef<Path>, &str', 'Result<Self>', '核验记录大小、必填身份与 app 匹配。')],
        fieldsTitle: 'FeishuPairingRecord 字段', fields: [field('app_id', 'String', '记录所属应用，与当前配置核对。'),
          field('tenant_key / open_id / chat_id', 'String', '租户、发送用户、私聊会话；Host 据此建立 Binding。'),
          field('event_id / paired_at', 'String / i64', '来源事件与配对时刻，便于追踪。')],
        examples: [sample('设置流程结束后加载；随后构造平台配置与 Host Binding。',
          'let paired = FeishuPairingRecord::load(binding_path, &app_id)?;')],
      }),
    entry('wechat', 4, 'WechatAdapter / WechatConfig：个人微信', 'crates/gateway/src/channel/adapters/wechat.rs',
      'iLink 扫码、长轮询与条件投递；不是企业微信接口。',
      'feature：wechat。导入：openjiuwen_gateway::channel::adapters::wechat。\n\n'
      + 'WechatConfig::new(state_dir) 要求 Host 给出私有绝对目录。WechatAdapter::new 会打开并锁定 adapter 自己的账户/游标/投递状态；它不自动扫码。\n\n'
      + '首次接入要先扫码登录，再完成私聊授权。普通 run 交给 ChannelService。计划结果可能等待新的私聊上下文，不应把等待发送等同于服务断开。', {
        fields: [field('instance_id', 'String', '默认 wechat；稳定且与 Channel 注册一致。'),
          field('state_dir', 'PathBuf', 'Host 指定的私有绝对目录，不与另一实例/账户混用。'),
          field('api_base', 'String', '默认 https://ilinkai.weixin.qq.com。'),
          field('poll_timeout_secs', 'u64', '默认 45 秒，允许 1..120；启动等待默认是此值 + 10 秒。'),
          field('context_max_age_secs', 'u64', '默认 86400 秒，允许 1..604800；本地保守策略，不是平台保证。'),
          field('delivery_ttl_secs', 'u64', '默认 86400 秒，允许 1..604800。'),
          field('messages_per_inbound', 'u32', '默认 10，允许 1..10。')],
        methods: [method('WechatConfig::new(state_dir)', 'impl Into<PathBuf>', 'WechatConfig', '生成默认配置；路径由 Host 控制。'),
          method('WechatAdapter::new(config, clock)', 'WechatConfig, Arc<dyn Clock>', 'Result<Self>', '校验、打开私有状态并建客户端；可能有文件/锁副作用。'),
          method('subscribe_status(&self)', '无', 'watch::Receiver<WechatStatus>', '订阅接收状态，不暴露平台 token。'),
          method('bindings(&self)', '无', 'Result<BTreeMap<String, String>>', '已授权的平台用户 → 业务 owner。'),
          method('account_info(&self)', '无', 'Result<Option<WechatAccountInfo>>', '读取非敏感账户状态；没有账号返回 None。')],
        defsTitle: '接收状态', defs: [{name: 'WechatStatus', path: 'crates/gateway/src/channel/adapters/wechat.rs',
          desc: 'Ready 表示接收状态就绪；不保证所有积压投递都可以立即发送。',
          code: 'LoggedOut / AwaitingAuthorization / Connecting / Ready\nReconnecting / LoginRequired / Stopped'}],
      }),
    entry('wechat-login', 4, '微信登录与配对：先扫码，再私聊授权', 'crates/gateway/src/channel/adapters/wechat/login.rs',
      '登录解决账号连接；配对解决哪个用户获准调用 Host。两步不能混为一谈。',
      '导入路径同 WechatAdapter。登录和配对均是显式设置动作，不在 Channel 启动时偷偷发起。Host 负责展示二维码、授权码和取消入口。\n\n'
      + '1. request_login 返回 WechatLoginQr，用 display 展示二维码内容。\n2. finish_login 等待用户在官方客户端扫码确认，保存账户。\n3. WechatPairing::new(owner) 生成短期授权码，用户私聊发送后由 pair 保存绑定。\n4. 设置接收退出后再启动普通 Channel。\n\n'
      + '同一实例不允许把旧任务悄悄换绑到另一个微信账号；不同账号使用新实例和新目录。', {
        methods: [method('request_login(&self, stop).await', 'stop: &Cancellation', 'Result<WechatLoginQr>', '申请二维码；可取消。'),
          method('finish_login(&self, qr, stop).await', '&WechatLoginQr, &Cancellation', 'Result<WechatAccountInfo>', '等待确认并保存账户；二维码约 300 秒窗口，超时需要重新申请。'),
          method('WechatPairing::new(owner)', 'impl Into<String>', 'Result<WechatPairing>', '生成约 300 秒有效的私聊配对码；owner 由可信 Host 指定。'),
          method('WechatPairing::code(&self)', '无', '&str', '把配对码展示给当前操作者，不当作永久凭据。'),
          method('pair(&self, pairing, stop).await', '&WechatPairing, Cancellation', 'Result<()>', '等待配对私聊并保存绑定，取消或过期返回错误。')],
        fields: [field('WechatLoginQr.display', 'String', '公开的二维码展示内容；内部 code/创建时间不向 Host 开放。'),
          field('WechatAccountInfo.bot_id', 'String', '当前 bot 账户标识，用于可信 Binding。'),
          field('WechatAccountInfo.needs_login', 'bool', '需重新登录时为 true；不包含 token。')],
        examples: [sample('交互伪代码：ui_show_qr/ui_show_pairing_code 由产品 UI 实现。不要在正常 Host 启动函数中自动执行。',
          'let qr = adapter.request_login(&stop).await?;\nui_show_qr(&qr.display);\nlet account = adapter.finish_login(&qr, &stop).await?;\nlet pairing = WechatPairing::new(owner)?;\nui_show_pairing_code(pairing.code());\nadapter.pair(&pairing, stop.clone()).await?;')],
      }),
    entry('job', 5, 'JobSpec / Job：任务内容与保存结果', 'crates/gateway/src/model.rs',
      'JobSpec 是用户想做的事；Job 是带身份、版本与下次时间的已保存计划。',
      '导入：openjiuwen_gateway::model::{JobSpec, Job}。\n\n'
      + 'JobSpec 只有 schedule 和 prompt。JobService 保存后返回 Job，增加 id/revision/binding/next_fire 等系统信息。\n\n'
      + 'finished=true 表示一次性计划已经耗尽，不会再触发；这时运行可能仍 Pending、失败或等待发送。查看执行结果要看 WorkItem，再查看 Delivery。', {
        fields: [field('JobSpec.schedule', 'Schedule', '一次性、间隔或日历规则。'),
          field('JobSpec.prompt', 'String', '实际执行任务的指令；去空白后非空，总长度不超过 32768 字节。'),
          field('Job.id / revision', 'String / u64', '任务标识和乐观并发版本；编辑时提交当前 revision。'),
          field('Job.enabled / finished', 'bool / bool', '是否允许未来触发 / 是否已耗尽。'),
          field('Job.spec', 'JobSpec', '实际保存的规则和任务指令；相对延迟已解析为绝对时间。'),
          field('Job.binding', 'Binding', '可信身份和回发目标。'),
          field('Job.next_fire', 'i64', 'UTC Unix 秒；判断是否会再触发需同时看 enabled/finished。')],
        methods: [method('JobSpec::validate(&self, now)', 'now: i64', 'Result<i64>', '验证 prompt 和时间规则，返回下次触发时刻；不写入状态。')],
      }),
    entry('work', 5, 'WorkItem / WorkStatus：一次执行的记录', 'crates/gateway/src/model.rs',
      '描述一条已接受消息或一次计划触发，不等于计划本身。',
      '导入：openjiuwen_gateway::model::{WorkItem, WorkSource, WorkStatus}。\n\n'
      + 'WorkSource::Inbox 来自平台消息；WorkSource::Cron 来自某个 job/revision/planned_at。每次 Cron 使用独立 session/run。\n\n'
      + '这是当前持久化读模型。可信 Host 可用于诊断，但业务 UI 应裁剪并做 owner/目标过滤；不要把内部 ID/key 格式变成自己的接口契约。', {
        fields: [field('sequence / id', 'u64 / String', '持久化接纳顺序 / 本次工作 ID；sequence 不是秒时间戳。'),
          field('identity', 'RunIdentity', 'Core session/run/agent 身份。'),
          field('binding', 'Binding', '本次工作的可信身份与目标快照。'),
          field('source', 'WorkSource', 'Inbox {event_key} 或 Cron {job_id, revision, planned_at}。'),
          field('prompt / created_at', 'String / i64', '本次执行指令 / 接纳时间 UTC 秒。'),
          field('status', 'WorkStatus', '见下方状态说明。'),
          field('result / error', 'Option<String>', '执行结果 / 诊断原因；不能把错误文本当稳定业务枚举。')],
        methodsTitle: '状态如何理解', methods: [method('Pending', '已接受', '等待领取', '已可靠落盘，尚未开始执行。'),
          method('Running', '已领取', '执行中', '可能涉及模型和外部工具。'),
          method('Completed', '执行完成', '可生成投递', '不代表平台已接受消息。'),
          method('Failed', '执行失败', '记录错误', '不能据此认定所有外部效果均未发生。'),
          method('NeedsReview', '结果不确定', '需要核查', '不会自动换 run_id 重跑。'),
          method('Skipped', '未执行', '跳过触发', '例如 overlap 或 misfire。')],
      }),
    entry('delivery', 5, 'Delivery / DeliveryStatus：一次投递的记录', 'crates/gateway/src/model.rs',
      '发送结果与 Agent 执行分开；投递重试不会重新运行任务。',
      '导入：openjiuwen_gateway::model::{Delivery, DeliveryStatus}。\n\n'
      + 'Agent 完成后，Channel outbox 保存文本与目标，并在可发送时调用 adapter。Delivered 只表示平台接受，不代表对方已读。\n\n'
      + 'Deferred 当前保存在 Pending/next_retry/error 中，不是单独持久化枚举。Host 不应通过匹配错误字符串发明自己的稳定状态契约。', {
        fields: [field('id / key', 'String', '投递 ID / 幂等键；普通 Host 不应依赖自动结果投递键的拼接格式。'),
          field('binding / text', 'Binding / String', '固定回发目标及发送内容。'),
          field('status', 'DeliveryStatus', 'Pending、Sending、Delivered、Failed、NeedsReview。'),
          field('attempts', 'u32', '网络发送尝试次数；Deferred 不消耗普通重试预算。'),
          field('next_retry', 'i64', '下次可尝试时间，UTC Unix 秒。'),
          field('receipt / error', 'Option<String>', '平台回执 / 诊断原因。')],
        analysisTitle: '状态边界', analysis: '平台明确暂时失败可退避重试；永久错误为 Failed；发送结果不确定且无法安全重试时为 NeedsReview。不要看到执行 Completed 就向用户说“消息已送达”。',
      }),
    entry('state', 5, 'State：当前文件存储快照', 'crates/gateway/src/model.rs',
      '用于可信诊断的全量状态，不是已按用户授权过滤的管理 API。',
      'FileGatewayStore::snapshot 返回 State 的副本。修改该副本不会写回 store；read/update 事务函数是 crate 私有。\n\n'
      + 'State 暴露当前存储布局，包含不同 owner 的数据。对外返回前需要过滤、裁剪与脱敏。普通 Host 不应解析 sessions/creation_keys/event_key 或结果投递键来复制内部状态机。', {
        fields: [field('schema_version / revision', 'u32 / u64', '文件 schema / 提交版本。'),
          field('jobs', 'BTreeMap<String, Job>', '任务 ID 到计划。'),
          field('work', 'BTreeMap<String, WorkItem>', '工作 ID 到 Inbox/Occurrence。'),
          field('deliveries', 'BTreeMap<String, Delivery>', '投递 ID 到出站记录。'),
          field('sessions', 'BTreeMap<String, String>', '外部聊天作用域到 Core session 的内部映射。'),
          field('creation_keys', 'BTreeMap<String, (String, JobSpec, Binding)>', '幂等创建关联，删除任务后仍可能保留。')],
      }),
    entry('errors', 5, 'Error / Result：调用失败后怎么处理', 'crates/gateway/src/lib.rs',
      '先区分输入、并发版本、授权、存储和服务错误，再决定是否重试。',
      '导入：openjiuwen_gateway::{Error, Result}。Result<T> 是 std::result::Result<T, Error>。大部分 Rust API 使用它；adapter.send 与飞书凭据检查使用 SendFailure。\n\n'
      + '不要把所有错误都当“稍后重试”。例如 revision 冲突应先刷新任务，权限失败需检查授权；外部发送结果未知则需要核对回执。', {
        fieldsTitle: '错误种类与调用方动作',
        fields: [field('Invalid(String)', '输入非法', '检查时间规则、字段长度和配置；不要原样自动重试。'),
          field('Conflict(String)', '并发/占用/幂等冲突', '可能是 revision 变化、状态锁占用或复用 key 改参数；按原因刷新或协调持有者。'),
          field('Denied(String)', '授权不允许', '检查可信 Binding、Policy 和平台能力，不应绕过检查。'),
          field('NotFound(String)', '记录不存在', '刷新列表或确认 ID 是否属于当前上下文。'),
          field('Io(std::io::Error)', '文件/系统 I/O', '检查目录权限、磁盘和进程；不要覆盖原状态文件。'),
          field('Json(serde_json::Error)', '序列化/解析', '检查输入或状态格式；保留失败现场。'),
          field('Core(RuntimeError)', '执行层错误', '按 Core 运行状态/快照处理，不只按字符串猜测。'),
          field('Service(String)', '后台/启动/停止失败', 'Host 监督并处理，排空其他任务后再退出。')],
      }),
    entry('adapter', 6, 'ChannelAdapter：新增平台时实现的契约', 'crates/gateway/src/channel/adapter.rs',
      '只在扩展平台时实现；使用现成飞书/微信不需要重写接收与发送。',
      '导入：openjiuwen_gateway::channel::ChannelAdapter。trait 要求 Send + Sync，异步方法使用 async_trait。\n\n'
      + 'run 负责平台协议鉴权、身份映射、事件接收；把 VerifiedMessage 交给 InboundSink，提交成功后才 ACK。deliver 负责平台发送结果映射，不能在不确定时谎报 Sent。\n\n'
      + '连接/重连和平台 token 属于 adapter；何时启动/停止和业务授权属于 Host。', {
        methods: [method('capabilities(&self)', '无', 'ChannelCapabilities', '必须实现，声明计划文本和幂等发送能力。'),
          method('startup_timeout(&self)', '无', 'Duration', '默认 15 秒，Channel 用来等 ready；平台可覆盖。'),
          method('scheduled_delivery(&self)', '无', 'ScheduledDelivery', '默认由 proactive_text 映射为 Unsupported/Unconditional；条件平台应覆盖。'),
          method('run(&self, sink, stop, ready).await', 'InboundSink, Cancellation, oneshot::Sender<()>', 'Result<()>', '必须实现；可用时发 ready，取消时退出，非取消意外退出会使服务报错。'),
          method('send(&self, delivery).await', '&Delivery', 'std::result::Result<String, SendFailure>', '必须实现的兼容发送入口，成功返回真实平台回执。'),
          method('deliver(&self, delivery).await', '&Delivery', 'DeliveryOutcome', '默认包装 send；条件投递可覆盖并返回 Deferred。outbox 使用此方法。')],
        analysisTitle: '协议确认顺序', analysis: '先平台鉴权与身份映射 → sink.accept 成功落盘 → 协议 ACK。ACK 不能等模型执行，也不能先于可靠接纳。',
      }),
    entry('inbound', 6, 'InboundSink::accept：可靠接纳一条消息', 'crates/gateway/src/channel/inbound.rs',
      '校验、去重并保存工作，返回新接纳或重复事件的工作 ID。',
      '导入：openjiuwen_gateway::channel::{InboundSink, Accepted}；VerifiedMessage 位于 model。\n\n'
      + 'accept 是同步提交，不调用模型。adapter 必须先证明来源并完成身份映射；VerifiedMessage 只是类型名称，不会替 adapter 自动完成平台鉴权。\n\n'
      + '同实例/tenant/event_id 的重复消息返回 Duplicate；同事件 ID 改文本或 Binding 则为 Conflict。', {
        noIo: false,
        request: [input('message.event_id', 'String', '平台事件 ID，去空白后非空，不超过 512 字节。'),
          input('message.binding', 'Binding', '已验证身份；instance_id 必须和 sink 所属实例一致。'),
          input('message.text', 'String', '原始消息文本，去空白后非空，不超过 32768 字节。')],
        response: [field('Accepted::New(id)', 'String', '首次成功接纳的工作 ID。'),
          field('Accepted::Duplicate(id)', 'String', '原工作 ID；不重复创建运行。'),
          field('Err', 'Error', 'Invalid/Denied/Conflict 或存储错误；不能把暂时提交失败当已接纳确认。')],
        examples: [sample('适配器内部片段；平台确认动作由具体 adapter 实现。',
          'let accepted = sink.accept(VerifiedMessage {\n    event_id, binding: verified_binding, text: original_text,\n})?;\n// accept 成功后才给平台 ACK；不等待模型。')],
      }),
    entry('capabilities', 6, 'ChannelCapabilities / ScheduledDelivery', 'crates/gateway/src/channel/adapter.rs',
      '区分“支持计划文本”和“此刻可以无条件主动发送”。',
      'ChannelCapabilities 是兼容的两个布尔能力；ScheduledDelivery 补充计划投递的条件。两者当前都存在，Host 不应仅看 proactive_text=true 就承诺随时送达。\n\n'
      + '例如微信支持计划文本，但需要可用私聊上下文，所以 scheduled_delivery 返回 RequiresConversationContext；其 idempotent_send 为 false。', {
        fields: [field('proactive_text', 'bool', '是否允许计划文本目标；当前 ChannelRegistry 的准入检查使用它。'),
          field('idempotent_send', 'bool', '平台发送能否安全幂等；决定不确定发送是否可以重试。'),
          field('ScheduledDelivery::Unsupported', '不支持', '不可作为计划文本投递目标。'),
          field('ScheduledDelivery::Unconditional', '无会话上下文条件', '仍可能遇到网络、权限或目标失效，不是送达保证。'),
          field('ScheduledDelivery::RequiresConversationContext', '条件发送', '等待最近会话上下文等条件，结果可能 Deferred。')],
      }),
    entry('send-result', 6, 'DeliveryOutcome / SendFailure：如实报告发送', 'crates/gateway/src/channel/adapter.rs',
      '区分成功、等待条件、明确失败与结果未知，避免重复发送。',
      'adapter.deliver 返回 DeliveryOutcome。Sent 表示平台接受并返回回执；Deferred 表示等待外部条件；Failed 携带可重试与不确定标记。\n\n'
      + 'outbox 保存状态并独立重试，最多 8 次普通网络尝试。Deferred 会恢复为 Pending 并设置 next_retry，不消耗网络重试预算。', {
        fields: [field('DeliveryOutcome::Sent(receipt)', 'String', '平台真实回执。不要在仅发起请求时提前报告成功。'),
          field('DeliveryOutcome::Deferred', '{ reason: String, retry_after_secs: u64 }', '等待外部条件，不重新执行 Agent。'),
          field('DeliveryOutcome::Failed', 'SendFailure', '明确失败或结果不确定。'),
          field('SendFailure.message', 'String', '诊断原因，不应作为跨层稳定枚举。'),
          field('SendFailure.retryable', 'bool', '平台语义允许再尝试；不代表可重复执行业务。'),
          field('SendFailure.uncertain', 'bool', '这次可能已经产生平台效果，需结合幂等能力处理。'),
          field('SendFailure.retry_after_secs', 'Option<u64>', '平台建议等待秒数；无值时 outbox 使用退避策略。')],
      }),
    entry('outbox', 6, 'ChannelOutbox：提交出站文本', 'crates/gateway/src/channel/outbox.rs',
      '普通 Host 交给 Channel/Cron 使用；业务扩展可显式入队。',
      '由 channel.outbox() 获得。enqueue 只持久化，不保证已发送；send_one 才会在目标实例存在且 Policy 允许时发送。\n\n'
      + '同 key 同 binding/text 幂等返回原投递 ID；同 key 改内容/目标为 Conflict。发送重试只操作投递记录，不重新调用业务 Agent。', {
        methods: [method('enqueue(&self, key, binding, text, now)', 'String, Binding, String, i64', 'Result<String>', '返回投递 ID；校验 Binding 和非空 key/text。业务授权在发送时再次检查。'),
          method('send_one(&self, now).await', 'now: i64', 'Result<bool>', '高级确定性驱动：处理一个到期 Pending；无可发送项返回 false。不要与服务 outbox 循环并行驱动。')],
        analysisTitle: '使用边界', analysis: '不要直接调用 adapter.send 绕过持久化、授权和重试语义。普通任务结果由 Gateway 自动入队，Host 不需自己拼 result: 前缀。',
      }),
    entry('registry', 6, 'ChannelRegistry：已注册实例与能力', 'crates/gateway/src/channel/registry.rs',
      '由 ChannelService 提供给 JobService；不需要 Host 另建一份注册表。',
      '通过 channel.capabilities() 取得。ChannelRegistry 可以 Clone，clone 共享内部实例注册表。\n\n'
      + 'Default 创建空表；注册入口在 ChannelService::register，不是 registry 的公开方法。', {
        methods: [method('get(&self, id)', 'id: &str', 'Result<Arc<dyn ChannelAdapter>>', '取得实例 adapter；不存在为 NotFound。用于可信扩展/诊断，不建议普通 UI 越层调用。'),
          method('check_scheduled_target(&self, target)', 'target: &Target', 'Result<()>', '当前检查注册实例是否 proactive_text=true；不能据此保证条件投递立即可用。')],
      }),
    entry('clock', 6, 'Clock / SystemClock / new_id', 'crates/gateway/src/model.rs',
      '时间与标识辅助：生产用系统时钟，确定性测试可注入自己的时钟。',
      '导入：openjiuwen_gateway::model::{Clock, SystemClock, new_id}。Clock 要求 Send + Sync。\n\n'
      + 'Clock::now 返回 UTC Unix 秒，不是毫秒。SystemClock 读取系统 UTC 时间。new_id 返回 UUID 字符串，普通 Host 通常无需自己生成 Gateway 工作 ID。', {
        methods: [method('Clock::now(&self)', '无', 'i64', '由注入时钟返回当前 UTC 秒。'),
          method('new_id()', '无', 'String', '生成 UUID v4 字符串。')],
      }),
    entry('prompt', 6, '提示词辅助：平台规则与轮次信息', 'crates/gateway/src/channel/context.rs',
      '格式化 Host 提供的文本，不读取平台状态，也不改变授权或路由。',
      '导入：openjiuwen_gateway::channel::{build_channel_system_prompt, build_channel_turn_context_preamble}。\n\n'
      + 'system_prompt 用来拼接稳定的平台规则，避免把每轮时间/用户标识混入稳定前缀。turn_context_preamble 用来格式化 Host 已验证的每轮元数据；函数不会自动读取时间，也不会自动注入 Runtime。\n\n'
      + '授权和回发目标仍在 Binding/Policy 中执行。提示词里写“只发给当前用户”不能替代代码检查。', {
        methods: [method('build_channel_system_prompt(base_prompt, platform_rules)', '&str, &str', 'String', '两段均非空时用空行拼接；规则为空返回 base。'),
          method('build_channel_turn_context_preamble(fields)', '&[(&str, &str)]', 'String', 'JSON 转义字段，加 turn-context 前缀；空列表返回空串，重复 key 后值覆盖。')],
        examples: [sample('纯格式辅助，可在 Host 的工厂/输入构建中选择使用。保留用于去重的原始用户文本。',
          'let system = build_channel_system_prompt("你是消息助手。", "通过飞书简洁回复。");\nlet preamble = build_channel_turn_context_preamble(&[\n    ("timezone", "Asia/Shanghai"),\n    ("channel", "feishu"),\n]);\nlet query = format!("{preamble}{original_text}");')],
      }),
  ];
})();
