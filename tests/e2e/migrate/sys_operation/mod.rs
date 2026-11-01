//! 迁移自 `openjiuwen_src/src/test/java/com/openjiuwen/core/sysop/**` 的单元测试。
//!
//! 被测对象在 Rust 侧位于 `openjiuwen_core::sys_operation`（`card.rs` / `config.rs` /
//! `runtime.rs`）。Rust 是 Java `SysOperation` 门面 + `LocalFsOperation` /
//! `LocalCodeOperation` / `LocalShellOperation` 的**精简合并实现**：
//! Rust 的 `SysOperationRuntime` 直接提供 `read_file` / `write_file` /
//! `list_files` / `search_files` / `execute_code` / `execute_cmd`，以 `async`
//! 返回结构体结果（`ReadFileOutcome` / `WriteFileOutcome` / `FileEntry` /
//! `CodeOutcome` / `CmdOutcome`），出错时返回 `BaseError`（统一
//! `StatusCode::SysOperationError`）。
//!
//! 本模块按被测 Rust 模块分子文件迁移，测试直接 `use openjiuwen_core::sys_operation::...`
//! 调用真实 API。

pub mod card;
pub mod config;
pub mod runtime;

// ---------------------------------------------------------------------------
// 迁移说明
// ---------------------------------------------------------------------------
//
// ## 已迁移（Java 类 → 本模块测试文件）
// - `SysOperationCardTest.java`（card 创建 + work_config 映射部分）→ `card.rs`
// - `config/LocalWorkConfigTest.java`（work_dir 部分）→ `config.rs`
// - `OperationModeTest.java`（枚举相等性 + serde 部分）→ `card.rs`
// - `local/LocalFsOperationTest.java`（read/write/list/search 基础用例）→ `runtime.rs`
// - `local/LocalCodeOperationTest.java`（execute_code 空/不支持语言/基础成功）→ `runtime.rs`
// - `local/LocalShellOperationTest.java`（execute_cmd 空命令/基础成功）→ `runtime.rs`
//
// ## 跳过及原因
// - `SysOperationCardTest.java` 的 `generateToolId` / `validateMode` /
//   `fs()` / `shell()` / `code()`：Rust `SysOperationCard` 无对应方法（无
//   `ToolIdProxy`、无字符串 mode 校验），跳过。
// - `OperationModeTest.java` 的 `getValue` / `fromString`（含大小写不敏感、
//   非法值抛异常）：Rust `OperationMode` 是无值枚举且无 `fromString`，跳过。
// - `config/LocalWorkConfigTest.java` 的 `shellAllowlist`（默认/自定义白名单）：
//   Rust `LocalWorkConfig` 仅含 `work_dir`，无 shell 白名单字段，跳过。
// - `local/LocalFsOperationTest.java` 的 head/tail/line_range/stream、二进制
//   读写、上传/下载、`listDirectories`、文件类型过滤/排序、路径穿越安全、
//   sandboxRoot 放宽：Rust `read_file` 只整文件读取（无 head/tail/range/stream/
//   二进制），`list_files` 无类型过滤/排序，`write_file` 无
//   createIfNotExist/换行前/后置逻辑，且 Rust 未实现 sandbox/路径穿越校验，
//   全部跳过。
// - `local/LocalCodeOperationTest.java` 的 env 变量、`force_file` option、
//   语法错误/超时/大输出/中文/流式（`executeCodeStream`）：Rust `execute_code`
//   无 env/options/stream 参数，跳过期/大输出/流式等依赖真实解释器时长的用例。
//   （基础成功用例在 `runtime.rs` 中按解释器可用性门控。）
// - `local/LocalShellOperationTest.java` 的 allowlist、dangerousPatterns、
//   restrictToSandbox、background、shell_type、stream（`executeCmdStream`）：
//   Rust `execute_cmd` 无上述能力，跳过。（基础成功用例按 `sh` 可用性门控。）
// - `local/LocalUtilsTest.java`：`StreamEventType` / `StreamEvent` /
//   `InvokeData` / `OperationUtils` 均未在 Rust 侧迁移，整体跳过。
// - `registry/OperationRegistryTest.java` 与
//   `local/CustomOperationExtensionTest.java`：`OperationRegistry` /
//   `OperationDef` / `Operation` 未在 Rust 侧迁移，整体跳过。
// - `CwdContextTest.java`：`CwdContext` / `CwdState` 未在 Rust 侧迁移，跳过。
// - `ToolIdProxyTest.java`：`ToolIdProxy` 未在 Rust 侧迁移，跳过。
// - `SysOperationTest.java`：Rust 无 `SysOperation` 门面类（无模式默认值、
//   sandbox 需 launcher 配置校验、`getOperation`），跳过。
// - `SysOperationToolAdapterTest.java`：`SysOperationToolAdapter` 未在 Rust 侧
//   迁移，跳过。
// - `ShellTypeCompatibilityTest.java`：`ShellType` 未在 Rust 侧迁移，跳过。
// - `sandbox/*`（`SandboxOperationTest`、`SandboxLifecycleCompatibilityTest`、
//   `SandboxGatewayClientCompatibilityTest`、`SandboxGatewayCompatibilityTest`、
//   `SandboxGatewayConfigCompatibilityTest`、`SandboxOperationSystemTest`、
//   `SandboxRegistryBootstrapProviderTest`、`SandboxRegistryCompatibilityTest`）：
//   Rust 侧无任何 sandbox / SandboxGateway / SandboxRegistry 实现，整体跳过。
//
// ## 行为差异（Rust 侧按自身语义断言）
// - Java 各 Operation 出错时返回带具体 `StatusCode`（如
//   `SYS_OPERATION_FS_EXECUTION_ERROR`）的结果；Rust `SysOperationRuntime`
//   统一返回 `BaseError`（`StatusCode::SysOperationError`），迁移测试断言
//   错误状态码为 `SysOperationError`。
// - Java `LocalWorkConfig` 有 `shellAllowlist` 等字段；Rust `LocalWorkConfig`
//   仅含 `work_dir`，测试只覆盖 work_dir 相关语义。
// - 依赖真实解释器/Shell 的用例（python 执行、sh 执行）按可用性门控：不可用时
//   直接返回（等价 Java `Assumptions.assumeTrue` 跳过），保证跨平台稳健。