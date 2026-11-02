# openjiuwen_core::common

[模块总览](../common.README.md)

源码：`crates/core/src/common/`。common 提供跨模块使用的错误、日志、Schema 和运行配置；大部分实现子模块保持 `pub(crate)`，公开入口只有以下命名空间。

## 公开命名空间

| 路径 | 主要 API | 说明 |
| --- | --- | --- |
| `common::exception` | `BaseError`、`StatusCode`、错误构造和转换 | 所有模块通用的错误载体 |
| `common::logging` | `init`、`LogLevel`、`Logger`、`Loggers`、`LogManager` | 初始化和配置日志 |
| `common::schema` | 公共卡片、Schema、结果和 JSON 边界类型 | 被 Agent、Session、Workflow 复用 |
| `common::runner_config` | Runner 运行配置类型 | Runner 的配置数据结构 |
| `common::TagMatchStrategy` | 标签匹配策略枚举 | `runner` 资源查询使用 |

## 错误和日志

应用入口通常调用一次 `openjiuwen_core::common::logging::init()`。业务错误应保留 `BaseError` 的状态码和消息，跨异步边界传播时不要只转换为字符串；`StatusCode` 用于区分参数、模型、Tool、Controller、上下文等错误类别。

```rust
use openjiuwen_core::common::exception::{BaseError, StatusCode};
use openjiuwen_core::common::logging;

fn init_logging() {
    logging::init();
}

fn accept_error(error: BaseError) -> StatusCode {
    error.status()
}
```

## 可见性边界

`common::result`、`common::utils`、`common::user_config`、任务作用域和内部消息队列目前是 crate 内支撑实现；它们的源码路径可用于阅读实现，但不应被外部应用作为稳定 API 导入。若需要 JSON Schema 校验或默认值处理，应优先使用上层模块已经暴露的配置构造函数。
