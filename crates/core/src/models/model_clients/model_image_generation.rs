use crate::{
    common::exception::BaseError,
    models::{generation::ImageGenerationResponse, UserMessage},
};
use serde_json::{Map, Value};

/// 图像生成回调。宿主应保留附加参数并将执行错误传给调用方。
pub type ModelImageGeneration = Box<
    dyn Fn(
            &[UserMessage],
            &str,
            &str,
            &str,
            i32,
            bool,
            bool,
            i32,
            &Map<String, Value>,
        ) -> Result<ImageGenerationResponse, BaseError>
        + Send
        + Sync,
>;
