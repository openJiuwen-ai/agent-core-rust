# 飞书 Channel 双模式配置与联网验证

默认采用 **WebSocket 长连接**。Host 主动访问飞书，适合本机和设备运行；无需公网 IP、隧道、回调 URL 或 HTTP 监听端口。需要服务器回调部署时，显式选择 `webhook`，保留现有签名、Token、解密和身份校验。

## 1. 先配置飞书应用

飞书开发者后台创建企业自建应用 → 启用机器人 → 申请 `im:message.p2p_msg:readonly` 和 `im:message:send_as_bot` → 添加 `im.message.receive_v1` 事件。把测试用户加入应用可用范围，按平台要求创建版本并发布。

- **WebSocket**：事件与回调中选择“使用长连接接收事件”。平台可能要求先有一个有效连接才能保存，此时先运行下面的 Pair/Host，看到 connected 后再保存、发布。
- **Webhook**：选择“将事件发送至开发者服务器”，启动 Pair/Host 后填写可达的 HTTPS `/feishu/events` 地址，完成 challenge、保存并发布。Token / Encrypt Key 与本机保持一致。

同一应用在飞书后台选择一种接收方式；Adapter 同时具备两种实现，不表示一个实例同时开启两种传输。

## 2. 配置文件只保存部署参数

新配置复制 [WebSocket 默认模板](scripts/live-config.example.json)，填 5 项：

```json
{
  "MODEL_API_BASE": "模型 OpenAI 兼容 API 根地址",
  "MODEL_NAME": "支持工具调用的模型名",
  "MODEL_API_KEY": "本机保存的模型密钥",
  "FEISHU_APP_ID": "飞书 App ID",
  "FEISHU_APP_SECRET": "飞书 App Secret"
}
```

前三项是这个示例 Host 提供 Core 模型所需的配置，不属于 FeishuAdapter。只进行 Pair 或飞书鉴权探针时不要求模型配置。

- `FEISHU_RECEIVE_MODE` 省略时为 `websocket`；也可以显式写 `websocket`。
- Webhook 使用 [Webhook 模板](scripts/live-config.webhook.example.json)，额外设置 `FEISHU_RECEIVE_MODE=webhook`、`FEISHU_VERIFICATION_TOKEN`，如启用加密再填 `FEISHU_ENCRYPT_KEY`。`FEISHU_LISTEN` 默认 `127.0.0.1:8088`。WebSocket 不解析、不绑定这些 HTTP 设置。
- 脚本默认把授权记录放在配置旁的 `feishu_pairing.json`，测试状态放在 `state/`。需要覆盖时设置 `FEISHU_BINDING_FILE` / `JIUWEN_ACCESS_FILE`。
- 新接入不用手填 tenant_key、open_id、chat_id。配对记录不含密钥或配对码，仍应作为本机授权状态保护。
- `JIUWEN_OWNER` 是 Host 的本地业务身份，示例默认 `local`。既有部署须保留原 owner、instance 和状态路径，避免旧任务的权限绑定变化。

## 3. 首次配对：一次性私聊授权

Windows PowerShell 中设置路径（仓库路径按实际修改）：

```powershell
$repo = 'D:\workspace\jiuwen-core-dev\jiuwen-core'
$cfg = Join-Path $env:USERPROFILE '.jiuwen-core\live-validation\config.json'
$runner = "$repo\crates\access\scripts\live-validation.ps1"
powershell.exe -NoProfile -ExecutionPolicy RemoteSigned -File $runner -ConfigPath $cfg -Mode Pair
```

看到 `Setup WebSocket ready` 后，确认飞书后台已切换长连接并发布。把控制台本次打印的 `JIUWEN-...` 作为一整行普通文本发送到机器人私聊。看到 `Authenticated pairing saved` 后按 Ctrl+C，等待配对接收器退出。

配对接收器验证应用身份、非空 tenant_key、私聊类型和一次性随机码，再保存身份。它**不执行 Agent、不发送机器人回复**；未知用户的普通消息不会自动取得权限。配对成功后，正式 Host 从记录加载严格的租户、用户绑定。

已有 `feishu_pairing.json` 时无需重配；接收器拒绝覆盖已有授权。需要新配对时使用明确的新结果路径，核对后由部署者更换授权文件。

历史环境中的 `JIUWEN_SETUP_CODE` / `JIUWEN_SETUP_RESULT` 仍可显式提供；旧的租户发现开关只作用于 Pair。正式 Host 不开启发现模式。

## 4. 分层探针与 Host

```powershell
# 仅验证真实模型和工具闭环
powershell.exe -NoProfile -ExecutionPolicy RemoteSigned -File $runner -ConfigPath $cfg -Mode Model
# 仅验证飞书应用凭据，不发送消息
powershell.exe -NoProfile -ExecutionPolicy RemoteSigned -File $runner -ConfigPath $cfg -Mode Feishu
# 向已配对私聊发一条标记探针（执行即授权这次测试消息）
powershell.exe -NoProfile -ExecutionPolicy RemoteSigned -File $runner -ConfigPath $cfg -Mode Feishu -SendTestMessage
# 启动正式 Host；持续处理已授权用户消息与 Cron
powershell.exe -NoProfile -ExecutionPolicy RemoteSigned -File $runner -ConfigPath $cfg -Mode Host
```

WebSocket 模式预期依次显示 `Feishu WebSocket connected`、`Feishu WebSocket heartbeat confirmed` 和 `Feishu WebSocket ready; no HTTP listener`。ready 必须等待服务端 protobuf pong，不能仅以握手成功判断。正式 Host 不会因为收到第一条陌生消息就自动配对；没有授权绑定时明确报错，提示先运行 Pair。

主动探针默认使用配对记录的 chat_id；`FEISHU_TEST_CHAT_ID` 仅作为高级测试目标覆盖。普通回复与从聊天创建的 Cron 使用入站事件的可信目标，不依赖这个探针字段。

## 5. 两种传输共用的业务语义

```text
WebSocket：凭据发现 endpoint → WSS 握手 → 心跳 / 分片重组
Webhook：HTTP POST → Token / 签名 / 解密
                         ↓
        同一事件解析 → app / tenant / sender 授权
                         ↓
         同一 InboundSink.accept → 去重 / Pending 落盘
                         ↓
        成功 ACK → Channel worker → Core → Channel outbox
```

WS 对接纳的消息在完整消息落盘后发送成功 ACK；明确授权拒绝记录原因并以协议200确认丢弃，不创建工作，避免用403请求平台重复投递已拒绝的旧消息。格式/冲突错误仍返回400，存储I/O等临时失败返回500；不能把Store容量错误误确认为成功。断线重连后已接纳事件继续使用持久化去重。分片缓存有数量、大小和过期边界，连接 URL 中的临时凭据不打印到日志。有限的真实恢复授权观察不构成永不重投保证，详见 [场景验收](VALIDATION_SCENARIOS.md)。

Host 创建和停止 Adapter；Adapter 的一个运行 future 持有连接、心跳和重连，没有脱离 Host 的后台线程。首次 endpoint / 连接建立期间以及重连等待期间均可取消，连接关闭有超时。网络断开后重新获取 endpoint，以有上限的退避重新连接；心跳超时也触发重连。

默认配置不再依赖 HTTP 端口，但 Host/设备仍需持续在线且可以出站访问飞书和模型 API。

## 6. Cron 验证与收尾

在已授权机器人私聊发送：

> 请调用 schedule_create 创建一个测试任务：cron 为 * * * * *，时区 Asia/Shanghai，任务内容为“调用 daily_task 一次并返回示例日报”。创建后告诉我任务 ID。

先收到 Job ID，再等真实时钟到点收到日报。Chat 与 Cron 是独立 Core Run / session；daily_task 是示例工具，未连接真实业务系统。Chat 挂载 schedule_create / schedule_list / schedule_get / schedule_update / schedule_set_enabled / schedule_delete；Cron 只有 daily_task，不能管理计划。

测试后可在私聊要求“查询当前任务，然后暂停刚才的 Job ID”；删除、修改和启停工具必须使用查询到的 expected_revision。工具从当前活动聊天 Run 取得可信 owner / 目标，只能访问同一聊天的计划。暂停或删除不取消已产生的执行。

分钟级计划会重复。测完用聊天工具或 JobService 暂停 / 删除测试 Job；离线收尾工具仅用于 Host 已停止时，不能修改运行中的状态文件。

## 7. 从现有 Webhook 环境迁移

1. 保留已有授权、owner 与 cron_jobs.json / core_sessions.db。已有人工配对结果可核对 app/tenant/user 后作为 feishu_pairing.json 使用，无需重新让用户发送配对码。
2. 新版缺省为 WebSocket。**暂时保留 Webhook 的旧配置必须显式增加 FEISHU_RECEIVE_MODE=webhook**；不能只根据残留 Token 字段推断模式。
3. 切换时停止旧 Host，改成本地 websocket 模式并启动；确认连接建立后将飞书后台改为长连接、保存并按提示发布。
4. 确认新链路后关闭只用于旧 Webhook 的隧道。不要同时运行两个接收同一应用的 Host。
5. 回滚时显式选 webhook，恢复公网入口与平台订阅方式；两种模式共用原状态与身份绑定。

旧 FEISHU_TENANT_ID / FEISHU_USER_OPEN_ID 仍支持作为 Host 提供的绑定；如果配对文件存在则优先读取，并校验所属 App ID，不静默回退到其他身份。

## 8. 验证范围与常见问题

2026-10-28 原 Webhook 已完成真实飞书 → 真实模型创建计划 → 实际时钟触发 → 工具 → 私聊回发，证据保存在工作区 outputs/feishu-live-validation.json。该历史成功不能替代新增 WebSocket 的真实收发验收。

新增协议测试使用本机 HTTP / WebSocket 飞书替身与真实 Core Runtime、文件 Store；覆盖握手、心跳、断线与心跳超时重连、分片、配对授权、跨传输去重、ACK 前落盘、失败 NACK、取消退出，以及 Channel 创建 + Cron 执行 + 共用发送链路。真实联网验证结果应另行记录，不能将本机替身测试标为真实飞书通过。

最初的 WebSocket 验证完成了真实心跳和一条已授权用户私聊 → Core 模型 → 飞书回执；历史证据为工作区 outputs/access-websocket-validation.json。2026-10-28 后续四小时预算验证已补齐七条私聊、多轮、相同文本、独立配对、未授权拒绝、六种任务管理工具、真实 Host 重启与分钟触发、定时结果回传和受控断线恢复。逐项证据、失败历史及范围限制见工作区 outputs/access-validation-20261028/manifest.json 和《Jiuwen Core 验证汇报：Channel、Cron 与故障恢复.html》，不把历史单条成功替代本轮完整验证。原测试计划保持暂停，新测试计划已清理。

- connected 后没有 ready：检查心跳超时、凭据和出站网络；服务端 pong 未到之前不算可用。
- 有心跳但不回复：检查事件 im.message.receive_v1、私聊权限、应用可用范围、版本是否发布、授权文件和模型探针。
- 配对码无回复：配对阶段本来不回复，检查控制台是否显示 Authenticated pairing saved；必须精确普通文本、私聊、当前随机码。
- Webhook 401：检查 Token、签名、时间戳、Encrypt Key；不带鉴权的探针被拒绝是预期结果。
- 下次启动：保留 config.json、feishu_pairing.json 和 state/，设置路径变量后执行 Host 命令即可。WebSocket 不用启动隧道。
