# Spec: jni-memory-aar

## ADDED Requirements

### Requirement: memory JNI crate SHALL expose the LTM lifecycle over JNI

`openjiuwen-memory-jni`（`crates/ffi/jni-memory`，cdylib
`libjiuwen_memory_jni.so`）SHALL 通过 JNI 向 Java 类
`com.openjiuwen.memory.JniLongTermMemory` 暴露长期记忆三方法——
`create(modelClientJson, modelRequestJson, memoryJson)` /
`search(memoryId, query, userId, scopeId, limit)` / `destroy(memoryId)`——
方法签名与主线 `com.openjiuwen.jni.JniLongTermMemory` 逐字一致（JSON 字符串
进出），引擎行为由 `openjiuwen-core::memory::long_term::LongTermMemory` 原样
承载（本变更零引擎改动）。

#### Scenario: create returns a native-owned handle

- **WHEN** Java 以合法模型配置 + 记忆配置（含 `sqlite_path`）调用 `create`
- **THEN** native 侧 SHALL 构造 `LongTermMemory`（embedding 可选：配置含
  `embedding` 时挂 HTTP 后端，否则变量/消息持久化模式）、登记句柄注册表、
  返回 `{"status":"ok","memory_id":"<uuid>"}`
- **AND** 错误路径 SHALL NOT 在消息中回显任何疑似凭据字段（api_key /
  authorization 一律 `[REDACTED]`）

#### Scenario: search and destroy honour the handle contract

- **WHEN** `search` 以有效 `memory_id` 检索（`limit` 限 1..=1000，`userId` /
  `scopeId` 非空）
- **THEN** 返回 JSON 含 `memories` / `variables` / `total` 三键
- **WHEN** `destroy` 以句柄释放 Java 侧所有权
- **THEN** 再以同句柄 `search` SHALL 报错且错误消息不含该句柄原文；已装配
  消费方自持的 `Arc` 不受影响

### Requirement: the AAR SHALL be self-contained and slimmer than the mainline

`memory-core-rust-<version>.aar` SHALL 含且仅含：`AndroidManifest.xml`
（`package="com.openjiuwen.android.memory"`、minSdk 26）、`classes.jar`
（仅 `com/openjiuwen/memory/JniLongTermMemory.class`）、
`jni/arm64-v8a/libjiuwen_memory_jni.so`、`R.txt`（+ `proguard.txt`）。其
Rust 侧 feature 面 SHALL 限定 `memory-longterm, store-sqlite, store-net`
三刀（**不得**钉 `full`）；`.so` SHALL 通过 `assert-elf.sh` 三断言
（aarch64 / 16KB 段对齐 / `JNI_OnLoad` 导出）。

#### Scenario: slim build keeps the mainline untouched

- **WHEN** 本变更合入并组装 AAR
- **THEN** `crates/ffi/jni`（主线桥）与 `crates/core` SHALL 与变更前逐字节
  等价（零源码改动）
- **AND** 主线 `agent-core-rust-<version>.aar` 的构建与产物不受影响

#### Scenario: both AARs can coexist in one app

- **WHEN** 一个 App 同时依赖主线 AAR（`com.openjiuwen.jni.**`）与本 AAR
  （`com.openjiuwen.memory.**`）
- **THEN** 两者 SHALL 无类名冲突；两个 `.so`（`libjiuwenrust_jni.so` /
  `libjiuwen_memory_jni.so`）SHALL 无符号冲突，各自独立可加载

### Requirement: engine SHALL stay in core under layer rules

`memory::long_term` 引擎 SHALL 保持为 `openjiuwen-core` 第 2 层模块原位
不动；本变更 SHALL NOT 触碰 `.claude/rules/` 分层规则、core 的 feature
拓扑（`full` 闭包断言面）与 `crates/core` 源码。`openjiuwen-memory-jni`
是 core 的 path 依赖消费者（与 `jni` / `capi` / `napi` / `py` 同位），SHALL
NOT 依赖 `openjiuwen-harness`。

#### Scenario: no core or rule drift

- **WHEN** 变更合入后运行 `cargo test -p openjiuwen-core` 与
  `bash scripts/ci/feature-matrix.sh --quick`
- **THEN** 门禁（`arch_*` 六件）与 full 闭包断言 SHALL 全绿、零新违例
