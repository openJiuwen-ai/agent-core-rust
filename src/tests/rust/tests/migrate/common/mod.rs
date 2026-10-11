//! `common` 模块测试（迁移自 `openjiuwen_src/src/test/java/com/openjiuwen/core/common`）。
//!
//! 本子模块对应 Rust 的 `openjiuwen_core::common`（constants / exception / schema / logging /
//! security / url_utils / reactive / utils）。每个被迁移的测试直接用真实 API：
//! `use openjiuwen_core::common::...`。
//!
//! ## 已迁移的 Java 测试类
//!
//! | Java 测试类 | Rust 子模块 | 说明 |
//! |---|---|---|
//! | `exception/StatusCodeTest.java` | `exception` | StatusCode 枚举码值 / errmsg / 区间，以及 StatusCodeTemplate / StatusCodeSpec / ErrorMessageTemplate 的 codegen 模板 |
//! | `exception/ErrorTest.java` | `exception` | build_error / raise_error、to_map、format_template、recoverable/fatal 语义、error factory、StatusMapping(exception class) 解析 |
//! | `security/SslUtilsTest.java` | `security` | `configureHttpClientSsl`（verify=false）在 Rust 侧用 `configure_http_client_ssl` 迁移 |
//! | `utils/SchemaUtilsTest.java` | `utils` | `format_with_schema` / `validate_with_schema` 的默认值填充、校验、边界用例 |
//! | `reactive/ReactiveAdaptersTest.java` | `reactive` | `from_callable` / `from_runnable` / `from_iterator`（发射全部元素、空流） |
//! | `logging/LogManagerTest.java` | `logging` | LogLevel 映射、Loggers 命名 target、LogManager.get_logger / initialize、Logger 各方法不 panic / config |
//!
//! ## 跳过及原因
//!
//! - `utils/DictUtilsTest.java`：Rust `common` 模块没有 `DictUtils`（`extract_leaf_nodes` /
//!   `rebuildDict` / `rebuildMapFromPaths` / `createNestedMap` / `flattenMap` / `formatPath`
//!   均不存在），被测对象未迁移 → 整类跳过。
//! - `logging/events/StructuredLogEventTest.java`：Rust `common::logging` 是简化门面
//!   （仅 `Logger` / `Loggers` / `LogManager` / `LogLevel`），没有 `BaseLogEvent` /
//!   `EventClassRegistry` / `LogEventType` / `ModuleType` / `EventSanitizer` 等结构化事件
//!   API → 整类跳过。
//! - `StatusCodeTest` 的部分用例：
//!   - `StatusCodeTemplate.generate(scope, subject, failureType)`：Rust 的
//!     `StatusCodeTemplate` 绑定具体 `StatusCode`，不提供按 scope/subject/failureType
//!     生成模板的入口 → 跳过。
//!   - `StatusCodeTemplate.codeRangeByScope`：Rust 只有语义域名 `domain()`，不返回
//!     形如 `"100000–100999"` 的范围字符串 → 跳过。
//! - `ErrorTest` 的部分用例：
//!   - `ToolError` 合并 card 到 details：Rust 无 `ToolError` 类型 → 跳过。
//!   - 异常子类层级（`AgentError`/`WorkflowError`/`ConfigurationError`/`GuardrailError`）：
//!     Rust 用 `BaseError` 枚举（`Framework`/`Validation`/`Execution`/`Termination`/
//!     `RunnerTermination` 五类）代替子类，用 `is_recoverable`/`is_fatal` + exception class
//!     表达语义 → 以其替代物覆盖。
//! - `SslUtilsTest` 的底层 TLS 断言（`sslContext` 非空、`sslParameters` 协议列表、
//!   endpoint identification）：Rust 用 `reqwest` + rustls，不暴露这些 Java `SSLContext`
//!   字段 → 仅迁移「verify=false 可正常构建 client」这一有效契约。
//! - `ReactiveAdaptersTest` 的 StepVerifier cleanup callback / cancel 语义：Rust `reactive`
//!   的 `from_iterator` 不提供 cleanup 回调 API（清理由 `Drop` 自动完成），且用 `#[tokio::test]`
//!   + `StreamExt::collect` 表达 → 只迁移发射顺序 / 空流等可直接对照的用例。
//! - `LogManagerTest` 的 `registerLogger` / `setDefaultLoggerFactory` / `getAllLoggers` /
//!   `reconfigure` / `LoggingUtils` 线程本地 session id：Rust `LogManager` 为简化门面，
//!   无这些 API → 跳过。
//! - `SchemaUtilsTest.getSchemaDict(Class)`：Rust 用 `serde` derive 直接做
//!   (de)serialization，不做运行期类反射 → 跳过。
//! - `clients/*`（ClientRegistryTest / ConnectorPoolManagerTest / HttpClientTest）、
//!   `task_manager/TaskManagerTest.java`：Rust `common` 模块下没有对应的
//!   `clients` / `task_manager` 子模块，被测对象未迁移 → 整类跳过。

pub mod exception;
pub mod logging;

// —— 2026-10-11（C01 门面收窄）：`constants` / `reactive` / `security` / `utils` 四个
//    子模块**已内迁**至 `crates/openjiuwen-core/src/common/<同名>.rs` 的
//    `#[cfg(test)] mod migrate_tests`。原因：`common` 门面收窄后这四个子模块转
//    `pub(crate)`，本 crate（`openjiuwen-tests`）只能经公开路径访问 ⇒ 按既定口径
//    （`src/tests/rust` **不纳入**扫描面，相关用例挪进对应模块内部）内迁。
//    用例内容逐条保留（原名 + Java 出处注释），见各模块的 `migrate_tests`。