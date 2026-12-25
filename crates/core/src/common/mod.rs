// —— 2026-10-11（C01 门面收窄）：对外只留 4 个命名空间 + 根 1 项
//    （`exception` / `logging` / `runner_config` / `schema`）——消费方本就按模块路径
//    调用，故零 sweep。其余子模块转 `pub(crate)`：crate 内 `crate::common::…`
//    深路径不变，只是 crate 外不再可达。
pub(crate) mod constants;
#[cfg(any(feature = "tools-mcp", feature = "a2a_remote"))]
#[path = "../protocol/common/protocol/common/sse_decoder.rs"]
pub(crate) mod sse_decoder;
pub mod exception;
pub mod result;
pub(crate) mod tag_match_strategy;
#[path = "../foundation/common/llm_task_scope/llm_task_scope.rs"]
pub(crate) mod llm_task_scope;
pub mod logging;
pub(crate) mod message_queue;
pub(crate) mod reactive;
pub(crate) mod gated_tool_call_keys;
pub(crate) mod pending_remote_delegation_keys;
pub(crate) mod remote_delegation_stage_keys;
pub(crate) mod result_type_keys;
// —— 2026-10-10：自 `duplexagent::schema` 下沉的两组 key 常量（纯常量、零依赖）。
//    `agent_base::rail_writeback` 要用它们，而它不该上行命名 duplexagent；
//    duplexagent 侧改为同名的 `pub use` 薄壳，19 个消费文件路径零改动。
pub(crate) mod in_flight_delegation_keys;
pub(crate) mod message_metadata_keys;
pub mod schema;
pub mod runner_config;
pub(crate) mod security;
pub(crate) mod url_utils;
pub(crate) mod utils;
pub(crate) mod user_config;

// —— tag 组平铺 re-export（与 std 无冲突）；result 三件套与 std 同名，
//    保持子模块限定路径 common::result::{Result, Ok, Error}，不平铺 ——
// 对外只留 `TagMatchStrategy`（capi/jni/napi 三处在用）；`tags_match` /
// `TagUpdateStrategy` 零外部消费 ⇒ 转 `pub(crate) use`，crate 内旧路径不变。
pub use tag_match_strategy::TagMatchStrategy;
pub(crate) use tag_match_strategy::{tags_match, TagUpdateStrategy};
