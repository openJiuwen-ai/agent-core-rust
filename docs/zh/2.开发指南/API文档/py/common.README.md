# common

[返回 Python 绑定总览](../py.README.md)

源码：`crates/ffi/py/python/openjiuwen_py/common/__init__.py`，Rust `crates/ffi/py/src/common.rs`。

| 接口 | 说明 |
| --- | --- |
| [日志](common/logging.md) | `LogManager` / `Logger` / `llm_logger` / `configure_log_config` / `get_log_config_snapshot` |
| `get_client_registry()` | `get_client` 和 `list_clients` 可查询模型路由，重名时本地注册项优先。支持 `register` / `register_client(name, client_type="llm")` / `unregister`（`register_client` 为类装饰器并注册到对应类型槽）。 |
| `BaseError` | core `BaseError` 的 Python 异常（`_from_map`） |
| `TaskManager` / `create_task` / `get_task` / `list_tasks` | controller 任务管理 |
| `get_member_id` / `set_member_id` / `get_session_id` / `set_session_id` / `get_task_group` / `set_task_group` | 日志上下文 |
