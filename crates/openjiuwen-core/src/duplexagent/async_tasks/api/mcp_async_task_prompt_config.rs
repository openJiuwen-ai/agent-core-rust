//! Application-customizable LLM prompt templates for MCP async task lifecycle
//! rounds. Mirrors Java `McpAsyncTaskPromptConfig`.
//!
//! Prompt assembly (`build_xxx`) lives in the runner-internal
//! `McpAsyncTaskPromptBuilder`; this struct only holds the raw templates.

use crate::common::exception::{build_error, BaseError, StatusCode};

pub const DEFAULT_COMPLETE_TEMPLATE: &str = "MCP 异步任务已完成，结果如下，请据此给出最终回复。不要调用任何工具，直接给出回复。\n结果: {result}";

pub const DEFAULT_CANCELLED_TEMPLATE: &str = "MCP 异步任务已被取消，原因如下，请据此告知用户。不要调用任何工具，直接给出回复。\n原因: {reason}";

pub const DEFAULT_FAILED_TEMPLATE: &str = "MCP 异步任务执行失败，原因如下，请据此告知用户。不要调用任何工具，直接给出回复。\n原因: {reason}";

pub const DEFAULT_INPUT_REQUIRED_TEMPLATE: &str = "MCP 任务需要补充输入。请求说明: {message}\n\n你必须只输出一段 JSON，根对象必须包含 input_resp 字段。禁止调用任何工具。\n\nJSON 格式示例:\n{json_example}";

pub const DEFAULT_INPUT_REQUIRED_PATH_B_TEMPLATE: &str = "MCP 任务需要补充输入。请求说明: {message}\n\n你必须调用工具 \"{tool_name}\"，arguments 必须包含 input_resp（可放在 actionInfo/sopInfo JSON 字符串内）。禁止仅输出纯文本 JSON，必须通过 tool 调用提交。\n\narguments 格式示例:\n{args_example}";

pub const DEFAULT_DELEGATE_RESUME_HINT_TEMPLATE: &str = "当前有 MCP 任务等待用户补充输入。请判断用户本轮消息是「续答挂起问题」还是「全新意图」：\n挂起任务：mcp_task_id={mcp_task_id}，correlation_id={correlation_id}\nPath C 示例：submit_mcp_input_resp(mcp_task_id=\"{mcp_task_id}\", text=\"<用户回复>\")\nPath A 示例：\n{\"input_resp\":{\"mcp_task_id\":\"{mcp_task_id}\",\"correlation_id\":\"{correlation_id}\",\"content\":{example_content_json}}}";

#[derive(Debug, Clone)]
pub struct McpAsyncTaskPromptConfig {
    complete_template: String,
    cancelled_template: String,
    failed_template: String,
    input_required_template: String,
    input_required_path_b_template: String,
    delegate_resume_hint_template: String,
}

impl Default for McpAsyncTaskPromptConfig {
    fn default() -> Self {
        Self {
            complete_template: DEFAULT_COMPLETE_TEMPLATE.to_string(),
            cancelled_template: DEFAULT_CANCELLED_TEMPLATE.to_string(),
            failed_template: DEFAULT_FAILED_TEMPLATE.to_string(),
            input_required_template: DEFAULT_INPUT_REQUIRED_TEMPLATE.to_string(),
            input_required_path_b_template: DEFAULT_INPUT_REQUIRED_PATH_B_TEMPLATE.to_string(),
            delegate_resume_hint_template: DEFAULT_DELEGATE_RESUME_HINT_TEMPLATE.to_string(),
        }
    }
}

impl McpAsyncTaskPromptConfig {
    pub fn complete_template(&self) -> &str {
        &self.complete_template
    }
    pub fn cancelled_template(&self) -> &str {
        &self.cancelled_template
    }
    pub fn failed_template(&self) -> &str {
        &self.failed_template
    }
    pub fn input_required_template(&self) -> &str {
        &self.input_required_template
    }
    pub fn input_required_path_b_template(&self) -> &str {
        &self.input_required_path_b_template
    }
    pub fn delegate_resume_hint_template(&self) -> &str {
        &self.delegate_resume_hint_template
    }

    /// Mirror Java `setCompleteTemplate` (throws on blank) as a `Result`.
    pub fn set_complete_template(&mut self, template: impl Into<String>) -> Result<(), BaseError> {
        let t = template.into();
        if t.trim().is_empty() {
            return Err(build_error(
                StatusCode::Error,
                "completeTemplate must not be blank",
            ));
        }
        self.complete_template = t;
        Ok(())
    }
    pub fn set_cancelled_template(&mut self, template: impl Into<String>) -> Result<(), BaseError> {
        let t = template.into();
        if t.trim().is_empty() {
            return Err(build_error(
                StatusCode::Error,
                "cancelledTemplate must not be blank",
            ));
        }
        self.cancelled_template = t;
        Ok(())
    }
    pub fn set_failed_template(&mut self, template: impl Into<String>) -> Result<(), BaseError> {
        let t = template.into();
        if t.trim().is_empty() {
            return Err(build_error(
                StatusCode::Error,
                "failedTemplate must not be blank",
            ));
        }
        self.failed_template = t;
        Ok(())
    }
    pub fn set_input_required_template(
        &mut self,
        template: impl Into<String>,
    ) -> Result<(), BaseError> {
        let t = template.into();
        if t.trim().is_empty() {
            return Err(build_error(
                StatusCode::Error,
                "inputRequiredTemplate must not be blank",
            ));
        }
        self.input_required_template = t;
        Ok(())
    }
    pub fn set_input_required_path_b_template(
        &mut self,
        template: impl Into<String>,
    ) -> Result<(), BaseError> {
        let t = template.into();
        if t.trim().is_empty() {
            return Err(build_error(
                StatusCode::Error,
                "inputRequiredPathBTemplate must not be blank",
            ));
        }
        self.input_required_path_b_template = t;
        Ok(())
    }
    pub fn set_delegate_resume_hint_template(
        &mut self,
        template: impl Into<String>,
    ) -> Result<(), BaseError> {
        let t = template.into();
        if t.trim().is_empty() {
            return Err(build_error(
                StatusCode::Error,
                "delegateResumeHintTemplate must not be blank",
            ));
        }
        self.delegate_resume_hint_template = t;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_match_java_constants() {
        let cfg = McpAsyncTaskPromptConfig::default();
        assert_eq!(cfg.complete_template(), DEFAULT_COMPLETE_TEMPLATE);
        assert_eq!(cfg.cancelled_template(), DEFAULT_CANCELLED_TEMPLATE);
        assert_eq!(cfg.failed_template(), DEFAULT_FAILED_TEMPLATE);
        assert_eq!(
            cfg.input_required_template(),
            DEFAULT_INPUT_REQUIRED_TEMPLATE
        );
        assert_eq!(
            cfg.input_required_path_b_template(),
            DEFAULT_INPUT_REQUIRED_PATH_B_TEMPLATE
        );
        assert_eq!(
            cfg.delegate_resume_hint_template(),
            DEFAULT_DELEGATE_RESUME_HINT_TEMPLATE
        );
        // sanity: placeholders present
        assert!(cfg.complete_template().contains("{result}"));
        assert!(cfg.input_required_template().contains("{json_example}"));
    }

    #[test]
    fn setters_apply_and_reject_blank() {
        let mut cfg = McpAsyncTaskPromptConfig::default();
        cfg.set_complete_template("custom complete {result}")
            .unwrap();
        assert_eq!(cfg.complete_template(), "custom complete {result}");
        assert!(cfg.set_complete_template("   ").is_err());
        assert!(cfg.set_cancelled_template("").is_err());
        assert!(cfg.set_failed_template("ok").is_ok());
        assert!(cfg.set_input_required_template("ok").is_ok());
        assert!(cfg.set_input_required_path_b_template("ok").is_ok());
        assert!(cfg.set_delegate_resume_hint_template("ok").is_ok());
    }
}
