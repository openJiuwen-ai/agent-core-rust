# Gateway 最小 Host

`src/lib.rs` 是已有 Host 的嵌入装配函数；`src/main.rs` 完整创建真实 Core 模型工厂、SQLite、飞书适配器和精确会话授权。它们不依赖 VA 或 Tauri。

在 **jiuwen-core 仓库根目录**运行：

```powershell
cargo check --manifest-path crates/gateway/docs/api/examples/gateway-host/Cargo.toml --locked --offline --all-targets --target-dir target
cargo run --manifest-path crates/gateway/docs/api/examples/gateway-host/Cargo.toml --locked --offline --target-dir target -- --help
```

首次下载依赖时移除 `--offline`。帮助入口不联网；正常运行则会启动真实平台接收及 Core 执行。详细设置与代码说明见 `crates/gateway/docs/api/index.html` 中“完整入口”。

运行前需要设置 `GATEWAY_DEMO_ROOT`（专用绝对目录）、`GATEWAY_DEMO_OWNER`、`GATEWAY_DEMO_INSTANCE`、`FEISHU_APP_ID`、`FEISHU_APP_SECRET`、`FEISHU_BINDING_FILE`、`MODEL_API_BASE`、`MODEL_API_KEY`、`MODEL_NAME`。飞书绑定文件来自先前完成的私聊配对，参见 `crates/gateway/LIVE_VALIDATION.md`。

使用专用测试机器人，或先正常停止消费同一机器人事件的旧 Host；保持 owner/instance 和状态路径在重启后稳定。示例不授予业务工具，Chat 可管理计划，Cron 可生成模型文本。Ctrl+C 会停止新接收/触发、排空当前运行并关闭出站。

编译/帮助入口通过不代表真实平台、模型或业务工具验收通过。未知执行与发送结果需核对后处理，不能清空状态盲目重跑。
