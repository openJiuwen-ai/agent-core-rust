//! Session constants - mirrors Java `com.openjiuwen.core.session.constants.SessionConstants`.
//!
//! Pure constants holder (Java `final class` with private ctor). Rust free
//! `pub const` items are the idiomatic equivalent.
//!
//! NOTE: the deliberate Java naming wart on
//! `END_COMP_TEMPLATE_BATCH_READER_TIMEOUT_KEY` (key says "batch_reader",
//! value says "branch_render") is preserved verbatim - downstream code reads
//! by the literal value `_end_comp_template_branch_render_timeout`.

// ===== Workflow timeout config keys (stored in Config.envs) =====
pub const WORKFLOW_EXECUTE_TIMEOUT: &str = "_execute_timeout";
pub const WORKFLOW_STREAM_FRAME_TIMEOUT: &str = "_stream_frame_timeout";
pub const WORKFLOW_STREAM_FIRST_FRAME_TIMEOUT: &str = "_stream_first_frame_timeout";

pub const COMP_STREAM_CALL_TIMEOUT_KEY: &str = "_comp_stream_call_timeout";
pub const STREAM_INPUT_GEN_TIMEOUT_KEY: &str = "_stream_input_generator_timeout";

pub const END_COMP_TEMPLATE_RENDER_POSITION_TIMEOUT_KEY: &str =
    "_end_comp_template_render_position_timeout";
/// Key says "batch_reader", value says "branch_render" - preserved verbatim
/// (downstream reads by the literal value).
pub const END_COMP_TEMPLATE_BATCH_READER_TIMEOUT_KEY: &str =
    "_end_comp_template_branch_render_timeout";

pub const LOOP_NUMBER_MAX_LIMIT_KEY: &str = "_loop_number_max_limit";
pub const LOOP_NUMBER_MAX_LIMIT_DEFAULT: i32 = 1000;

pub const FORCE_DEL_WORKFLOW_STATE_KEY: &str = "_force_del_workflow_state";

pub const LOOP_ID: &str = "_loop_id";
pub const INDEX: &str = "_index";

// ===== System environment variable keys (read via std::env::var) =====
pub const WORKFLOW_EXECUTE_TIMEOUT_ENV_KEY: &str = "WORKFLOW_EXECUTE_TIMEOUT";
pub const WORKFLOW_STREAM_FRAME_TIMEOUT_ENV_KEY: &str = "WORKFLOW_STREAM_FRAME_TIMEOUT";
pub const WORKFLOW_STREAM_FIRST_FRAME_TIMEOUT_ENV_KEY: &str = "WORKFLOW_STREAM_FIRST_FRAME_TIMEOUT";
pub const COMP_STREAM_CALL_TIMEOUT_ENV_KEY: &str = "COMP_STREAM_CALL_TIMEOUT";
pub const STREAM_INPUT_GEN_TIMEOUT_ENV_KEY: &str = "STREAM_INPUT_GEN_TIMEOUT";
pub const LOOP_NUMBER_MAX_LIMIT_ENV_KEY: &str = "LOOP_NUMBER_MAX_LIMIT";
pub const FORCE_DEL_WORKFLOW_STATE_ENV_KEY: &str = "FORCE_DEL_WORKFLOW_STATE";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timeout_keys_match_java() {
        assert_eq!(WORKFLOW_EXECUTE_TIMEOUT, "_execute_timeout");
        assert_eq!(COMP_STREAM_CALL_TIMEOUT_KEY, "_comp_stream_call_timeout");
        assert_eq!(LOOP_NUMBER_MAX_LIMIT_DEFAULT, 1000);
    }

    #[test]
    fn naming_wart_preserved() {
        // Deliberate java wart: key name "batch_reader" -> value "branch_render".
        assert_eq!(
            END_COMP_TEMPLATE_BATCH_READER_TIMEOUT_KEY,
            "_end_comp_template_branch_render_timeout"
        );
    }

    #[test]
    fn env_keys_match_java() {
        assert_eq!(WORKFLOW_EXECUTE_TIMEOUT_ENV_KEY, "WORKFLOW_EXECUTE_TIMEOUT");
        assert_eq!(LOOP_NUMBER_MAX_LIMIT_ENV_KEY, "LOOP_NUMBER_MAX_LIMIT");
    }
}
