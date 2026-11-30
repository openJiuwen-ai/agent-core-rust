# 从 Access 迁移到 Gateway

Gateway 是原 Access 接入层的新名称，仍然作为库嵌入 Host。Channel、Cron、Core Runtime 的调用关系、Host 所有权及持久化格式保持原样。

## 更新依赖与导入

| 原名称 | 新名称 |
|---|---|
| `crates/access/` | `crates/gateway/` |
| `openjiuwen-access` | `openjiuwen-gateway` |
| `openjiuwen_access` | `openjiuwen_gateway` |
| `AccessPolicy` | `GatewayPolicy` |
| `FileAccessStore` | `FileGatewayStore` |
| `docs/api/data/access.js` | `docs/api/data/gateway.js` |
| `docs/api/tools/build-access.mjs` | `docs/api/tools/build-gateway.mjs` |
| `docs/api/examples/access-host/` | `docs/api/examples/gateway-host/` |
| `access-host-minimal-review` | `gateway-host-minimal-review` |

路径和 Rust 名称需要消费方同步修改；不提供旧 crate 或旧类型别名。Channel/Cron 的方法签名除上述类型名称外保持不变，`feishu`、`wechat`、`openai`、`sqlite` feature 名称不变。

例如，从同级业务仓库接入时，按实际 Cargo.toml 位置调整路径：

```toml
openjiuwen-gateway = { path = "../../../jiuwen-core/crates/gateway", default-features = false, features = ["feishu", "wechat"] }
```

```rust
use openjiuwen_gateway::{
    core_run::{CoreDeps, GatewayPolicy},
    store::FileGatewayStore,
};
```

## 配置与已有状态

- 示例 Host 使用 `JIUWEN_GATEWAY_FILE`；直接运行飞书/微信示例时，未设置新变量会读取旧 `JIUWEN_ACCESS_FILE`。
- 飞书启动脚本接受配置 JSON 中的旧 `JIUWEN_ACCESS_FILE` 键，新键优先。微信启动脚本继续根据 `state_dir` 设置状态文件。
- 独立最小 Host 使用 `GATEWAY_DEMO_ROOT`、`GATEWAY_DEMO_OWNER`、`GATEWAY_DEMO_INSTANCE`；未设置新变量时仍接受相应的 `ACCESS_DEMO_*`。
- 默认 `.jiuwen-core/cron_jobs.json`、微信账号目录、配对文件、Core 数据库及 JSON schema 不变。不需要搬迁或清空用户数据。
- 可运行示例中已持久化的 `WorkspaceBinding.project_id` 仍保留 `access-host` / `access-minimal-host`，避免原 Core 快照与恢复时的工作区不匹配。这些是历史身份值，不是 crate 名。
- 飞书协议 `tenant_access_token`、鉴权端点和 token 内容保持不变；协议里的 access 与模块名称无关。

业务 Host 自己的 feature、UI、HTTP API 和配置字段不必随 SDK 一起改名。只需将依赖路径、crate 名和上述 Rust 类型引用改为 Gateway，并验证已有状态恢复。

## 验证

在仓库根目录按 [VALIDATION.md](VALIDATION.md) 执行 Gateway 测试与示例编译。接口页面生成命令为：

```sh
node crates/gateway/docs/api/tools/build-gateway.mjs
```

消费方应同步更新锁文件中的包名，并使用 `--locked` 编译检查，避免借重命名升级其他依赖。
