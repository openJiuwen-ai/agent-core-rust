# openjiuwen-gateway-capi

把 `openjiuwen-gateway` 的**微信 channel** 能力封装成 C ABI，供鸿蒙 SA
（`tvservice_oh61lts`）调用。入口定义见
`capi_include/openjiuwen_gateway/gateway_wechat.h`：原 16 个链路入口之外追加
第 17 个 `openjiuwen_gateway_wechat_logout`（清除本地登录态与授权绑定，供
「断开连接、换绑新用户」使用）；cron、feishu、TaskService、
`send`/`deliver`/`send_one`、prompt 拼接、store 快照一律不封。

方案文档：`gateway_capi.md`（§一~§十）。

## 构建

```bash
cargo build -p openjiuwen-gateway-capi --release   # target/release/libopenjiuwen_gateway_capi.{so,a}
```

头文件在 `capi_include/openjiuwen_gateway/gateway_wechat.h`；全链 C 演示在
`examples/c/wechat_loop.c`。

## SA 接入顺序（首次启用一次）

```
create → status → login_begin/login_wait×N → pair_begin/pair_wait×N
       → start(timeout_ms=0) → 轮询 status 直到 running
```

日常循环：`poll_inbound(limit)` → 交给 HAP（`requestAgent`，convId=conversationId
**原样**，不加前缀）→ HAP 清洗回复 → `complete_inbound(workId, 人话)` /
`fail_inbound(workId, err, needs_review=0)` → outbox 后台回发微信。

登录失效：`status == login_required` → `stop` → 登录三件套 → `start`。

## 调用方归属（v2）

| 入口 | 调用方 |
|---|---|
| `poll_inbound` | **SA 内部**（轮询必须常驻） |
| `complete_inbound` / `fail_inbound` | **HAP 经 NAPI**（回复文本只有 HAP 能清洗） |
| 其余 13 个 | SA 内部（生命周期、登录、配对、状态） |

## 关键约束与坑（详见头文件注释）

1. 登录 / 配对 / 入站**互斥**（receive_guard）：Running 状态下 `login_wait` /
   `pair_wait` 返回 `-7`；必须 stop → 登录 → start。
2. `start` 最长阻塞 `poll_timeout+10 s`：**必须** `timeout_ms=0` 异步启动，
   失败原因进 `status.lastError`。
3. `start` 前置「已登录 + bindings 非空」，否则只得到笼统错误。
4. 配对窗口内正常消息被丢弃并标记 seen——不能在 Running 状态下配对。
5. `messages_per_inbound` 上限 **10**（gateway 硬校验，调大只能改 gateway）。
6. 主动推送受 `context_token` 约束：`send_text` 是**排队**不是发送成功。
7. 同会话串行：`Running`/`NeedsReview` 挡住后续消息；`fail_inbound` 的
   `needs_review` **恒传 0**。
8. `fail_inbound` 不产生回复，属预期；不要用 `send_text` 补话术（会永久堵死会话）。
9. `state_dir` 必须绝对路径；`store_path` 独占锁，重复 create 第二实例失败。
10. `poll_inbound` 不启动也能调（返回 []）；判运行只看 `status.running`。
11. `complete_inbound` 文本必须是清洗后的人话。
12. 每条入站必须落到 `complete_inbound` 或 `fail_inbound` 之一，漏一条永久堵死
    该会话及其后续消息。

## 已知遗留风险（§14.5）

SA 进程崩溃后 `reconcile` 把残留 `Running` 改成 `NeedsReview`，当前 ABI 无接口
能复位。方案建议追加第 17 个入口 `recover_inbound`（需 gateway 补
`ChannelService::recover_inbound`），本期未实现。

## 实现说明

- `src/abi.rs`：与 `openjiuwen-capi/src/abi.rs` **字节一致**的 C 结构子集，
  新增错误码 `-7/-8/-9`。两库可被同一 SA 同时链接。
- `src/handle.rs`：自持 multi_thread tokio runtime（不复用 openjiuwen-capi 的
  shared_runtime）；长期持有 adapter/store/deps，`start` 前重建
  `ChannelService`；异步 start 失败写 `last_error` 槽。
- `src/policy.rs`：默认放行 `GatewayPolicy`（adapter 是唯一可信身份来源，
  不向 ABI 暴露授权回调）。
- `src/wait.rs`：`timeout + Cancellation` 切片工具；超时本地 cancel 本轮等待，
  服务端状态不受影响，可安全重入。
