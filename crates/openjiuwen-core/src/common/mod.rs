pub mod constants;
pub mod exception;
pub mod result;
pub mod tag_match_strategy;
pub mod llm_task_scope;
pub mod logging;
pub mod message_queue;
pub mod reactive;
pub mod gated_tool_call_keys;
pub mod pending_remote_delegation_keys;
pub mod remote_delegation_stage_keys;
pub mod result_type_keys;
// —— 2026-10-10：自 `duplexagent::schema` 下沉的两组 key 常量（纯常量、零依赖）。
//    `single_agent::rail_writeback` 要用它们，而它不该上行命名 duplexagent；
//    duplexagent 侧改为同名的 `pub use` 薄壳，19 个消费文件路径零改动。
pub mod in_flight_delegation_keys;
pub mod message_metadata_keys;
pub mod schema;
pub mod runner_config;
pub mod security;
pub mod url_utils;
pub mod utils;
pub mod user_config;

// —— tag 组平铺 re-export（与 std 无冲突）；result 三件套与 std 同名，
//    保持子模块限定路径 common::result::{Result, Ok, Error}，不平铺 ——
pub use tag_match_strategy::{tags_match, TagMatchStrategy, TagUpdateStrategy};
