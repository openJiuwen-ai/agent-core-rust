# Jiuwen Core Channel / Cron 代码分层说明

本说明对应 `feat/channel-cron` 分支的当前实现。新增能力位于独立 crate `openjiuwen-gateway`（`crates/gateway/`），通过现有 Core `ReactRuntime` 执行 Agent。Channel 与 Cron 分别拥有入口处理和执行循环，Host 负责装配、启动、监控与关闭。

## 实现目录

下列目录仅列出 Channel / Cron 实现及必要共享代码。

```text
crates/gateway/
├── Cargo.toml                  # crate 依赖与 feishu / openai / sqlite 功能开关
└── src/
    ├── lib.rs                  # 对外模块入口、公共错误类型与兼容导出
    ├── channel/
    │   ├── mod.rs              # Channel 对外接口导出
    │   ├── adapter.rs          # 平台适配契约：接收、发送与能力声明
    │   ├── registry.rs         # 平台实例注册、查找与能力检查
    │   ├── inbound.rs          # 入站校验、去重、会话映射与消息落盘
    │   ├── worker.rs           # 聊天消息执行：领取工作并调用 Core
    │   ├── outbox.rs           # 出站记录、发送重试与平台回执
    │   ├── service.rs          # Channel 装配、恢复与后台任务启动
    │   ├── handle.rs           # Host 对 Channel 的监控与分阶段关闭
    │   └── adapters/
    │       ├── mod.rs          # 平台实现导出与 feature 控制
    │       ├── feishu.rs       # 双模式选择、共用解析 / 授权、Webhook 与发送
    │       ├── wechat.rs       # 微信 Adapter、配置、状态与生命周期契约
    │       ├── wechat/
    │       │   ├── client.rs   # iLink HTTP、鉴权与响应错误分类
    │       │   ├── login.rs    # 二维码登录、凭据保存与账号隔离
    │       │   ├── pairing.rs  # 显式私聊授权，绑定 Host owner
    │       │   ├── receiver.rs # 长轮询、解析、去重接入、落盘后推进游标
    │       │   ├── sender.rs   # 上下文检查、限额、分段进度与不确定结果
    │       │   └── state.rs    # 独立账号状态、文件锁与原子替换
    │       └── feishu/
    │           ├── websocket.rs # endpoint 发现、WS 心跳 / 重连 / 分片 / ACK
    │           └── pairing.rs   # 私聊随机码配对与独立授权记录
    ├── cron/
    │   ├── mod.rs              # Cron 对外接口导出
    │   ├── jobs.rs             # 定时任务增删改查、启停与创建幂等
    │   ├── tools.rs            # Agent 创建定时任务的工具适配
    │   ├── scheduler.rs        # 到期检查、生成执行记录、推进下次时间
    │   ├── worker.rs           # 定时任务执行：领取工作并调用 Core
    │   ├── service.rs          # Cron 配置、装配、恢复与后台任务启动
    │   └── handle.rs           # Host 对 Cron 的监控与分阶段关闭
    ├── model.rs                # 共享数据模型与定时表达式语义
    ├── store.rs                # 用户目录 JSON 状态存储与原子更新
    ├── core_run.rs             # Core 依赖、权限策略与 Runtime 构造辅助
    ├── work.rs                 # 共享执行状态记账、恢复与结果补投递
    └── lifecycle.rs            # 后台任务监控、取消与限时等待辅助
```

## Channel：统一收发，隔离平台差异

| 文件 | 主要类型 / 接口 | 职责与边界 |
|---|---|---|
| `channel/mod.rs` | 公共类型重导出 | 为 Host 提供 `channel::ChannelService`、`channel::ChannelAdapter` 等稳定入口；内部实现文件保持私有。 |
| `channel/adapter.rs` | `ChannelAdapter`、`ChannelCapabilities`、`SendFailure` | 定义平台的 `run`、`send`、能力声明和发送错误分类。平台消息转换为统一消息后交给入站接口。 |
| `channel/registry.rs` | `ChannelRegistry` | 按稳定 `instance_id` 管理适配器，拒绝重复注册，校验目标是否支持主动发送；将内部实例表封装在本文件。 |
| `channel/inbound.rs` | `InboundSink::accept`、`Accepted` | 检查可信绑定、权限与消息内容；按平台事件去重；映射聊天会话；持久化 Pending 工作后允许平台 ACK。 |
| `channel/worker.rs` | `ChannelService::run_one` | 领取聊天工作，等待容量，构造并启动 Core Runtime，保存结果并进入 Outbox。 |
| `channel/outbox.rs` | `ChannelOutbox::enqueue / send_one` | 同时承接聊天回复与定时结果；持久化投递、按实例选择 Adapter、处理退避和回执。发送重试只重试投递。 |
| `channel/service.rs` | `ChannelService::new / register / start / reconcile` | 接受 Host 装配，注册平台与聊天工具，启动接收、聊天执行和出站循环，执行启动恢复。 |
| `channel/handle.rs` | `ChannelHandle` | 向 Host 报告后台终止，提供停止接收、停止领取、等待执行和关闭出站的控制接口。 |
| `channel/adapters/mod.rs` | 平台模块导出 | 按 feature 启用具体平台；飞书使用 `feishu` feature。 |
| `channel/adapters/feishu.rs` | `FeishuAdapter`、`FeishuConfig`、`FeishuReceiveMode` | 默认 WebSocket、显式 Webhook；共用事件解析与授权，Webhook 鉴权 / 解密，token 缓存与文本发送。 |
| `channel/adapters/feishu/websocket.rs` | 内部传输实现 | 凭据发现 endpoint、WSS、心跳、重连、分片重组；收到 pong 后 ready，完整事件持久化后 ACK。生命周期由 Adapter 的 run future 持有。 |
| `channel/adapters/feishu/pairing.rs` | `FeishuPairing`、`FeishuPairingRecord` | 私聊随机码配对，独立保存租户 / 用户 / 会话授权；拒绝覆盖已有记录，不执行 Core 或发消息。 |

微信 iLink 已作为独立可选 Adapter 加入，配置及接口见 [WECHAT.md](WECHAT.md)。未来 QQ、企业微信等平台在 `channel/adapters/` 下增加实现，由 Host 注册实例。通用收发、聊天执行、持久化投递与 Cron 不绑定飞书协议。

## Cron：任务管理、调度与执行分开

| 文件 | 主要类型 / 接口 | 职责与边界 |
|---|---|---|
| `cron/mod.rs` | 公共类型重导出 | 导出 `JobService`、`CronService`、`CronConfig`、`CronHandle`、`ScheduleCreateTool`。 |
| `cron/jobs.rs` | `JobService` | 创建、查询、修改、启停与删除计划；校验 owner、版本、创建幂等键和目标能力；为当前聊天 Run 提供可信绑定。 |
| `cron/tools.rs` | `ScheduleCreateTool`、`schedule_tools` | 实现创建、列表、读取、修改、启停、删除六个 ContextualTool；从当前活动 Run 获取可信聊天作用域，修改要求版本号。创建阶段不执行未来业务；删除不取消既有工作。 |
| `cron/scheduler.rs` | `CronService::tick` | 检查到期计划；在同一存储事务里创建本次执行记录并推进 `next_fire`；处理错过时间、重复与同任务重叠。 |
| `cron/worker.rs` | `CronService::run_one` | 领取到期工作，使用独立 session/run 调用现有 Core，保存结果并加入 Channel Outbox。 |
| `cron/service.rs` | `CronConfig`、`CronService::new / start / reconcile` | 接受 Host 提供的依赖和调度配置，启动恢复、调度循环与执行循环。 |
| `cron/handle.rs` | `CronHandle` | 向 Host 报告后台终止，停止触发和新工作领取，等待当前执行退出。 |

`scheduler.rs` 只产生待执行记录，`worker.rs` 执行 Agent；两者分别运行。Cron 对 Channel 的业务依赖限于目标能力查询和结果投递，执行状态辅助函数已从原 `channel.rs` 提取到 `work.rs`。

## 必要共享文件

| 文件 | 职责 |
|---|---|
| `lib.rs` | 模块入口与统一 `Error / Result`；兼容旧的 `feishu`、`tools` 导入路径。 |
| `model.rs` | 定义 `Binding / Target`、`Schedule / Job`、`WorkItem`、`Delivery`、`State` 和时钟。定时表达式与时区校验当前也位于此文件。 |
| `store.rs` | `FileGatewayStore` 保存任务、待执行消息、投递和会话关联；提供独占文件锁、服务租约与原子更新。默认文件为用户目录 `.jiuwen-core/cron_jobs.json`。Core 完整运行快照由已有 `SessionStore` 保存。 |
| `core_run.rs` | `CoreDeps`、`GatewayPolicy` 与工具注册信息；构造现有 `ReactRuntime`；内部 `execute_work` 统一容量等待与单次执行，转换执行结果。该函数在调用方 worker 内运行，不持有后台循环。 |
| `work.rs` | 内部函数 `claim_work / finish_work / reconcile_work`：领取工作、保存终态、检查 Core 快照及补入 Outbox。自身不启动 Runtime 或后台循环。 |
| `lifecycle.rs` | 后台任务错误观察、取消、截止时间等待和超时中止；生命周期决策由 Host 持有的 Channel / Cron Handle 承接。 |

## 两条调用链与生命周期

```text
聊天消息
  channel/adapters/feishu.rs
    → channel/inbound.rs：校验、去重、持久化 Pending
    → channel/worker.rs → core_run.rs → 现有 Core ReactRuntime
    → work.rs：保存结果 → channel/outbox.rs
    → channel/adapters/feishu.rs：发送回复

创建计划
  聊天 Agent → cron/tools.rs → cron/jobs.rs → store.rs

到期执行
  cron/scheduler.rs → store.rs：执行记录 + next_fire 原子提交
    → cron/worker.rs → core_run.rs → 现有 Core ReactRuntime
    → work.rs：保存结果 → channel/outbox.rs
    → channel/adapters/feishu.rs：发送定时结果

Host 生命周期
  创建依赖 → 装配两个 Service → start → 持有两个 Handle
    → 监控后台状态 → 停接收 / 停触发 → 等待执行 → 关闭出站
```

此次拆分落实的是代码组织与模块边界，既有 `channel::*`、`cron::*` 公共接口继续可用。平台实现推荐从 `channel::adapters::feishu` 导入，创建任务工具推荐从 `cron::ScheduleCreateTool` 导入；旧路径由 `lib.rs` 重导出兼容。共享文件提供数据和协作函数，Agent 执行仍由两条独立 worker 链路调用现有 Core。

`src/cron/schedule.rs` 提供 at/every/cron 规则、旧 Schedule 的兼容转换及模型工具共享 schema；`model.rs` 的日历计算支持五/六字段，Job 增加持久化 finished 状态。
