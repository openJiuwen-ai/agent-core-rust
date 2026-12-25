use crate::tools::tool_info::ToolInfo;
use crate::{
    common::exception::BaseError,
    models::{AssistantMessage, BaseMessage, BaseOutputParser},
};
use serde_json::{Map, Value};

/// 文本单次推理回调。宿主应保留附加参数并将执行错误传给调用方。
pub type ModelInvoke = Box<
    dyn Fn(
            &[BaseMessage],
            Option<&[ToolInfo]>,
            Option<f32>,
            Option<f32>,
            &str,
            Option<i32>,
            Option<&str>,
            Option<&dyn BaseOutputParser>,
            Option<f32>,
            &Map<String, Value>,
        ) -> Result<AssistantMessage, BaseError>
        + Send
        + Sync,
>;
