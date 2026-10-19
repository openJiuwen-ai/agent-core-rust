# 旧代码公开接口兼容性检查

基线：`b348bf244fe05cb810ecd7094e3a75e47fb5e1d6`（当前 Git HEAD）。范围为 jiuwen-core 的既有受版本控制代码，新增 openjiuwen-harness 的更名遵循已批准的独立更名要求。

## 结论与检查范围

对修改文件中的 261 个既有公开声明作 Rust AST 比对，未发现旧签名删除、改名或变更，也没有增加旧 trait 的必需实现方法。检查涵盖函数、方法、公开结构体字段、枚举、类型别名、trait、关联类型和常量。其余未修改旧文件通过与 HEAD 内容一致性保持基线。

JNI、Node/NAPI、Python 绑定的既有受版本控制源码与 HEAD 完全一致，包括方法注册和导出路径。编译验证针对本机目标；未执行其他平台的真机或二进制 ABI 测试。Rust 新模块、增量方法及有默认实现的 trait 扩展保留，新运行时的对外 API 与旧接口分开。

完整声明比对结果见 [public-api-audit.json](public-api-audit.json)。此检查验证声明与源码契约，不能代替全部外部业务集成测试。已保留工具回调停止和 Unicode 截断等内部修复。

## 已修复的兼容性问题

| 风险 | 修复结果 |
| --- | --- |
| SessionSnapshot 新公开字段破坏原有结构体字面量初始化，并改变 JSON | 恢复原来的 version、messages 字段和 JSON 形状；运行时状态通过 ExecutionSnapshot.product_state 持久化 |
| 普通 ModelContext 的 StatefulContext 从空状态变成持久状态 | 恢复旧空状态行为；FullCompact 从新运行时适配器获取状态 |
| BaseAbilityManager 默认关闭全局工具查找，要求额外注册本地 metadata | 默认恢复旧全局查找；ReactRuntime 对每个新建 agent 显式禁用全局查找 |
| 参数处理默认改为严格 JSON 对象，破坏旧 Python-like 参数及数组输入 | 普通批量、单次调用分别保留旧解析逻辑；严格校验只用于显式隔离模式 |
| 普通 MCP 客户端将 isError 内容改为 Result::Err | 旧客户端保留内容结果；harness 显式启用 with_strict_errors |
| 模型错误消息、原因及诊断返回格式变化 | 普通客户端保留旧错误消息与 cause；durable 模型边界显式启用安全分类诊断 |
| 普通 ReAct 改用带配置模型调用并改变 checkpoint 行为 | 普通调用沿用 invoke/stream 分发、fresh invoke context 和 stream 保存失败日志；durable 模式使用独立恢复与持久化流程 |
| 工具回调 tool_call 字段新增 type，并拒绝未改写的旧参数 | 回调保留原 id/name/arguments 形状；未改写参数保持原文本，仅校验显式改写的参数 |

## 验证

本机五个相关 crate 全部 target 编译检查通过；旧消费者 7 项、single_agent 231 项、context_engine 321 项、harness 107 项、Rust 应用 75 项测试通过，合计 741 项通过，17 项依赖额外环境的测试按原配置跳过。

外部消费者回归测试位于 `crates/openjiuwen-core/tests/legacy_public_api.rs`，使用原有公开路径并仅实现旧 trait 的必需方法。覆盖旧结构体初始化与 JSON、空状态、工具/回调/处理器/模型 trait 实现、默认全局查找、两种旧参数解析、隔离模式严格校验，以及模型错误消息的旧默认与新模式显式启用。

复现声明比对：

```sh
cargo run --locked --manifest-path scripts/public-api-audit/Cargo.toml -- "$PWD"
```

复现编译与回归：

```sh
cargo check --locked -p openjiuwen-core -p openjiuwen-harness -p openjiuwen-jni -p openjiuwen-napi -p openjiuwen-py --all-targets
cargo test --locked -p openjiuwen-core --test legacy_public_api
cargo test --locked -p openjiuwen-core single_agent::
cargo test --locked -p openjiuwen-core context_engine::
cargo test --locked -p openjiuwen-harness --features test-support
(cd ../jiuwenswarm-rust && cargo test --locked -p swarm-app --features dev-fixtures)
```

## 2026-10-19：Tool trait 统一超时（有意 breaking）

为消除回调工具（尤其是 NAPI/Promise）永不 settle 导致的挂起，`Tool` trait 改为：

- 新增必需方法 `invoke_inner`；`invoke` 变为有默认实现的超时包装。
- `invoke_as_stream` 拆分为 `invoke_as_stream_inner` + 超时包装。
- `ToolCard` 新增可选字段 `timeout_ms`（`0` 表示不限时）。
- 新增 `StatusCode::ToolExecutionTimeout`（182012）、`DEFAULT_TOOL_TIMEOUT`（600s）、
  `with_tool_timeout`。

本次 `public-api-audit` 结果：24 项 breaking（集中在各 `impl Tool::invoke` /
`invoke_as_stream` 改名、`ToolCard` 字段与 `Tool::invoke` 由 required 变 provided）和
27 项 additions（`invoke_inner` / `invoke_as_stream_inner` / `invoke_timeout` /
`with_tool_timeout` / `DEFAULT_TOOL_TIMEOUT`）。

影响面：Java / NAPI / C / Python 的 FFI 接口与导出符号不变；仅 Rust 侧 `Tool` 实现方需要把
`invoke` 改名为 `invoke_inner`（流式实现改 `invoke_as_stream_inner`）。`jiuwen-va` 已同批更新。
