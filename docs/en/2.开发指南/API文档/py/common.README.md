# common

[Back to the Python binding overview](../py.README.md)

Source: `crates/ffi/py/python/openjiuwen_py/common/__init__.py`, Rust `crates/ffi/py/src/common.rs`.

| API | Purpose |
| --- | --- |
| [Logging](common/logging.md) | `LogManager` / `Logger` / `llm_logger` / `configure_log_config` / `get_log_config_snapshot` |
| `get_client_registry()` | `get_client` and `list_clients` include model routes. Local entries take precedence. Supports `register`, `register_client(name, client_type="llm")` (class decorator), and `unregister`. |
| `BaseError` | Python exception for core `BaseError` (`_from_map`) |
| `TaskManager` / `create_task` / `get_task` / `list_tasks` | Controller task management |
| `get_member_id` / `set_member_id` / `get_session_id` / `set_session_id` / `get_task_group` / `set_task_group` | Logging context |
