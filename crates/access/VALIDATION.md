# 初版验证记录

日期：2026-10-27。平台：Windows x86_64，Rust 1.98.1。基线 `origin/main` / `bdbda10c283597c17518b823b514837d536d0583`；开发分支 `feat/channel-cron`。

| 检查 | 结果 |
|---|---|
| `cargo test -p openjiuwen-access --all-features --locked` | 16 项通过 |
| `cargo test -p openjiuwen-access --no-default-features --locked` | 12 项通用测试通过（上述测试的子集） |
| `cargo clippy -p openjiuwen-access --all-targets --all-features --locked --no-deps -- -D warnings` | 通过，包含可编译 Host 示例 |
| `cargo fmt -p openjiuwen-access -- --check` | 通过 |
| `cargo test -p openjiuwen-core --no-default-features --features react_agent,store-sqlite --test react_rail_durable --locked` | 原 Core 的 4 项定向回归通过 |
| `git diff --check` | 通过 |

覆盖重点：

- 两次真实 Core Run：创建阶段不执行业务；到期阶段业务工具只执行 1 次；创建确认 1 次、定时结果发送失败及重试 2 次，共 3 次发送尝试。
- 新 Cron session 不含创建聊天历史；固定原实例/租户/群目标；事件重复与内容冲突处理。
- 真实后台 Channel / Cron 循环完成两阶段用例；正常关闭释放锁；超时关闭中止等待容量的 worker，保留未决工作；重复服务启动和 Adapter 启动失败可见。
- JSON 独占锁、重新打开、损坏文件保留、创建幂等、版本和 owner 校验、weekday 时区、misfire / overlap。
- 故障状态夹具模拟“Core 完成但 JSON 结果未提交”和“已发送但无回执”；前者补 outbox，后者隔离。SQLite 测试实际关闭后重开 Core Store。
- 飞书签名、AES-CBC 解密、token 和时间窗口；本机 Webhook 在 ACK 前真实落盘；拒绝错租户/未知用户；本机平台 API 验证 token 缓存、目标和稳定 UUID。

范围限制：模型是确定性替身，业务工具是计数/示例工具，飞书 API 是本机 HTTP 替身。未向真实租户发送消息，未进行真实模型、断电、跨设备/多 Host、全 workspace 或设备 feature/资源验收。原 Core 编译器警告沿用基线，没有在本次改动中批量处理。

复现说明见 [README.md](README.md)，测试源码见 [tests/contracts.rs](tests/contracts.rs)。完整执行日志保存在本任务工作区 `outputs/access-*.log`，不将带路径的编译日志作为库源码提交。
