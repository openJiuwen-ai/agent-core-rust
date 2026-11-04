# Gateway C API 与 C++ Host

Gateway 是可选的嵌入式库。C Host 使用 `crates/ffi/capi/capi_include/openjiuwen/gateway.h`；TV C++ Host 使用同目录 `GatewayHost.hpp`。旧 `Agent`、`AgentConfig` 和默认 feature 不变。

## 构建与交付

仓库根目录，PowerShell 或 Linux shell：

```sh
cargo build --locked -p openjiuwen-capi --features gateway-wechat,gateway-sqlite
cargo test --locked -p openjiuwen-capi --features gateway-wechat,gateway-sqlite --lib -- --test-threads=1
```

`gateway` 提供装配、调度、授权和状态；`gateway-wechat` 增加个人微信 iLink；`gateway-sqlite` 增加持久化 Core SessionStore。`l0/l1/l2/full` 的既有默认值不变；按需选择原生模型 provider 或已有 Host provider 注册。

OHOS shim 设置 `SHIM_FEATURES=gateway-wechat,gateway-sqlite`，同时显式设置 `OHOS_LLVM`、`OHOS_NDK`、`JIUWEN_CORE_TREE`、`SHIM_OUT`；脚本使用锁文件。静态 C API 合入 `libjiuwen_core.z.so`，继续隐藏 `openjiuwen_*`；新增导出为 `jiuwen::GatewayHost`。TV 同时更新 SDK 扩展头和这一个 so。不要另外装载一份 C API so。

## 装配与配置

以下 JSON 是配置模板；路径、地址、模型与凭据由 Host 配置注入，不能直接作为设备部署配置：

```json
{
  "schema_version": 1,
  "root": "/absolute/private/writable/gateway",
  "owner": "local-owner",
  "instance_id": "wechat-tv",
  "session_store": "sqlite",
  "agent": {"prompt_template": [{"role":"system","content":"以实际授权工具为准。"}]},
  "model_client": {"client_provider":"OpenAI","api_key":"CONFIGURE_AT_DEPLOYMENT","api_base":"https://MODEL_HOST/v1"},
  "model_request": {"model_name":"MODEL_NAME","max_tokens":512},
  "runtime": {"max_iterations":8,"capacity":1},
  "cron": {"tick_interval_ms":1000,"misfire_grace_secs":60},
  "wechat": {"poll_timeout_secs":45}
}
```

`model_client.client_id` 默认 `gateway-host`、`api_key` 默认空串、`verify_ssl` 默认 true；其余连接字段沿用 Rust ModelClientConfig，provider 扩展字段保留。model_request 沿用 Rust ModelRequestConfig，包含 provider 请求扩展。创建时初始化模型客户端以检查 provider，不发送推理请求。已有 Host 模型注册可复用。

`agent` 接受 custom_headers、prompt_template_name、prompt_template、prompt_mode、sys_operation_id、context_engine_config、context_processors、workspace。模型与迭代次数由顶层 model_client/model_request/runtime 指定，重复在 agent 中指定会报错。agent/context_engine_config、runtime/cron/wechat 和顶层未知字段拒绝；enable_tiktoken_counter=true 明确拒绝，因为 Core 尚未接线。context_processors 沿用 Core 的结构化配置。

runtime 默认采用 Rust ReactRuntimeConfig：streaming=false、context_processing=true、max_iterations=30、max_model_retries=2、lease_ttl_ms=30000、context_tokens=128000、output_tokens=4096；capacity 默认 1（1..1024）。允许显式覆盖这些字段；token budget 必须覆盖工具 schema，默认计数是字节估算。Cron 时间语义、错过触发处理和六个 schedule_* 工具均复用原 Gateway。

root 必须绝对、私有、可写。目录包含 gateway.json（计划/工作/投递）、core_sessions.db（执行快照，SQLite 模式）和 wechat/（微信登录与授权状态）。memory 模式只保存 Gateway 状态，不保存 Core 会话；capabilities/status 会标记这一差异。板端 Host 负责目录权限和启动顺序；交叉编译不证明目标文件系统的锁、原子替换、空间和断电恢复行为。

## C ABI

所有 control API 在同一个 Host 控制线程串行调用；不可在 Tokio worker 或回调内重入。输入 view 仅借用到函数返回；输出/error 必须零初始化，使用既有 owned_json_free/error_free 释放。

| 入口 | 契约 |
|---|---|
| gateway_create(runtime, config, callbacks, out, error) | 构造；必须提供 authorize。成功才接管 userdata；失败由 Host 自行释放 |
| gateway_command(gateway, request, out, error) | 同步管理和查询，下表定义 op |
| gateway_start | 启动已登录/配对的 Channel 与 Cron，失败回滚；运行中或登录/配对活跃时拒绝重复启动 |
| gateway_shutdown(grace_ms) | 停接入/触发/领取，按同一截止时间排空运行和当前发送；0..300000 ms。重复关闭成功；错误不跳过其他清理 |
| gateway_free | shutdown 后调用，兜底中止不是成功排空证明 |
| gateway_wechat_begin | 请求 {kind:login} 或 {kind:pair}，返回独立 operation；须在启动前使用，同一 Gateway 只允许一个活跃操作 |
| gateway_operation_poll | 非阻塞快照：pending、waiting_scan、waiting_pair、completed、failed、cancelled |
| gateway_operation_cancel/free | 请求取消/释放；operation 保活 runtime 和适配器，不能与 poll 并发释放 |

状态码复用既有 ABI，增补 -20 Conflict、-21 Denied、-22 Storage、-23 Service；error.message 保留原因。未知 op/字段、无效配置返回 -1。平台异步失败在 operation 终态携带 code/error；poll 返回 0 只表示快照读取成功。

## 管理与查询 JSON

| op | 其他请求字段 | 结果 |
|---|---|---|
| job_create | spec、binding、key | 原生 Job，含 id/revision/next_fire；key 幂等，相同 key 不同参数冲突 |
| job_list | 无 | 当前 Host owner 的 Job 数组 |
| job_get | id | Job |
| job_update | id、expected_revision、spec | 更新后的 Job |
| job_set_enabled | id、expected_revision、enabled | 更新后的 Job |
| job_delete | id、expected_revision | {deleted:true} |
| send | binding、key、text | {delivery_id}；仅代表落盘，最终发送查 delivery_list |
| capabilities | 无 | 平台/存储/规则能力与首版限制 |
| status | 无 | configured/running/terminated/stopped、service_error、计数、微信账号和绑定；不返回 token |
| work_list / delivery_list | 可选 offset=0、limit=100（1..1000） | {total,items}，只读 DTO；不提供内部 State 的写入口 |

binding={owner,target:{instance_id,tenant_id,conversation_id,thread_id}} 必须来自 Host 信任的账号/绑定信息，不可从模型参数直接透传。微信 status.account.bot_id 是 tenant_id，status.bindings 的用户键是 conversation_id。查询当前配置 owner，所有可返回对象仍受 authorize 检查。首版固定一个 owner、一个微信实例和同一套 Chat/Cron 模型配置。

spec={schedule,prompt}；schedule 支持 {kind:at,delay_seconds:600}、{kind:at,at:"2030-01-01T09:00:00+08:00"}、{kind:every,every_seconds:3600}、{kind:cron,expression:"0 0 9 * * *",timezone:"Asia/Shanghai"}；at 与 delay_seconds 二选一。保留原生五/六字段 cron、IANA 时区、revision 和幂等语义。暂停/删除影响未来触发，历史工作不抹除。

## 授权与工具回调

callbacks 的 struct_size 必须至少覆盖当前表，尾部可追加。authorize 接收 {action:binding,binding} 或 {action:tool,context,call}，返回 0 才允许；必须短时返回、线程安全。配置 tools 为 Rust ToolInfo 数组：name/description/parameters。Chat 自动注册六个 schedule_*，Cron 不获得这些工具；Host 对每次工具调用仍可拒绝。

invoke_tool 在 blocking worker 上运行，接收 {tool_name,context} 和参数。context 含可信 binding、run_kind、identity、workspace、allowed_tools、deadline_remaining_ms、cancelled；参数中的 _ojw_host_tool_call_id 是 Core 附加的可信元信息，严格业务解析前应剥离。回调必须限制自己的耗时；首版没有异步 complete 协议或强制停止 C++ 外部副作用的能力。取消快照不构成外部副作用回滚证明。

输出由 owned_json_clone 分配；通过 C++ shim 调用时使用 GatewayHost::JsonOutput，避免直接引用隐藏的 C ABI。destroy 在最后一个回调退出后执行一次，可能晚于 free；Host 应保持回调代码可执行，不能提前卸载模块。

## C++ 使用顺序与二维码

GatewayHost 提供 Create、Command、Start、Shutdown、WechatBegin、WechatPoll、WechatCancel 和 LastError；禁用复制，析构兜底清理。

```cpp
// host 为 jiuwen::GatewayHost；config 与线程安全 callbacks 由业务准备。
int rc = host.Create(config, callbacks);
// 首次：WechatBegin("login")，轮询到 waiting_scan，把 qr_svg 显示到前端。
// 完成扫码后释放该 operation（WechatCancel），再 WechatBegin("pair")。
// 前端显示 pairing_code；用户在机器人私聊发送该文本，轮询 completed。
// 释放 operation 后 Start；Command 查询状态/管理计划，退出前 Shutdown。
```

qr_svg 是原生 qrcode 库产生的完整 SVG，前端只需显示 SVG；无需引入新的二维码 SDK。qr_content 也提供给已有 QR 控件。终态不保留二维码和配对码；不把 token 传给前端。TV 业务仍需将 AgentManager 方法接到自己的 IPC/UI 调用入口；本版不修改既有 IPC 协议。

首版不提供逐工作项取消/重试/NeedsReview 人工恢复、自定义 adapter/store/factory、热更新配置或多 owner 管理。它们不影响既有六项计划管理及内建微信链路，但不能通过修改内部 JSON 模拟完成。

可编译交互样例：crates/ffi/capi/examples/cpp/gateway_host.cpp。CMake 设置 OPENJIUWEN_BUILD_GATEWAY_EXAMPLE=ON 并指定已构建的 C API 库。login 生成临时 SVG，pair 显示一次性授权码；start/stop 控制服务，其余输入按管理 JSON 处理。SVG 在登录结束后删除。样例不装配业务工具。
