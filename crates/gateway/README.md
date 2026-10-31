# Jiuwen Core Gateway

`openjiuwen-gateway` 是 Host 托管的可选适配 crate。Gateway 是嵌入 Host 的库，不单独提供网关进程或 DeliveryService；原 Core 的 API、默认 feature 和旧调用链保持不变。

本地验证方法见 [VALIDATION.md](VALIDATION.md)，场景验收标准见 [VALIDATION_SCENARIOS.md](VALIDATION_SCENARIOS.md)。

实现目录与职责划分见 [Channel / Cron 代码分层说明](CHANNEL_CRON_STRUCTURE.md)，可用于架构 review。

Host 接入与完整接口说明见独立的 [Gateway API 文档](docs/api/index.html)：按用途浏览接口、参数和返回值，并查看最小 Host 样例。该文档与仓库 `docs/api/index.html` 的 Core API 条目分开维护。

个人微信新增可选 `wechat` feature：扫码登录、私聊授权、iLink 长轮询、条件投递和分段恢复。配置步骤、接口及后续 JiuwenVA 接入边界见 [WECHAT.md](WECHAT.md)。现有飞书默认配置不变。

从旧名称升级的依赖、类型和配置迁移见 [MIGRATION.md](MIGRATION.md)。

## 已实现的两条链路

```text
飞书 WebSocket（默认）或 Webhook（显式配置）
  → FeishuAdapter 传输鉴权 / 共用事件解析 / 身份映射
  → InboundSink.accept：去重、绑定、session/run 和 Pending 工作落盘
  → 协议 ACK（提交后确认，不等待模型）
  → Channel worker → Core ReactRuntime::new / start
      → schedule_create → JobService.create → Job 落盘
  → Channel outbox → Adapter.send → 保存平台回执

Cron tick
  → 同一文件事务：Occurrence + 独立 session/run + next_fire
  → Cron worker → Core ReactRuntime::new / start → 业务工具
  → 保存结果 → Channel outbox → Adapter.send
  → 可重试发送错误只修改 Delivery，不重新执行 Agent
```

每个 Runtime 绑定一次 Run。聊天 session 按 `owner + instance + tenant + conversation + thread` 隔离；事件按持久化接纳顺序处理。Cron 每次新 session，禁止 `schedule_*` 管理工具，不继承创建对话。Host 的 `GatewayPolicy` 在创建、执行和发送时检查权限；模型不能指定 owner / 回发目标。

`cron::schedule_tools(jobs)` 返回创建、查询、读取、修改、启停与删除六个工具，供 Host 注册到 Chat。操作范围来自当前活动 Run 的可信 binding；修改 / 启停 / 删除必须传查询所得的 expected_revision。仅影响未来触发，已产生工作与历史保留。旧 `ScheduleCreateTool` 入口仍兼容。

初版每个 Channel / Cron 各有一个执行 worker，分别串行；可注入同一个 `CoreDeps.capacity` 限制设备总并发。独占文件锁限制一个 Host；同一 Store 内也禁止同时启动两个同类服务。此版本不是多 Host 分布式调度系统。

## 编译与本地验证

在**仓库根目录**运行（Windows PowerShell / Linux shell 命令相同）：

```sh
cargo test -p openjiuwen-gateway --all-features --locked
cargo test -p openjiuwen-gateway --no-default-features --locked
cargo clippy -p openjiuwen-gateway --all-targets --all-features --locked --no-deps -- -D warnings
cargo fmt -p openjiuwen-gateway -- --check
```

首次运行需要下载依赖，已缓存后可加 `--offline`。不需要设置本项目特有的 Cargo home 或修改全局代理。原 Core 有既存编译警告；新 crate 的 Clippy 按 `-D warnings` 检查。

feature：

| feature | 内容 |
|---|---|
| 无默认 feature | Channel trait、文件状态、Cron、Core 适配；没有飞书 HTTP/WebSocket/AES 依赖 |
| `feishu`（默认） | 飞书 WebSocket / Webhook、配对与发送 API |
| `wechat`（可选） | 个人微信 iLink 扫码、长轮询、授权与条件投递；不自动启用飞书或模型 provider |
| `openai` | Host 示例使用 Core 已有 OpenAI 模型客户端 |
| `sqlite` | Host 示例使用 Core 已有 SqliteSessionStore；Cron 仍使用 JSON |

验证使用真实 Core Runtime 和真实文件/SQLite Store、确定性模型、计数工具、本机 HTTP 平台替身。覆盖两个 Run、目标固定、发送重试、恢复间隙、错误隔离、生命周期、签名/加密、ACK 前落盘等。本机协议替身测试与真实飞书验收分别记录；未验证物理断电或目标设备 footprint。双模式配置与真实验证步骤见 [LIVE_VALIDATION.md](LIVE_VALIDATION.md)。

## Host 接口与装配

可编译示例：[飞书 Host](examples/feishu_host.rs)、[微信 Host](examples/wechat_host.rs)。两个入口的示例策略、Core 依赖和停机逻辑共用 [support/host.rs](examples/support/host.rs)，平台配置与服务装配在各自入口中。业务工具 `daily_task` 故意只返回示例日报；接入真实业务时替换它，并实现参数检查、业务授权与外部幂等契约。

| 范围 | 接口 | 语义 |
|---|---|---|
| 依赖 | `FileGatewayStore::open_exclusive(path)` | 打开用户状态并持有独占锁；损坏/未知 schema 报错并保留文件 |
| Channel | `ChannelService::new(store, core, clock)` | 构造，不监听网络 |
| Channel | `register(instance_id, adapter)` | 启动前注册平台实例；ID 重复拒绝；ID 不得复用于另一个机器人 |
| Channel | `register_run_tool(RegisteredTool)` | 为聊天 Run 装配工具；是否授予仍由 Policy 决定 |
| Channel | `capabilities()` / `outbox()` | 给 JobService 校验主动发送能力；给 Cron 持久化投递句柄 |
| Channel | `InboundSink::accept(VerifiedMessage)` | 可信适配器调用；提交后返回 New / Duplicate；相同事件 ID 不同内容冲突 |
| Cron | `JobService::create(spec, binding, key)` | 幂等提交计划；同 key 参数变化拒绝 |
| Cron | `list(owner)` / `get(id, owner)` | Host 提供可信 owner，不能从模型参数直接透传 |
| Cron | `update(id, owner, revision, spec)` | 乐观版本校验；保留不可变身份/目标 |
| Cron | `set_enabled(id, owner, revision, bool)` / `remove(...)` | 暂停、恢复、删除未来计划；已领取工作不自动撤销 |
| Cron | `CronService::new(...)` / `tick(now)` | 构造或确定性触发；start 内部循环调用 tick |
| 生命周期 | `reconcile()` | **同步**恢复分类；start 自动调用。必须在新流量进入前运行 |
| 生命周期 | `start().await` | 消费服务对象，创建后台任务并返回 Handle；Channel 等待监听 / 长连接 ready，失败回滚 |
| 生命周期 | `wait_terminated().await` | 向 Host 报告后台错误/崩溃；Host 决定退出或重启 |
| 生命周期 | `stop_ingress()` / `stop_triggers()` / `stop_runs()` | 同步发出停止接纳/领取信号，不撤销已发生的工具副作用 |
| 生命周期 | `drain_ingress(deadline)` / `drain_runs(deadline)` / `drain_outbound(deadline)` | 等待已运行任务退出；到截止时间中止 future，保留未决记录 |
| 生命周期 | `shutdown(grace)` | 便捷关闭；所有步骤都执行，之后返回错误。Handle Drop 是中止兜底，正常路径显式 await |

`run_one()`、`tick()`、`send_one()` 是确定性驱动/测试入口；启动服务后不要另起同域手动执行循环。`reconcile()` 是恢复分类，不是自动重跑所有未完成任务。

Host 关闭顺序：停 Channel ingress 与 Cron triggers → 停两边的新 Run 领取 → 等待 ingress 和两边当前 Run → 停止出站并等待当前发送 → 释放 Store。未发、延迟重试记录留待下次启动；`drain` 不保证在 grace 内把不可用平台的全部积压发完。应使用同一个截止时间，清理不能因首个错误而提前返回。详见可编译示例。

## 用户目录 JSON 持久化

默认：Linux `~/.jiuwen-core/cron_jobs.json`；Windows `%USERPROFILE%\.jiuwen-core\cron_jobs.json`。Host 可显式传路径。采用与 Swarm 相同的用户目录文件后端模式，**不共用其实际文件或 schema**。

```json
{
  "schema_version": 1,
  "revision": 1,
  "jobs": {},
  "work": {},
  "deliveries": {},
  "sessions": {},
  "creation_keys": {}
}
```

| 保存内容 | 必要性 |
|---|---|
| `jobs`：规则、时区、prompt、enabled/revision、next_fire、可信 binding | 重启后恢复计划；固定业务身份及回发对象 |
| `work`：Inbox / Occurrence、身份、接纳序号、状态、结果 | 消息去重、会话顺序、区分一次计划触发和一次实际 Run；在结果提交间隙关联 Core |
| `deliveries`：幂等键、目标、内容、状态、次数、next_retry、receipt | 发送失败重试无需重新执行业务；防止重复生成待发记录 |
| `sessions`：外部作用域 → session_id | 保持聊天连续性且隔离用户/实例 |
| `creation_keys`：创建 key → Job/spec/binding | 同一 Run 重复调用创建工具不会重复建同一计划；删除 Job 后仍保留墓碑关联 |
| schema / revision | 版本检查与审计；拒绝未知格式 |

所有业务域通过同一 FileGatewayStore 修改。写入采用内存事务副本、同目录临时文件、文件 `sync_all` 后替换；Unix 再同步父目录。持有 `.json.lock` 独占锁直到全部句柄释放。失败不会把未提交副本当作当前状态；空轮询不反复刷盘。Windows 的断电持久性仍需按目标文件系统验收。

状态上限 16 MiB，超过后拒绝新增提交并保留原文件。初版无自动清理/迁移后台任务；应在停机备份后归档终态历史，不能删除未决、待发或去重/幂等关联。不要在服务运行期间手动改 JSON。

### 恢复状态

| 中断点 | 初版行为 |
|---|---|
| Pending 尚未领取 | 下次启动继续领取 |
| Running，Core 有 Completed 快照 | 从真实快照补记结果，再按相同幂等键补 outbox |
| 结果已保存，Delivery 缺失 | 根据 work.result 补入 outbox，不调用模型/工具 |
| Running，Core 不存在或状态仍未决 | `NeedsReview`；不换 run_id 自动重跑 |
| Sending 时中断，无法确认平台回执 | `NeedsReview`；不盲目重发 |
| 平台明确限流/暂时失败 | 指数退避，最多 8 次；仅发送重试 |
| 平台权限/目标永久错误 | `Failed`；不会换成最近聊天目标 |

Core 对话、工具调用与未决状态仍归 `SessionStore`。用 InMemorySessionStore 时，重启后完整运行快照丢失；JSON 只能保留计划/业务关联，不能保证断点续跑。使用 `sqlite` 示例时会额外打开 `core_sessions.db`，不把完整对话复制到 JSON。

初版不提供管理 UI 或自动审批/工具副作用核查。需要继续未决 Run 时，Host 应核查外部效果，使用现有 Core `resolve_recovery / continue_run / resume` 契约，再在停机状态调用本域 reconcile 补结果；不直接将未知工作改成 Pending。平台发送结果未知也需人工核对回执，初版不会自动解除此状态。

### 调度语义

- 三类规则：`at` 指定时间执行一次；`every` 固定秒数间隔循环；`cron` 日历循环。模型的创建和修改工具共用带 `kind` 的 schema。
- `at`: `{"kind":"at","delay_seconds":600}`（10 分钟后）或 `{"kind":"at","at":"2030-01-02T09:00:00+08:00"}`。必须二选一；精确到整秒且时间在未来。延迟在第一次保存事务中解析为绝对时间；幂等重试不重新起算。
- `every`: `{"kind":"every","every_seconds":1}`，最小 1 秒。首次保存/恢复后等待一个间隔；后续沿计划时间推进，不随执行耗时或检查延迟漂移。
- `cron`: `{"kind":"cron","expression":"0 0 9 * * *","timezone":"Asia/Shanghai"}`，六字段为秒/分/时/日/月/周。兼容旧五字段及不带 `kind` 的 JSON，秒默认为 0。两种字段数均使用 Unix `0=周日`。
- `at` / `every` 的可选 `timezone` 默认为 UTC，仅用于展示（绝对时间的偏移由 RFC3339 指定，间隔按真实秒计算）。`cron` 要求显式 IANA 时区。
- 一次性计划的 `finished=true`、`enabled=false` 与唯一 occurrence 在同一事务落盘。`finished` 只表示未来不再触发，不代表执行成功；已接受的 Core 工作、outbox 继续独立处理。超出默认 60 秒容忍窗口则记录 Skipped 并结束，不补跑、不失败重做。结束任务不能恢复或编辑重启；需要显式创建新任务。
- 秒级是时间规则与默认一秒检查周期的精度，不是实时系统保证。重叠触发跳过；停机不积压补跑。高频长期运行仍受当前 JSON 存储容量和单 worker 吞吐限制。
- Rust 原有 `Schedule { expression, timezone }`、`JobSpec`、JobService 方法签名保留；新增 `Schedule::at/after/every` 及 `ScheduleRule`。兼容结构体内部用 `@at/@after/@every` 表示非日历规则，新的 JSON 始终使用明确 `kind`。`Job` 增加 `finished`（旧文件默认 false；直接构造 Job 的 Rust 调用方需补此字段）。新数据不支持用旧二进制降级读取，应保留升级前备份。
- 星期支持 `*`、0..6 的数字、列表、升序范围；暂不支持星期步进/名称或 Sunday=7。其他字段由 cron 库解析。
- 暂拒绝同时指定 day-of-month 和 day-of-week，避免 Unix OR 与底层 AND 语义混淆。
- 默认到点允许 60 秒延迟；超过记为 misfire/Skipped，不集中补跑；同 Job 未完成则记 overlap/Skipped。
- 时区保存 IANA 名称，next_fire/planned_at 用 UTC 秒；不含节假日调休。
- 修改/暂停影响未来触发；已领取 occurrence 保留原任务与目标快照。

## 飞书接入示例

支持文本消息 WebSocket（默认）、Webhook（显式选择）、私聊配对、租户与 app 校验、open_id → owner 白名单、tenant token 缓存和文本发送。Adapter 持有连接、心跳与重连，Host 决定启动和退出。Webhook 保留 URL challenge、Token、时间窗口/签名/AES-CBC 解密。暂不支持卡片/图片/附件或线程回复。首次配置按 [LIVE_VALIDATION.md](LIVE_VALIDATION.md) 操作，普通用户只填飞书应用凭据和 Host 的模型配置。

在**运行 Host 的机器**设置以下环境变量（均由部署方提供，示例值不是凭据）：

| 变量 | 含义 |
|---|---|
| `FEISHU_APP_ID`, `FEISHU_APP_SECRET` | 同一个自建应用凭据 |
| `FEISHU_RECEIVE_MODE`（可选） | 默认 `websocket`；回调部署显式选 `webhook` |
| `FEISHU_BINDING_FILE`（可选） | Pair 保存的身份绑定；不需要手填租户、用户与聊天 ID |
| `FEISHU_TENANT_ID`, `FEISHU_USER_OPEN_ID` | 兼容旧 Host 手工配置身份；已有配对记录时以记录为准 |
| `JIUWEN_OWNER`（可选） | Host 本地业务身份，默认 `local`；保持既有身份不变 |
| `FEISHU_VERIFICATION_TOKEN` | 仅 Webhook 必填 |
| `FEISHU_ENCRYPT_KEY`（可选） | 仅 Webhook；若配置，要求签名并验证 ±300 秒时间窗口，支持加密请求体 |
| `FEISHU_LISTEN`（可选） | 仅 Webhook，默认 `127.0.0.1:8088`；WebSocket 不监听 HTTP |
| `FEISHU_API_BASE`（高级可选） | 默认直连 `https://open.feishu.cn`；本机故障测试桥可显式覆盖，普通配置省略 |
| `JIUWEN_GATEWAY_FILE`（可选） | 覆盖用户目录 JSON 路径 |
| `MODEL_API_BASE`, `MODEL_API_KEY`, `MODEL_NAME` | OpenAI 兼容模型配置，示例启用 TLS 证书校验 |

设置好后，在仓库根目录执行：

```sh
cargo run -p openjiuwen-gateway --example feishu_host --features openai,sqlite --locked
```

默认依次输出 `Feishu WebSocket connected`、`heartbeat confirmed`、`ready; no HTTP listener`。飞书后台选择“使用长连接接收事件”，订阅 `im.message.receive_v1` 并发布应用。显式选 Webhook 时输出 `Webhook listening at .../feishu/events`，部署方才需要 HTTPS 回调和 challenge 验证。凭据不写入业务状态 JSON。

向已配对机器人私聊发送“每个工作日 10 点生成示例日报，并回复这个聊天”。预期：事件落盘后 ACK；模型调用 schedule_create 后 Job 出现在 JSON；到点独立 Run 调用示例 daily_task；结果发回原聊天。ready 只证明传输就绪，不代替真实消息、工具记录和发送回执验收。

Webhook 错误定位：401 检查 token/签名/key/系统时钟；403 检查 app、tenant、用户映射与 Policy；503 表示 Inbox 未提交。WebSocket 的明确授权拒绝会记录原因并以协议200消费丢弃；格式/冲突错误仍返回400，落盘I/O等临时失败返回500，不能误确认为已接纳。传输成功不代表授权通过。后台错误通过 wait_terminated 返回；unknown send / unknown tool effect 保留 NeedsReview，不自动重试业务。

新增平台实现 `ChannelAdapter::{capabilities,run,send}`。每个稳定实例单独注册；Adapter 必须在 `accept` 提交后 ACK，平台能力与错误要如实映射。飞书虽然发送稳定 uuid，去重窗口有限，因此本实现不声明无限期幂等发送；网络结果不确定时进入核查。
