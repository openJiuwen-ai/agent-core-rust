# openjiuwen_core::common

[Module overview](../common.README.md)

Source: `crates/core/src/common/`. `common` provides shared errors, logging, schemas, and runtime configuration. Most implementation submodules are crate-private; the public namespaces are:

| Path | Main API | Purpose |
| --- | --- | --- |
| `common::exception` | `BaseError`, `StatusCode`, error constructors and conversions | Shared error representation |
| `common::logging` | `init`, `LogLevel`, `Logger`, `Loggers`, `LogManager` | Initialize and configure logging |
| `common::schema` | Shared cards, schemas, results, and JSON boundary types | Reused by Agent, Session, and Workflow |
| `common::runner_config` | Runner runtime configuration types | Runner configuration data |
| `common::TagMatchStrategy` | Tag matching strategy | Used by Runner resource queries |

## Errors and logging

Applications usually call `openjiuwen_core::common::logging::init()` once at startup. Preserve `BaseError` status and message across async boundaries instead of converting errors to strings. `StatusCode` distinguishes parameter, model, Tool, Controller, and context error categories.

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

`common::result`, `common::utils`, `common::user_config`, task scopes, and internal message queues support crate implementation and are not stable external imports. Prefer higher-level configuration constructors for JSON Schema validation and default handling.
