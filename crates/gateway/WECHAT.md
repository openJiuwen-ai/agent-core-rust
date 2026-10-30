# 微信 Channel：配置、Host 接入与 JiuwenVA 兼容边界

本实现针对个人微信 iLink / ClawBot，不是企业微信。只新增 `openjiuwen-gateway` 的可选 `wechat` feature；Core 本体、现有飞书默认 feature、原 ChannelAdapter 的必需方法和公共数据结构保持不变。首版支持私聊文本；群聊、图片、语音与文件不进入 Agent。

## 1. 用户只做扫码和授权

Windows PowerShell，在本仓库根目录执行。需要 Rust/Cargo 和可访问微信、模型服务的出站网络；不需要公网域名、回调服务器、HTTP 监听端口或隧道。

```powershell
# 首次：自动请求二维码，在提示的本地 SVG 中扫码，然后在机器人私聊发送控制台授权码。
powershell.exe -NoProfile -ExecutionPolicy RemoteSigned -File .\crates\gateway\scripts\wechat.ps1 -Mode Setup
```

终端显示 `Open ...login-qr.svg locally` 后，在本机打开该文件，微信扫码并确认。登录二维码和授权码各有五分钟有效期，过期重新运行 Setup。二维码完成/取消后删除；请勿把二维码或授权码分享给其他人。

接着终端打印 `JIUWEN-...`：将这一整行普通文本发到机器人私聊。配对阶段不运行 Core、不发送机器人回复；以 `WeChat account authorized` 为成功标志。后续无需手填 bot_token、用户 ID、会话 ID 或 context_token。

**扫码登录和 Agent 授权是两个不同步骤。** 即使有人能发消息，也不会自动获得调用本机工具的权限。重新登录不同账号不能覆盖旧实例，请使用新的 instance_id 和 state_dir。相同账号重新登录保留授权，重置旧轮询游标和上下文；历史消息由稳定事件 ID 去重，旧授权控制消息不会执行 Agent。

复制 [Host 配置模板](scripts/wechat-config.example.json) 到仓库外，填写现有模型三项，保留 `channels.wechat.enabled=true`：

```powershell
$cfg = Join-Path $env:USERPROFILE '.jiuwen-core\wechat\config.json'
# 先用编辑器创建并填写 $cfg，不能把占位值直接用于联网。
powershell.exe -NoProfile -ExecutionPolicy RemoteSigned -File .\crates\gateway\scripts\wechat.ps1 -Mode Host -ConfigPath $cfg
```

Host 显示 `WeChat long polling ready` 后发送普通私聊消息测试。ready 表示首次有效的鉴权轮询响应和批次处理完成，不只是加载了本机 Token。模型配置只供 Host；Setup 不要求模型凭据。

默认状态目录为用户目录 `.jiuwen-core/wechat/default/`。高级配置可在 `channels.wechat` 下设置 `instance_id`、`state_dir`，根字段 `owner` 默认 `local`。Setup 和 Host 必须使用相同配置/状态目录；自定义配置时，两次都传 `-ConfigPath`。不要求用户设置轮询间隔或服务 URL。

Windows/Linux 的直接 Cargo 入口也可使用：

```sh
cargo run -p openjiuwen-gateway --no-default-features --features wechat --example wechat_setup --locked
cargo run -p openjiuwen-gateway --no-default-features --features wechat,openai,sqlite --example wechat_host --locked
```

直接运行时由 Host 环境提供 `WECHAT_STATE_DIR`（可选）、`WECHAT_INSTANCE_ID`（可选）、`JIUWEN_OWNER`（可选）、`MODEL_API_BASE`、`MODEL_NAME`、`MODEL_API_KEY`。调用库时无需环境变量。

## 2. Host 接口与生命周期

| 接口 | 语义 |
|---|---|
| `WechatConfig::new(absolute_state_dir)` | Host 指定设备/应用私有状态目录，其他值使用默认配置 |
| `WechatAdapter::new(config, clock)` | 持有实例状态文件锁；不连网、不启动线程、不读取环境 |
| `account_info()` / `bindings()` | 获取账号是否需重登、已授权用户，不返回平台 Token |
| `request_login(stop)` | 获取二维码及展示内容；支持取消 |
| `finish_login(qr, stop)` | 等待扫码确认并持久化账号；UI 由 Host 展示 |
| `WechatPairing::new(owner)` / `pair(pairing, stop)` | 随机码私聊授权，自动获取用户 ID，绑定 Host 的业务 owner |
| `subscribe_status()` | 通过 Tokio watch 提供连接、重连、需登录等状态；无 Tauri 依赖 |
| 原 `ChannelAdapter::run / send / capabilities` | 保留原签名；微信适配既有 Channel 注册与发送链路 |
| 新增带默认实现的 `startup_timeout()` | 原 Adapter 仍默认 15 秒；微信允许首次长轮询等待 |
| 新增带默认实现的 `scheduled_delivery()` | 原 Adapter 根据原布尔能力返回语义；微信返回 RequiresConversationContext |
| 新增带默认实现的 `deliver()` | 原 Adapter 直接包装 send；微信可返回 Sent / Deferred / Failed |

首次 UI 登录/授权在 Channel.start 之前完成，不能把五分钟扫码等待塞进服务启动 ready。正常运行只有一个轮询 future；网络失败退避重试，取消会结束正在等待的 HTTP 请求及退避。账号失效保存 LoginRequired 状态并返回错误，Host 决定何时重新展示登录向导，不静默扩大授权。

Host 持有 Channel/Cron 的 Handle。关闭时先停接收、停 Cron 触发与新执行，再 drain 当前 Run 和 Outbox。多段发送由 Outbox 持有，关闭接收不等于强制中断出站；达到 Host 关闭期限的未知发送结果沿用 NeedsReview。没有 Adapter 自建 Tokio runtime 或后台孤儿任务。

## 3. 两条链路

```text
微信 getupdates
  → 身份/消息类型检查 → 保存会话上下文
  → InboundSink.accept（去重 + Pending 落盘）
  → 整批处理完毕后保存游标
  → Channel worker → Host 提供的 Core Runtime → Outbox
  → WechatAdapter：读取目标上下文 → sendmessage

schedule_create / schedule_update 等计划工具
  → 现有 JobService → Cron 到点触发 → 独立 Core Run
  → 同一 Outbox → 同一微信发送器
```

Gateway 内嵌于 Host，复用现有 Core 执行接口。Target.tenant_id 在微信映射为机器人账号 ID（微信没有飞书式企业租户），conversation_id 映射为当前私聊用户 ID，thread_id 为空。发送前检查实例、账号、owner、用户绑定，不能把 Cron 结果发给“最近聊天的人”。

## 4. 微信发送限制与持久化

微信推送依赖 context_token，不能保证长时间不互动后仍可主动发送。默认每次新入站最多发送 10 个分段，文本每段最多 2000 字符；这是参考实现的保守策略，可收紧。默认上下文使用上限、待投递结果保留时间均为 24 小时，是本地策略，不是平台有效期保证。实际平台规则需要扫码联网验收。

- 只发送最终结果，不逐 token 或逐工具事件发送。
- 上下文缺失、过期、配额不足或平台明确拒绝时，延后投递，等待同一用户的新消息；每 30 秒重新检查条件，不在没有上下文时调用发送 API。
- 等待不消耗普通网络重试次数，不重新执行 Core；超过保留时间明确 Failed，不无限堆积过期结果。
- 长文本按段保存进度，部分完成后只继续未发送部分。
- HTTP 超时、响应丢失、服务端 5xx 等不确定结果进入 NeedsReview，不能盲目重发。`idempotent_send=false`；稳定 client_id 不是平台幂等的证据。
- 成功回执 `wechat:accepted:<delivery_id>` 是平台 API 接受标记，不是已读回执或平台返回的消息 ID。

为了兼容现有枚举和文件格式，逻辑上的 **WaitingForContext** 编码为现有 `DeliveryStatus::Pending` + `error` 的 `WaitingForContext:` 原因 + `next_retry`。没有给现有 DeliveryStatus 增加变体，避免破坏调用方 exhaustive match，也不增加 Delivery / SendFailure 必填字段。

| 文件 | 内容与必要性 |
|---|---|
| `session.json` | 账号凭据、授权绑定、同步游标、每会话 context_token / 额度、接收去重辅助、分段发送进度；独立 schema |
| `session.lock` | 一个账号状态目录同时只允许一个 Adapter 持有，避免多个轮询器争抢消息 |
| `cron_jobs.json` | 沿用原 schema 1：计划、入站工作、结果和投递状态 |
| `core_sessions.db` | 示例启用 sqlite 时保存 Core 运行会话 |

账号、绑定和同步状态在微信专用 session.json 中合并保存，是对设计草案中三个文件的实现收束：原子替换便于保持账号与进度一致，也避免跨文件半提交。不会混入现有 cron_jobs.json。文件写临时文件、sync、原子替换；Unix 凭据文件权限 0600，Windows 应使用应用/用户私有目录并由 Host 管理 ACL。Token 和上下文不进入模型 prompt、日志或普通配置模板。内存缓存不能替代这些持久化内容。

## 5. 合并到 JiuwenVA 时的兼容要求

集成时以消费方实际依赖为准：Host 与 Gateway 必须使用同一份 Core 类型和 feature 配置。以下是接入约束，不代表某个 JiuwenVA 版本或设备已经完成集成验收。

推荐在 VA Host 层添加可选依赖，路径按合并后的工作区调整：

```toml
[dependencies]
openjiuwen-gateway = { path = "../jiuwen-core/crates/gateway", default-features = false, optional = true, features = ["wechat"] }

[features]
wechat = ["dep:openjiuwen-gateway"]
```

接入注意事项：

1. 先将 VA 的 Core 依赖和 gateway 的 Core 依赖统一到同一版本、同一路径；不能把两套同名 Core 的类型混传。保留 VA 已有工具、模型实现和安全策略，适配为 CoreDeps。
2. 使用 [wechat_embed.rs](examples/wechat_embed.rs) 的可编译装配方式：由 VA 注入 CoreDeps、Clock、FileGatewayStore 和状态目录。该示例不启用飞书、OpenAI 或 SQLite，不创建 runtime。
3. 复用 VA 的 Tokio runtime；Tauri/UI 只展示二维码与状态、发送取消请求，不在 UI 线程等待长轮询或写存储。
4. 模型 provider、ToolGate、GatewayPolicy、并发容量、业务工具继续由 VA Host 提供。WechatAdapter 不选择模型，也不直接执行设备工具。
5. 正常 Feishu 与 Wechat 在同一个 ChannelService 注册不同 instance_id。共享计划 Store 只开一个 Host，不能运行两个进程写同一 cron_jobs.json。
6. 关闭 wechat feature 时，不引入微信网络/二维码依赖；Gateway 不改变 Core 的默认 feature、C/JNI/NAPI ABI。Android/OHOS 交叉编译、资源占用、TLS 与实际设备目录权限仍需在对应目标上验收。

## 6. 验证方法与范围

本地协议测试使用 loopback HTTP iLink 替身、真实文件 Store、真实 Core Runtime 与确定性模型。覆盖扫码结果保存、精确私聊授权、账号隔离、游标重启恢复、重复投递去重、落盘失败保留游标、Channel 创建计划与 Cron 执行、等待上下文恢复、分段续发、不确定发送、结果过期和取消长轮询。这些本地测试与上述真实联网验证分别记录，不能相互替代。

复现检查：

```sh
cargo test -p openjiuwen-gateway --all-features --locked
cargo test -p openjiuwen-gateway --no-default-features --locked
cargo check -p openjiuwen-gateway --no-default-features --features wechat --example wechat_embed --locked
cargo clippy -p openjiuwen-gateway --all-targets --all-features --locked --no-deps -- -D warnings
cargo fmt -p openjiuwen-gateway -- --check
```

参考源码基线：ZeroClaw 6a99c3d 的 wechat.rs，JiuwenSwarm d32f110 的 wechat_connect.py；参考扫码体验、iLink 协议和会话约束，按本项目入站落盘和 Host 所有权边界实现。
