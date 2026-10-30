# Gateway 本地验证

在 jiuwen-core 仓库根目录运行。首次需要下载依赖，缓存齐全后可加 `--offline`。

```sh
cargo test -p openjiuwen-gateway --all-features --locked
cargo test -p openjiuwen-gateway --no-default-features --locked
cargo check -p openjiuwen-gateway --no-default-features --features wechat --example wechat_embed --locked
cargo clippy -p openjiuwen-gateway --all-targets --all-features --locked --no-deps -- -D warnings
cargo fmt -p openjiuwen-gateway -- --check
cargo test -p openjiuwen-core --no-default-features --features react_agent,store-sqlite --test react_rail_durable --locked
node crates/gateway/docs/api/tools/build-gateway.mjs
git diff --check
```

预期：命令退出码均为 0，普通测试没有失败。`live_model` 中的外部模型/飞书测试默认 ignored，不要求联网凭据；运行它们需要显式选择，步骤见 [场景验收](VALIDATION_SCENARIOS.md)。Core 既有编译警告应与 Gateway 自身的错误分开判断。

## 覆盖范围

| 测试模块 | 主要检查 |
|---|---|
| `contracts.rs` | 两次真实 Core Run、工具隔离、固定目标、幂等、版本和文件持久化 |
| `management` / `time_rules` | 六个计划工具、可信聊天绑定、at/every/cron 与时区规则 |
| `runtime_scenarios` | 多轮、顺序、积压、错误、重叠、容量等待和停机 |
| `process_scenarios` | 独立测试进程退出、重启和崩溃恢复；不操作用户 Host |
| `feishu_faults` / `feishu_websocket` | 本机协议服务、鉴权、ACK、重连、配对与发送失败 |
| `wechat` | 本机 iLink 协议服务、扫码、授权、条件投递及分段恢复 |

本地测试使用真实 Core Runtime、文件/SQLite Store、确定性模型和本机平台替身。它们不代表真实模型、飞书/微信、物理断电、目标设备或多 Host 的验收。真实平台运行结果应单独记录版本、配置、证据与限制，不将个人会话状态或编译日志写入库文档。

独立 API 文档及可编译最小 Host 样例的维护方式见 [docs/api/README.md](docs/api/README.md)。
