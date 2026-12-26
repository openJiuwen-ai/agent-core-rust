use crate::tools::tool_info::ToolInfo;
use crate::{
    common::exception::BaseError,
    models::{AssistantMessageChunk, BaseMessage, BaseOutputParser},
};
use futures::stream::BoxStream;
use serde_json::{Map, Value};

/// 宿主逐块发送增量，消费方丢弃流时停止读取。
pub type ModelChunks = BoxStream<'static, Result<AssistantMessageChunk, BaseError>>;

/// 文本流式推理回调。宿主应保留附加参数并将执行错误传给调用方。
pub type ModelStream = Box<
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
        ) -> ModelChunks
        + Send
        + Sync,
>;
